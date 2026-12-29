use super::{CharacterKey, ResultNotice, TitleKey};
use anyhow::Result;
use resonance_battle::{Actor, ActorId, Control, Ledger, TitleMilestone};
use resonance_content::titles::BattleCheck;
use resonance_events::party::Party;

fn grant_title(
    owned: &mut std::collections::BTreeSet<TitleKey>,
    owner: &CharacterKey,
    title: &TitleKey,
    earned: &mut Vec<ResultNotice>,
) {
    if owned.insert(title.clone()) {
        earned.push(ResultNotice::Title {
            character: owner.clone(),
            title: title.clone(),
        });
    }
}

pub(super) struct CompletedBattle<'a> {
    pub roster: &'a [(ActorId, CharacterKey)],
    pub actors: &'a [Actor],
    pub ledger: &'a Ledger,
    pub hard_victories_at_entry: u16,
}

/// Unranked titles unlock independently. Ranked titles share one award per member.
pub(super) fn award(
    rules: &resonance_content::menu_data::TitleAwardRules,
    party: &mut Party,
    CompletedBattle {
        roster,
        actors,
        ledger,
        hard_victories_at_entry,
    }: CompletedBattle<'_>,
    encounter: &resonance_content::battle_rules::FormationKey,
    level_difference: i8,
) -> Result<Vec<ResultNotice>> {
    use BattleCheck::*;
    let survivors = roster
        .iter()
        .filter(|(id, _)| actors[id.index()].available())
        .count();
    let leader_equipment = resonance_battle::preferred_party_leader(actors)
        .and_then(|leader| roster.iter().find(|(id, _)| *id == leader))
        .and_then(|(_, owner)| party.member(owner))
        .map(|member| member.equipment.clone());
    let mut notices = Vec::new();
    for owner in party.formation.clone() {
        let index = party.member_index(&owner).map_err(anyhow::Error::msg)?;
        let member = &mut party.members[index];
        let actor = roster
            .iter()
            .find(|(_, key)| key == &owner)
            .map(|(id, _)| (*id, &actors[id.index()]));
        if !actor.map_or(
            !member.knocked_out() && !member.ailments.petrified,
            |(_, actor)| actor.available(),
        ) {
            continue;
        }
        let manual = actor.is_some_and(|(_, actor)| actor.control != Control::Auto);
        let level = member.level;
        let mut pending = None;
        let mut consider = |title: &TitleKey, order: usize| {
            let Some(&priority) = rules.priorities.get(title) else {
                grant_title(&mut member.titles, &owner, title, &mut notices);
                return;
            };
            let rank = (priority, order);
            if !member.titles.contains(title)
                && pending
                    .as_ref()
                    .is_none_or(|(previous, _)| rank < *previous)
            {
                pending = Some((rank, title.clone()));
            }
        };
        for rule in &rules.levels {
            if owner == rule.character && level >= rule.minimum {
                consider(&rule.title, usize::MAX);
            }
        }
        let Some((id, actor)) = actor else {
            if let Some((_, title)) = pending {
                grant_title(&mut member.titles, &owner, &title, &mut notices);
            }
            continue;
        };
        let facts = &ledger.achievements[id.index()];
        let milestones = &facts.title_milestones;
        for rule in &rules.combos {
            let combo = if rules.priorities.contains_key(&rule.title) {
                facts.title_combo
            } else {
                ledger.maximum_combo
            };
            if owner == rule.character && combo >= rule.minimum {
                // Even positions are the gaps before, between and after live checks.
                let before = milestones.partition_point(|&(_, combo, _)| combo < rule.minimum);
                consider(&rule.title, 2 * before);
            }
        }
        let mut equipment = rules
            .equipment
            .iter()
            .filter(|rule| {
                owner == rule.character
                    && if rule.check_leader {
                        leader_equipment
                            .as_ref()
                            .is_some_and(|items| rule.matches(items))
                    } else {
                        rule.matches(&member.equipment)
                    }
            })
            .peekable();
        for rule in rules.battle.iter().filter(|rule| owner == rule.character) {
            // Equipment and other battle awards share the authored notice order.
            while let Some(previous) = equipment.next_if(|item| item.order <= rule.order) {
                consider(&previous.title, usize::MAX);
            }
            if rule.at_entry && !facts.available_at_entry
                || rule
                    .formation
                    .as_ref()
                    .is_some_and(|required| required != encounter)
            {
                continue;
            }
            // Live awards check control when the event occurred. A later
            // control change must neither grant nor revoke a pending award.
            let mut when = usize::MAX;
            let mut live = |required| {
                let Some(index) = milestones.iter().position(|&(seen, _, controlled)| {
                    (!rule.manual || controlled) && seen.reaches(required)
                }) else {
                    return false;
                };
                when = 2 * index + 1;
                true
            };
            let eligible = match rule.check {
                NormalChain { minimum } => live(TitleMilestone::NormalChain(minimum)),
                RepeatedTechnique { minimum } => live(TitleMilestone::RepeatedTechnique(minimum)),
                Theft { minimum } => live(TitleMilestone::Theft(minimum)),
                SoleCommand => live(TitleMilestone::SoleCommand),
                _ if rule.manual && !manual => false,
                HardVictories { minimum } => {
                    let count = if rule.at_entry {
                        hard_victories_at_entry
                    } else {
                        party.battles.hard_victories
                    };
                    count >= minimum
                }
                PartyComposition {
                    ref characters,
                    minimum,
                } => {
                    roster
                        .iter()
                        .filter(|(_, key)| characters.contains(key))
                        .count()
                        >= usize::from(minimum)
                }
                WoodenBladeOnly => !party.battles.lloyd_non_wooden_blade_used,
                NoEscape => !party.battles.ordinary_escape_used,
                NoDeath => {
                    !party.battles.death_this_run
                        && roster.iter().all(|&(id, _)| ledger.deaths[id.index()] == 0)
                }
                NoGel => !party.battles.battle_gel_used,
                LevelDifferenceAtMost { maximum } => level_difference <= maximum,
                LevelDifferenceAtLeast { minimum } => level_difference >= minimum,
                Assists { minimum } => {
                    roster
                        .iter()
                        .map(|(id, _)| u16::from(ledger.achievements[id.index()].assist_commands))
                        .sum::<u16>()
                        >= u16::from(minimum)
                }
                Deaths { minimum } => ledger.deaths[id.index()] >= minimum,
                Survivor {
                    minimum_party,
                    maximum_alive,
                } => {
                    roster.len() >= usize::from(minimum_party)
                        && survivors <= usize::from(maximum_alive)
                }
                Items { minimum } => ledger.items[id.index()] >= minimum,
                Potions { minimum } => facts.potions >= minimum,
                Knockdowns { minimum } => facts.knockdowns >= minimum,
                WeaponChanges { minimum } => facts.weapon_changes >= minimum,
                NullifiedContacts { minimum } => facts.nullified_contacts >= minimum,
                GuardBreaks { minimum } => facts.guard_breaks >= minimum,
                HuntingStreak { minimum } => party.battles.hunting_repeats() >= minimum,
                StrategyOrders { minimum } => facts.orders_as_leader >= minimum,
                Voices { minimum } => facts.voices >= minimum,
                UnisonStarts { minimum } => facts.unison_starts >= minimum,
                NoDamageOutsideUnison => !ledger.damage_outside_unison,
                EscapeCancellations { minimum } => ledger.escape_cancellations >= minimum,
                LedEscapes { minimum } => party.battles.sheena_escapes >= minimum,
                PoisonedAtEntryAndVictory => {
                    facts.poisoned_at_entry
                        && actor
                            .conditions
                            .effective()
                            .intersects(resonance_battle::conditions::POISON)
                }
                NoArte => !facts.used_arte,
                NoRunning => !facts.ran,
                NoAttackOrHit => !facts.attacked_or_hit,
                SpellElements { mask } => facts.released_elements == mask,
            };
            if eligible {
                consider(&rule.title, when);
            }
        }
        for rule in equipment {
            consider(&rule.title, usize::MAX);
        }
        if let Some((_, title)) = pending {
            grant_title(&mut member.titles, &owner, &title, &mut notices);
        }
    }
    Ok(notices)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::battle::party::Character;
    use resonance_battle::{ActorAvailability, PreparedBattle};
    use resonance_content::{characters, session::SessionData, titles};

    fn session() -> &'static SessionData {
        super::super::test_support::native_session()
    }
    fn character(role: Character) -> CharacterKey {
        super::super::test_support::native_key(session(), u32::from(role as u8)).unwrap()
    }
    fn title(role: Character, selector: u8) -> TitleKey {
        character(role)
            .bindings::<titles::Entry>(session().namespace.as_ref().unwrap())
            .unwrap()
            .unwrap()
            .target(u32::from(selector))
            .unwrap()
            .clone()
    }
    fn item(selector: u16) -> resonance_content::items::Key {
        super::super::test_support::native_key(session(), u32::from(selector)).unwrap()
    }
    fn equipment(ids: [u16; 6]) -> [Option<resonance_content::items::Key>; 6] {
        ids.map(|id| (id != 0).then(|| item(id)))
    }
    fn award(
        rules: &resonance_content::menu_data::TitleAwardRules,
        party: &mut Party,
        roster: &[(ActorId, Character)],
        actors: &[Actor],
        ledger: &Ledger,
        encounter: u16,
        level_difference: i8,
    ) -> Vec<ResultNotice> {
        let roster: Vec<_> = roster
            .iter()
            .map(|(id, role)| (*id, character(*role)))
            .collect();
        let hard_victories_at_entry = party.battles.hard_victories;
        super::award(
            rules,
            party,
            CompletedBattle {
                roster: &roster,
                actors,
                ledger,
                hard_victories_at_entry,
            },
            &super::super::test_support::native_key(session(), u32::from(encounter)).unwrap(),
            level_difference,
        )
        .unwrap()
    }

    fn award_rules() -> resonance_content::menu_data::TitleAwardRules {
        use BattleCheck::*;
        use Character::*;
        use resonance_content::menu_data::{
            BattleTitleAward, ComboTitleAward, EquipmentRequirement, EquipmentTitleAward,
            TitleAwardRules,
        };
        let composition = |roster: [Character; 4], minimum| PartyComposition {
            characters: roster.map(character).to_vec(),
            minimum,
        };
        let women = [Colette, Raine, Sheena, Presea];
        let men = [Lloyd, Genis, Kratos, Regal];
        let battle = [
            (Lloyd, 22, true, NormalChain { minimum: 3 }),
            (Lloyd, 24, true, SoleCommand),
            (Lloyd, 25, true, Assists { minimum: 10 }),
            (Lloyd, 27, false, WoodenBladeOnly),
            (Lloyd, 28, false, HardVictories { minimum: 255 }),
            (Colette, 16, false, Theft { minimum: 400 }),
            (Colette, 17, false, PoisonedAtEntryAndVictory),
            (Colette, 18, true, RepeatedTechnique { minimum: 11 }),
            (Colette, 19, true, NoArte),
            (Colette, 20, true, NoRunning),
            (Colette, 21, false, NoDeath),
            (Genis, 16, false, WeaponChanges { minimum: 5 }),
            (Genis, 17, false, NullifiedContacts { minimum: 15 }),
            (Genis, 18, true, NoAttackOrHit),
            (Genis, 19, false, SpellElements { mask: 63 }),
            (Raine, 14, false, Items { minimum: 5 }),
            (Raine, 15, false, composition(women, 4)),
            (Raine, 16, false, Deaths { minimum: 5 }),
            (
                Raine,
                17,
                false,
                Survivor {
                    minimum_party: 2,
                    maximum_alive: 1,
                },
            ),
            (Sheena, 14, true, LedEscapes { minimum: 50 }),
            (Sheena, 15, true, EscapeCancellations { minimum: 3 }),
            (Sheena, 16, true, UnisonStarts { minimum: 2 }),
            (Sheena, 17, true, NoDamageOutsideUnison),
            (Zelos, 12, true, NormalChain { minimum: 3 }),
            (Zelos, 13, false, composition(women, 3)),
            (Zelos, 15, true, StrategyOrders { minimum: 4 }),
            (Zelos, 16, false, Voices { minimum: 50 }),
            (Presea, 12, false, GuardBreaks { minimum: 10 }),
            (Presea, 13, false, composition(men, 3)),
            (
                Presea,
                14,
                false,
                composition([Sheena, Zelos, Presea, Regal], 4),
            ),
            (Presea, 15, true, HuntingStreak { minimum: 4 }),
            (Regal, 12, false, composition(men, 4)),
            (Regal, 13, false, Potions { minimum: 5 }),
            (Regal, 14, false, LevelDifferenceAtLeast { minimum: 8 }),
            (Regal, 15, false, Knockdowns { minimum: 3 }),
            (Kratos, 10, true, NormalChain { minimum: 3 }),
        ]
        .into_iter()
        .map(|(owner, selector, manual, check)| {
            let formation = match check {
                WoodenBladeOnly => Some(19),
                NoDeath => Some(15),
                _ => None,
            };
            BattleTitleAward {
                character: character(owner),
                title: title(owner, selector),
                order: selector.into(),
                manual,
                at_entry: matches!(check, PartyComposition { .. } | HardVictories { .. }),
                formation: formation
                    .map(|id| super::super::test_support::native_key(session(), id).unwrap()),
                check,
            }
        })
        .collect();
        TitleAwardRules {
            battle,
            priorities: Default::default(),
            levels: [(20, 15), (40, 16), (100, 17)]
                .into_iter()
                .map(
                    |(minimum, selector)| resonance_content::menu_data::LevelTitleAward {
                        character: character(Character::Lloyd),
                        title: title(Character::Lloyd, selector),
                        minimum,
                    },
                )
                .collect(),
            combos: [(10, 18), (30, 19), (60, 20), (100, 21)]
                .into_iter()
                .map(|(minimum, selector)| ComboTitleAward {
                    character: character(Character::Lloyd),
                    title: title(Character::Lloyd, selector),
                    minimum,
                })
                .collect(),
            equipment: vec![EquipmentTitleAward {
                character: character(Character::Zelos),
                title: title(Character::Zelos, 14),
                order: 14,
                check_leader: false,
                requirements: [
                    (vec![titles::Slot::Weapon], vec![238]),
                    (vec![titles::Slot::Body], vec![288]),
                    (vec![titles::Slot::Head], vec![330]),
                    (
                        vec![titles::Slot::Accessory1, titles::Slot::Accessory2],
                        vec![444],
                    ),
                    (vec![titles::Slot::Arm], vec![375, 366]),
                ]
                .into_iter()
                .map(|(slots, items)| EquipmentRequirement {
                    slots,
                    items: items.into_iter().map(item).collect(),
                })
                .collect(),
            }],
        }
    }

    fn fixture(role: Character) -> (Party, Actor, Ledger) {
        let menus = session().rules.as_ref().unwrap();
        let mut party = Party::new(session(), Default::default()).unwrap();
        let owner = character(role);
        party.formation = vec![owner.clone()];
        let member = &mut party.members[role as usize - 1];
        member.level = 1;
        member.titles.clear();
        let loadout = crate::battle::party::loadout(menus, member, session()).unwrap();
        let actor =
            crate::battle::party::actor(&loadout, member, Control::Manual, [0.; 3], 0.).unwrap();
        let ledger = PreparedBattle::new(
            vec![(actor.clone(), Default::default())],
            Default::default(),
            1,
        )
        .unwrap()
        .finish()
        .unwrap()
        .ledger()
        .clone();
        (party, actor, ledger)
    }

    fn awarded(
        party: &mut Party,
        actor: Option<&Actor>,
        ledger: &Ledger,
        encounter: u16,
    ) -> Vec<u8> {
        let role = session()
            .catalogue::<characters::Entry>()
            .unwrap()
            .get(&party.formation[0])
            .unwrap()
            .native_role
            .unwrap();
        let roster: Vec<_> = actor
            .into_iter()
            .map(|_| (ActorId::from_index(0).unwrap(), role))
            .collect();
        let actors: Vec<_> = actor.into_iter().cloned().collect();
        let mut titles: Vec<_> = award(
            &award_rules(),
            party,
            &roster,
            &actors,
            ledger,
            encounter,
            0,
        )
        .into_iter()
        .map(|notice| match notice {
            ResultNotice::Title { title, .. } => u8::try_from(
                character(role)
                    .bindings::<titles::Entry>(session().namespace.as_ref().unwrap())
                    .unwrap()
                    .unwrap()
                    .original(&title)
                    .unwrap(),
            )
            .unwrap(),
            _ => unreachable!(),
        })
        .collect();
        titles.sort_unstable();
        titles
    }

    #[test]
    fn level_awards_follow_prepared_thresholds_and_preserve_saved_eligibility() -> anyhow::Result<()>
    {
        let (mut party, mut actor, ledger) = fixture(Character::Sheena);
        let rules = resonance_content::menu_data::TitleAwardRules {
            levels: vec![resonance_content::menu_data::LevelTitleAward {
                character: character(Character::Sheena),
                title: title(Character::Sheena, 11),
                minimum: 23,
            }],
            ..Default::default()
        };
        let roster = [(ActorId::from_index(0)?, Character::Sheena)];
        party.members[4].level = 22;
        assert!(award(&rules, &mut party, &roster, &[actor.clone()], &ledger, 0, 0).is_empty());
        party.members[4].level = 23;
        actor.availability = ActorAvailability::Dead;
        assert!(award(&rules, &mut party, &roster, &[actor.clone()], &ledger, 0, 0).is_empty());
        actor.availability = ActorAvailability::Active;
        assert!(matches!(
            award(&rules, &mut party, &roster, &[actor], &ledger, 0, 0).as_slice(),
            [ResultNotice::Title { character: owner, title: key }]
                if owner == &character(Character::Sheena) && key == &title(Character::Sheena, 11)
        ));
        let mut restored: Party = serde_json::from_slice(&serde_json::to_vec(&party)?)?;
        assert!(award(&rules, &mut restored, &[], &[], &ledger, 0, 0).is_empty());
        restored.members[4].titles.clear();
        restored.members[4].ailments.petrified = true;
        assert!(award(&rules, &mut restored, &[], &[], &ledger, 0, 0).is_empty());
        restored.members[4].ailments.petrified = false;
        assert_eq!(
            award(&rules, &mut restored, &[], &[], &ledger, 0, 0).len(),
            1
        );
        Ok(())
    }

    #[test]
    fn combo_rules_use_declared_recipient_and_threshold_with_final_eligibility()
    -> anyhow::Result<()> {
        use resonance_content::menu_data::{ComboTitleAward, TitleAwardRules};
        let (mut party, mut actor, mut ledger) = fixture(Character::Sheena);
        let rules = TitleAwardRules {
            combos: vec![ComboTitleAward {
                character: character(Character::Sheena),
                title: title(Character::Sheena, 11),
                minimum: 23,
            }],
            ..Default::default()
        };
        let roster = [(ActorId::from_index(0)?, Character::Sheena)];
        ledger.maximum_combo = 22;
        assert!(award(&rules, &mut party, &roster, &[actor.clone()], &ledger, 0, 0).is_empty());
        ledger.maximum_combo = 23;
        assert!(award(&rules, &mut party, &[], &[], &ledger, 0, 0).is_empty());
        actor.availability = ActorAvailability::Dead;
        assert!(award(&rules, &mut party, &roster, &[actor.clone()], &ledger, 0, 0).is_empty());
        actor.availability = ActorAvailability::Active;
        let mut ranked = rules.clone();
        ranked.priorities.insert(title(Character::Sheena, 11), 20);
        assert!(
            award(
                &ranked,
                &mut party,
                &roster,
                &[actor.clone()],
                &ledger,
                0,
                0
            )
            .is_empty()
        );
        assert!(matches!(
            award(&rules, &mut party, &roster, &[actor.clone()], &ledger, 0, 0).as_slice(),
            [ResultNotice::Title { character: owner, title: key }]
                if owner == &character(Character::Sheena) && key == &title(Character::Sheena, 11)
        ));
        assert!(award(&rules, &mut party, &roster, &[actor], &ledger, 0, 0).is_empty());
        Ok(())
    }

    #[test]
    fn completed_battle_grants_all_eligible_titles_once() {
        let (mut party, mut actor, mut ledger) = fixture(Character::Lloyd);
        party.members[0].level = 100;
        party.members[0].titles.insert(title(Character::Lloyd, 18));
        ledger.maximum_combo = 100;
        ledger.achievements[0].title_milestones = vec![(TitleMilestone::NormalChain(3), 0, true)];
        ledger.achievements[0].assist_commands = 10;
        actor.availability = ActorAvailability::Dead;
        assert!(awarded(&mut party, Some(&actor), &ledger, 19).is_empty());
        actor.availability = ActorAvailability::Active;
        assert_eq!(
            awarded(&mut party, Some(&actor), &ledger, 19),
            [15, 16, 17, 19, 20, 21, 22, 25, 27]
        );
        assert!(awarded(&mut party, Some(&actor), &ledger, 19).is_empty());

        party.members[0].titles.clear();
        assert_eq!(awarded(&mut party, None, &ledger, 19), [15, 16, 17]);
    }

    #[test]
    fn ranked_titles_skip_owned_awards_and_respect_combat_order_and_overrides() {
        let (mut party, actor, mut ledger) = fixture(Character::Lloyd);
        let mut rules = award_rules();
        let lloyd = |id| title(Character::Lloyd, id);
        for (priority, ids) in [
            (0, &[27][..]),
            (10, &[28]),
            (20, &[18, 19, 20, 21, 22, 24]),
            (30, &[25]),
            (60, &[15, 16, 17]),
        ] {
            for &id in ids {
                rules.priorities.insert(lloyd(id), priority);
            }
        }
        party.members[0].level = 100;
        party.members[0].titles.insert(lloyd(18));
        party.battles.hard_victories = 255;
        ledger.achievements[0].title_combo = 100;
        ledger.achievements[0].assist_commands = 10;
        ledger.achievements[0].title_milestones = vec![
            (TitleMilestone::SoleCommand, 20, true),
            (TitleMilestone::NormalChain(3), 50, true),
        ];
        let roster = [(ActorId::from_index(0).unwrap(), Character::Lloyd)];
        // A revival can make Lloyd eligible for live checks after missing entry.
        ledger.achievements[0].available_at_entry = false;
        let revived = award(
            &rules,
            &mut party.clone(),
            &roster,
            std::slice::from_ref(&actor),
            &ledger,
            0,
            0,
        );
        assert!(
            matches!(revived.as_slice(), [ResultNotice::Title { title, .. }] if *title == lloyd(24))
        );
        ledger.achievements[0].available_at_entry = true;
        for id in [27, 28, 24, 19, 22, 20, 21, 25, 15, 16, 17] {
            let (participants, actors) = if id == 16 {
                (&[][..], &[][..])
            } else {
                (&roster[..], std::slice::from_ref(&actor))
            };
            let notices = award(&rules, &mut party, participants, actors, &ledger, 19, 0);
            assert!(
                matches!(notices.as_slice(), [ResultNotice::Title { title, .. }] if *title == lloyd(id))
            );
        }
    }

    #[test]
    fn item_title_uses_the_recipients_actor_slot() {
        let (mut party, actor, mut ledger) = fixture(Character::Raine);
        let roster = [(ActorId::from_index(1).unwrap(), Character::Raine)];
        let actors = [actor.clone(), actor];
        ledger.items = vec![5, 4];
        ledger.deaths.resize(2, 0);
        ledger.achievements.resize_with(2, Default::default);
        assert!(award(&award_rules(), &mut party, &roster, &actors, &ledger, 0, 0).is_empty());
        ledger.items[1] = 5;
        assert!(
            matches!(award(&award_rules(), &mut party, &roster, &actors, &ledger, 0, 0).as_slice(),
            [ResultNotice::Title { character: owner, title: key }] if owner == &character(Character::Raine) && key == &title(Character::Raine, 14))
        );
    }

    #[test]
    fn escape_achievements_can_be_awarded_together() {
        let (mut party, actor, mut ledger) = fixture(Character::Sheena);
        ledger.damage_outside_unison = true;
        ledger.escape_cancellations = 3;
        party.battles.sheena_escapes = 50;
        assert_eq!(awarded(&mut party, Some(&actor), &ledger, 0), [14, 15]);
    }

    #[test]
    fn equipment_checks_use_the_recipient_unless_the_rule_selects_the_leader() {
        let (mut party, mut actor, ledger) = fixture(Character::Zelos);
        let equipment = equipment([238, 288, 330, 444, 0, 366]);
        party.members[0].equipment = equipment.clone();
        assert!(awarded(&mut party, Some(&actor), &ledger, 0).is_empty());
        actor.control = Control::Auto;
        let mut rules = award_rules();
        rules.equipment[0].check_leader = true;
        let roster = [
            (ActorId::from_index(0).unwrap(), Character::Zelos),
            (ActorId::from_index(1).unwrap(), Character::Lloyd),
        ];
        let mut actors = [actor.clone(), actor.clone()];
        actors[1].control = Control::Manual;
        assert_eq!(
            award(&rules, &mut party.clone(), &roster, &actors, &ledger, 0, 0).len(),
            1
        );
        party.members[0].equipment = Default::default();
        party.members[Character::Zelos as usize - 1].equipment = equipment;
        assert!(award(&rules, &mut party, &roster, &actors, &ledger, 0, 0).is_empty());
        actors[1].control = Control::Auto;
        assert_eq!(
            award(&rules, &mut party.clone(), &roster, &actors, &ledger, 0, 0).len(),
            1
        );
        assert_eq!(awarded(&mut party, Some(&actor), &ledger, 0), [14]);
    }

    #[test]
    fn equipment_rules_follow_declared_recipient_and_keep_shipped_notice_order()
    -> anyhow::Result<()> {
        let (mut party, actor, mut ledger) = fixture(Character::Zelos);
        party.members[5].equipment = equipment([238, 288, 330, 0, 444, 375]);
        ledger.achievements[0].title_milestones = vec![(TitleMilestone::NormalChain(3), 0, true)];
        ledger.achievements[0].orders_as_leader = 4;
        ledger.achievements[0].voices = 50;
        let roster = [
            Character::Zelos,
            Character::Colette,
            Character::Raine,
            Character::Sheena,
        ]
        .into_iter()
        .enumerate()
        .map(|(i, c)| Ok((ActorId::from_index(i)?, c)))
        .collect::<anyhow::Result<Vec<_>>>()?;
        // A second equipment rule follows Gilgamesh despite its earlier menu position.
        let mut rules = award_rules();
        let mut extra = rules.equipment[0].clone();
        extra.title = title(Character::Zelos, 11);
        rules.equipment.push(extra);
        let notices = award(&rules, &mut party, &roster, &vec![actor; 4], &ledger, 0, 0);
        assert_eq!(
            notices
                .iter()
                .map(|notice| match notice {
                    ResultNotice::Title { title: key, .. } => character(Character::Zelos)
                        .bindings::<titles::Entry>(session().namespace.as_ref().unwrap())
                        .unwrap()
                        .unwrap()
                        .original(key)
                        .unwrap()
                        as u8,
                    _ => unreachable!(),
                })
                .collect::<Vec<_>>(),
            [12, 13, 14, 11, 15, 16]
        );

        let (mut party, mut actor, ledger) = fixture(Character::Sheena);
        let mut rules = award_rules();
        rules.equipment[0].character = character(Character::Sheena);
        rules.equipment[0].title = title(Character::Sheena, 11);
        rules.equipment[0].requirements[0].items = vec![item(239)];
        let roster = [(ActorId::from_index(0)?, Character::Sheena)];
        let mut ledger = ledger;
        ledger.damage_outside_unison = true;
        party.members[4].equipment = equipment([238, 288, 330, 444, 0, 366]);
        assert!(award(&rules, &mut party, &roster, &[actor.clone()], &ledger, 0, 0).is_empty());
        party.members[4].equipment[0] = Some(item(239));
        assert!(award(&rules, &mut party, &[], &[], &ledger, 0, 0).is_empty());
        actor.availability = ActorAvailability::Dead;
        assert!(award(&rules, &mut party, &roster, &[actor.clone()], &ledger, 0, 0).is_empty());
        actor.availability = ActorAvailability::Active;
        assert!(matches!(
            award(&rules, &mut party, &roster, &[actor.clone()], &ledger, 0, 0).as_slice(),
            [ResultNotice::Title { character: owner, title: key }]
                if owner == &character(Character::Sheena) && key == &title(Character::Sheena, 11)
        ));
        assert!(award(&rules, &mut party, &roster, &[actor], &ledger, 0, 0).is_empty());
        Ok(())
    }

    #[test]
    fn battle_title_thresholds_require_the_full_count_and_award_once() {
        type Counter = fn(&mut Party, &mut Ledger, u16);
        let cases: &[(Character, u8, u16, bool, Counter)] = &[
            (Character::Lloyd, 24, 1, false, |_, l, n| {
                l.achievements[0].title_milestones = if n == 0 {
                    vec![]
                } else {
                    vec![(TitleMilestone::SoleCommand, 0, true)]
                };
            }),
            (Character::Lloyd, 28, 255, false, |p, _, n| {
                p.battles.hard_victories = n
            }),
            (Character::Colette, 16, 400, false, |_, l, n| {
                l.achievements[0].title_milestones = vec![(TitleMilestone::Theft(n), 0, false)];
            }),
            (Character::Colette, 17, 1, false, |_, l, n| {
                l.achievements[0].poisoned_at_entry = n != 0
            }),
            (Character::Colette, 18, 11, false, |_, l, n| {
                l.achievements[0].title_milestones =
                    vec![(TitleMilestone::RepeatedTechnique(n), 0, true)]
            }),
            (Character::Genis, 16, 5, false, |_, l, n| {
                l.achievements[0].weapon_changes = n as u8
            }),
            (Character::Genis, 17, 15, false, |_, l, n| {
                l.achievements[0].nullified_contacts = n as u8
            }),
            (Character::Genis, 19, 6, false, |_, l, n| {
                l.achievements[0].released_elements = (1 << n) - 1
            }),
            (Character::Raine, 16, 5, false, |_, l, n| {
                l.deaths[0] = n as u8
            }),
            (Character::Sheena, 16, 2, true, |_, l, n| {
                l.achievements[0].unison_starts = n as u8
            }),
            (Character::Zelos, 12, 3, false, |_, l, n| {
                l.achievements[0].title_milestones =
                    vec![(TitleMilestone::NormalChain(n as u8), 0, true)]
            }),
            (Character::Zelos, 15, 4, true, |_, l, n| {
                l.achievements[0].orders_as_leader = n as u8
            }),
            (Character::Zelos, 16, 50, false, |_, l, n| {
                l.achievements[0].voices = n as u8
            }),
            (Character::Presea, 12, 10, false, |_, l, n| {
                l.achievements[0].guard_breaks = n as u8
            }),
            (Character::Presea, 15, 5, true, |p, _, n| {
                p.battles.hunting_streak = n as u8
            }),
            (Character::Regal, 13, 5, false, |_, l, n| {
                l.achievements[0].potions = n as u8
            }),
            (Character::Regal, 15, 3, false, |_, l, n| {
                l.achievements[0].knockdowns = n as u8
            }),
            (Character::Kratos, 10, 3, false, |_, l, n| {
                l.achievements[0].title_milestones =
                    vec![(TitleMilestone::NormalChain(n as u8), 0, true)]
            }),
        ];
        for &(character, title, threshold, needs_control, set) in cases {
            let (mut party, mut actor, mut ledger) = fixture(character);
            if character == Character::Colette && title == 17 {
                actor.conditions = resonance_battle::conditions::Conditions::new(
                    resonance_battle::conditions::Layers {
                        base: resonance_battle::conditions::POISON,
                        ..Default::default()
                    },
                );
            }
            set(&mut party, &mut ledger, threshold - 1);
            assert!(
                !awarded(&mut party, Some(&actor), &ledger, 0).contains(&title),
                "{character:?}: {title}"
            );
            set(&mut party, &mut ledger, threshold);
            actor.control = Control::Auto;
            assert_eq!(
                awarded(&mut party, Some(&actor), &ledger, 0).contains(&title),
                !needs_control,
                "{character:?}: {title}"
            );
            if needs_control {
                actor.control = Control::Manual;
                assert!(
                    awarded(&mut party, Some(&actor), &ledger, 0).contains(&title),
                    "{character:?}: {title}"
                );
            }
            assert!(!awarded(&mut party, Some(&actor), &ledger, 0).contains(&title));
        }
    }

    #[test]
    fn command_titles_check_party_assists_leader_orders_and_control() {
        for (character, title) in [(Character::Lloyd, 25), (Character::Zelos, 15)] {
            let (mut party, mut actor, mut ledger) = fixture(character);
            let mut other = ledger.achievements[0].clone();
            other.assist_commands = 10;
            other.orders_as_leader = 4;
            ledger.achievements.push(other.clone());
            assert!(!awarded(&mut party, Some(&actor), &ledger, 0).contains(&title));
            let mut rules = award_rules();
            rules.priorities.insert(self::title(character, title), 30);
            let roster = [
                (ActorId::from_index(0).unwrap(), character),
                (ActorId::from_index(1).unwrap(), Character::Raine),
            ];
            let checked = |actor: &Actor, ledger: &Ledger| {
                !award(
                    &rules,
                    &mut party.clone(),
                    &roster,
                    &[actor.clone(), actor.clone()],
                    ledger,
                    0,
                    0,
                )
                .is_empty()
            };
            assert_eq!(checked(&actor, &ledger), character == Character::Lloyd);
            ledger.achievements[0] = other;
            assert!(checked(&actor, &ledger));
            actor.control = Control::Auto;
            assert!(!checked(&actor, &ledger));
            assert!(!awarded(&mut party, Some(&actor), &ledger, 0).contains(&title));
        }
    }

    #[test]
    fn restraint_titles_reject_disqualifying_actions() {
        for (character, title) in [
            (Character::Colette, 19),
            (Character::Colette, 20),
            (Character::Genis, 18),
            (Character::Sheena, 17),
        ] {
            let (mut party, mut actor, mut ledger) = fixture(character);
            ledger.achievements[0].unison_starts = 1;
            match (character, title) {
                (Character::Colette, 19) => ledger.achievements[0].used_arte = true,
                (Character::Colette, _) => ledger.achievements[0].ran = true,
                (Character::Genis, _) => ledger.achievements[0].attacked_or_hit = true,
                _ => ledger.damage_outside_unison = true,
            }
            assert!(!awarded(&mut party, Some(&actor), &ledger, 0).contains(&title));
            ledger.achievements[0] = Default::default();
            ledger.achievements[0].unison_starts = 1;
            ledger.damage_outside_unison = false;
            actor.control = Control::Auto;
            assert!(!awarded(&mut party, Some(&actor), &ledger, 0).contains(&title));
            actor.control = Control::Manual;
            assert!(awarded(&mut party, Some(&actor), &ledger, 0).contains(&title));
        }
    }

    #[test]
    fn composition_titles_use_active_members_not_reserves() {
        for (character, title, formation) in [
            (Character::Raine, 15, [4, 2, 5, 7]),
            (Character::Zelos, 13, [6, 2, 4, 5]),
            (Character::Presea, 13, [7, 1, 3, 8]),
            (Character::Presea, 14, [7, 5, 6, 8]),
            (Character::Regal, 12, [8, 1, 3, 9]),
        ] {
            let (mut party, actor, mut ledger) = fixture(character);
            party.formation = formation
                .map(|id| self::character(Character::try_from(id).unwrap()))
                .to_vec();
            let actors = vec![actor; 4];
            let roster: Vec<_> = formation
                .into_iter()
                .enumerate()
                .map(|(i, c)| {
                    (
                        ActorId::from_index(i).unwrap(),
                        Character::try_from(c).unwrap(),
                    )
                })
                .collect();
            ledger.achievements.resize_with(4, Default::default);
            ledger.items.resize(4, 0);
            ledger.deaths.resize(4, 0);
            let granted = |notices: Vec<ResultNotice>| {
                notices.iter().any(|notice| matches!(notice, ResultNotice::Title { character: c, title: t } if c == &self::character(character) && t == &self::title(character, title)))
            };
            assert!(!granted(award(
                &award_rules(),
                &mut party,
                &roster[..3],
                &actors,
                &ledger,
                0,
                0
            )));
            let mut rules = award_rules();
            rules.priorities.insert(self::title(character, title), 10);
            ledger.achievements[0].available_at_entry = false;
            assert!(!granted(award(
                &rules, &mut party, &roster, &actors, &ledger, 0, 0
            )));
            ledger.achievements[0].available_at_entry = true;
            assert!(granted(award(
                &award_rules(),
                &mut party,
                &roster,
                &actors,
                &ledger,
                0,
                0
            )));
        }
    }

    #[test]
    fn survivor_and_level_difference_use_the_active_encounter() {
        let (mut party, actor, mut ledger) = fixture(Character::Raine);
        ledger.achievements.resize_with(2, Default::default);
        let roster = [
            (ActorId::from_index(0).unwrap(), Character::Raine),
            (ActorId::from_index(1).unwrap(), Character::Lloyd),
        ];
        let mut actors = vec![actor.clone(), actor];
        assert!(
            !award(&award_rules(), &mut party, &roster, &actors, &ledger, 0, 0)
                .iter()
                .any(|n| matches!(n, ResultNotice::Title { title: key, .. } if key == &title(Character::Raine, 17)))
        );
        actors[1].availability = ActorAvailability::Dead;
        assert!(
            award(&award_rules(), &mut party, &roster, &actors, &ledger, 0, 0)
                .iter()
                .any(|n| matches!(n, ResultNotice::Title { title: key, .. } if key == &title(Character::Raine, 17)))
        );
        let (mut party, actor, ledger) = fixture(Character::Regal);
        let roster = [(ActorId::from_index(0).unwrap(), Character::Regal)];
        assert!(
            award(
                &award_rules(),
                &mut party,
                &roster,
                std::slice::from_ref(&actor),
                &ledger,
                0,
                7
            )
            .is_empty()
        );
        assert!(matches!(
            award(&award_rules(), &mut party, &roster, &[actor], &ledger, 0, 8).as_slice(),
            [ResultNotice::Title { title: key, .. }] if key == &title(Character::Regal, 14)
        ));
    }

    #[test]
    fn story_challenges_include_deaths_in_the_winning_battle() {
        let (mut party, actor, mut ledger) = fixture(Character::Colette);
        ledger.deaths[0] = 1;
        assert!(!awarded(&mut party, Some(&actor), &ledger, 15).contains(&21));
        ledger.deaths[0] = 0;
        party
            .battles
            .record_actor_result(&character(Character::Sheena), 0, 1, 0);
        assert!(!awarded(&mut party, Some(&actor), &ledger, 15).contains(&21));
        // A new run can retain lifetime deaths without losing title eligibility.
        party.battles.death_this_run = false;
        assert!(awarded(&mut party, Some(&actor), &ledger, 15).contains(&21));
    }
}
