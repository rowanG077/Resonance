use super::{CharacterKey, ResultNotice, TitleKey};
use crate::battle::party::Character;
use anyhow::{Context, Result};
use resonance_battle::{Actor, ActorId, Control, Ledger};
use resonance_content::{characters, resources::NativeBindings, session::SessionData, titles};
use resonance_events::party::{Member, Party};
use std::collections::BTreeMap;
use symphonia_constants::{FormationId, TechniqueId, TitleId};

fn grant_title(
    member: &mut Member,
    owner: &CharacterKey,
    title: &TitleKey,
    earned: &mut Vec<ResultNotice>,
) {
    if member.titles.insert(title.clone()) {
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
}

/// Grant every newly eligible title from the completed battle and final party state.
pub(super) fn award(
    rules: &resonance_content::menu_data::TitleAwardRules,
    party: &mut Party,
    CompletedBattle {
        roster,
        actors,
        ledger,
    }: CompletedBattle<'_>,
    session: &SessionData,
    encounter: &resonance_content::battle_rules::FormationKey,
    level_difference: i8,
) -> Result<Vec<ResultNotice>> {
    let catalogue = session.catalogue::<characters::Entry>()?;
    let roles = roster
        .iter()
        .map(|(_, owner)| Ok(catalogue.get(owner)?.native_role))
        .collect::<Result<Vec<_>>>()?;
    let women = roles
        .iter()
        .filter(|role| {
            matches!(
                role,
                Some(Character::Colette | Character::Raine | Character::Sheena | Character::Presea)
            )
        })
        .count();
    let men = roles
        .iter()
        .filter(|role| {
            matches!(
                role,
                Some(
                    Character::Lloyd
                        | Character::Genis
                        | Character::Zelos
                        | Character::Regal
                        | Character::Kratos
                )
            )
        })
        .count();
    let survivors = roster
        .iter()
        .filter(|(id, _)| actors[id.index()].available())
        .count();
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
        for rule in &rules.levels {
            if owner == rule.character && level >= rule.minimum {
                grant_title(member, &owner, &rule.title, &mut notices);
            }
        }
        let Some((id, actor)) = actor else {
            continue;
        };
        for rule in &rules.combos {
            if owner == rule.character && ledger.maximum_combo >= rule.minimum {
                grant_title(member, &owner, &rule.title, &mut notices);
            }
        }
        let mut equipment = rules.equipment.iter();
        let mut grant_equipment = |member: &mut Member, notices: &mut Vec<_>| {
            for rule in equipment.by_ref() {
                if owner == rule.character && rule.matches(&member.equipment) {
                    grant_title(member, &owner, &rule.title, notices);
                }
            }
        };
        let facts = &ledger.achievements[id.index()];
        if let Some(role) = catalogue.get(&owner)?.native_role {
            let namespace = session
                .namespace
                .as_ref()
                .context("native title awards need captured metadata")?;
            let is_encounter = |selector: FormationId| -> Result<bool> {
                Ok(namespace
                    .native_asset_if_bound("formation", selector.into())?
                    .is_some_and(|asset| asset.key == encounter.as_str()))
            };
            // Several original selectors can refer to the same learned arte.
            let mut steal_uses = 0u32;
            if role == Character::Colette
                && namespace.contains_key(resonance_content::arte::document::BINDINGS)
            {
                let bindings = namespace
                    .document::<NativeBindings<resonance_content::arte::document::Entry>>(
                        resonance_content::arte::document::BINDINGS,
                    )?;
                let thief = bindings.find(TechniqueId::ItemThief.into());
                let rover = bindings.find(TechniqueId::ItemRover.into());
                for key in thief
                    .into_iter()
                    .chain(rover.filter(|key| Some(*key) != thief))
                {
                    steal_uses +=
                        u32::from(member.technique_uses.get(key).copied().unwrap_or_default());
                }
            }
            let mut grant = |eligible: bool, title: TitleId| -> Result<()> {
                // Zelos checks equipment between Casanova and Commander-in-Chief,
                // even when neither achievement is earned.
                if title == TitleId::ZelosCommanderInChief {
                    grant_equipment(member, &mut notices);
                }
                if eligible {
                    let key = namespace
                        .document::<BTreeMap<CharacterKey, NativeBindings<titles::Entry>>>(
                            "bindings/titles.jsonc",
                        )?
                        .get(&owner)
                        .context("native title owner is missing")?
                        .target(u32::from(title.local_id()))?;
                    grant_title(member, &owner, key, &mut notices);
                }
                Ok(())
            };
            match role {
                Character::Lloyd => {
                    grant(
                        manual && ledger.normal_variety[id.index()] >= 3,
                        TitleId::LloydTetraSlash,
                    )?;
                    grant(facts.commanded_alone, TitleId::LloydLoneGeneral)?;
                    grant(facts.assist_commands >= 10, TitleId::LloydBoorishGeneral)?;
                    grant(party.battles.hard_victories >= 256, TitleId::LloydBerserker)?;
                    grant(
                        is_encounter(FormationId::YuanAndBotta)?
                            && !party.battles.ordinary_escape_used,
                        TitleId::LloydBraveSoul,
                    )?;
                    grant(
                        is_encounter(FormationId::Rodyle)? && level_difference <= -8,
                        TitleId::LloydGungHo,
                    )?;
                    grant(
                        is_encounter(FormationId::Kilia)?
                            && !party.battles.lloyd_non_wooden_blade_used,
                        TitleId::LloydEternalApprentice,
                    )?;
                }
                Character::Colette => {
                    grant(steal_uses >= 400, TitleId::ColetteLittlePickpocket)?;
                    grant(
                        facts.stayed_poisoned
                            && actor
                                .conditions
                                .effective()
                                .intersects(resonance_battle::conditions::POISON),
                        TitleId::ColetteOblivious,
                    )?;
                    grant(
                        manual && facts.repeated_technique >= 10,
                        TitleId::ColetteSingleMinded,
                    )?;
                    grant(manual && !facts.used_arte, TitleId::ColetteSelfControl)?;
                    grant(manual && !facts.ran, TitleId::ColetteDontRun)?;
                    grant(
                        is_encounter(FormationId::Iubaris)?
                            && !party.battles.death_this_run
                            && roster.iter().all(|&(id, _)| ledger.deaths[id.index()] == 0),
                        TitleId::ColetteFriendshipFirst,
                    )?;
                }
                Character::Genis => {
                    grant(facts.weapon_changes >= 5, TitleId::GenisExperimental)?;
                    grant(facts.resisted_spells >= 15, TitleId::GenisStudyHarder)?;
                    grant(manual && !facts.acted, TitleId::GenisDependent)?;
                    grant(
                        facts.spell_elements & 0b11_1111 == 0b11_1111,
                        TitleId::GenisMagicCycle,
                    )?;
                    grant(
                        is_encounter(FormationId::Pronyma)? && !party.battles.battle_gel_used,
                        TitleId::GenisIHateGels,
                    )?;
                }
                Character::Raine => {
                    grant(ledger.items[id.index()] >= 5, TitleId::RaineItemKeeper)?;
                    grant(roster.len() == 4 && women == 4, TitleId::RaineCrimsonRose)?;
                    grant(ledger.deaths[id.index()] >= 5, TitleId::RaineNeverSayNever)?;
                    grant(roster.len() >= 2 && survivors == 1, TitleId::RaineSurvivor)?;
                }
                Character::Sheena => {
                    grant(
                        manual && ledger.escape_cancellations >= 3,
                        TitleId::SheenaIndecisive,
                    )?;
                    grant(
                        manual && party.battles.sheena_escapes >= 50,
                        TitleId::SheenaChicken,
                    )?;
                    grant(
                        manual && facts.unison_starts >= 2,
                        TitleId::SheenaPartyComboist,
                    )?;
                    grant(
                        manual
                            && ledger
                                .achievements
                                .iter()
                                .any(|facts| facts.unison_starts != 0)
                            && !ledger.damage_outside_unison,
                        TitleId::SheenaComboConductor,
                    )?;
                }
                Character::Zelos => {
                    grant(
                        manual && ledger.normal_variety[id.index()] >= 3,
                        TitleId::ZelosTetraSlash,
                    )?;
                    grant(roster.len() == 4 && women == 3, TitleId::ZelosCasanova)?;
                    grant(facts.strategy_orders >= 4, TitleId::ZelosCommanderInChief)?;
                    grant(facts.voices >= 50, TitleId::ZelosLoudmouth)?;
                }
                Character::Presea => {
                    grant(facts.guard_breaks >= 10, TitleId::PreseaFragileShield)?;
                    grant(roster.len() == 4 && men == 3, TitleId::PreseaLoneGirl)?;
                    grant(
                        roster.len() == 4
                            && [
                                Character::Sheena,
                                Character::Zelos,
                                Character::Presea,
                                Character::Regal,
                            ]
                            .into_iter()
                            .all(|character| roles.contains(&Some(character))),
                        TitleId::PreseaAssociate,
                    )?;
                    grant(
                        manual && party.battles.hunting_streak >= 5,
                        TitleId::PreseaHunter,
                    )?;
                }
                Character::Regal => {
                    grant(roster.len() == 4 && men == 4, TitleId::RegalTestosterone)?;
                    grant(facts.potions >= 5, TitleId::RegalPotionKing)?;
                    grant(level_difference >= 8, TitleId::RegalWayOfTheJungle)?;
                    grant(facts.knockdowns >= 3, TitleId::RegalPratfallKing)?;
                }
                Character::Kratos => {
                    grant(
                        manual && ledger.normal_variety[id.index()] >= 3,
                        TitleId::KratosTetraSlash,
                    )?;
                }
            }
        }
        grant_equipment(member, &mut notices);
    }
    Ok(notices)
}

#[cfg(test)]
mod tests {
    use super::*;
    use resonance_battle::{ActorAvailability, PreparedBattle};

    fn session() -> &'static SessionData {
        super::super::test_support::native_session()
    }
    fn character(role: Character) -> CharacterKey {
        super::super::test_support::native_key(session(), u32::from(role as u8)).unwrap()
    }
    fn title(role: Character, selector: u8) -> TitleKey {
        session()
            .namespace
            .as_ref()
            .unwrap()
            .document::<BTreeMap<CharacterKey, NativeBindings<titles::Entry>>>(
                "bindings/titles.jsonc",
            )
            .unwrap()[&character(role)]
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
        super::award(
            rules,
            party,
            CompletedBattle {
                roster: &roster,
                actors,
                ledger,
            },
            session(),
            &super::super::test_support::native_key(session(), u32::from(encounter)).unwrap(),
            level_difference,
        )
        .unwrap()
    }

    fn award_rules() -> resonance_content::menu_data::TitleAwardRules {
        use resonance_content::menu_data::{
            ComboTitleAward, EquipmentRequirement, EquipmentTitleAward, TitleAwardRules,
        };
        TitleAwardRules {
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
        let loadout = crate::battle::party::loadout(menus, member, role).unwrap();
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
                session()
                    .namespace
                    .as_ref()
                    .unwrap()
                    .document::<BTreeMap<CharacterKey, NativeBindings<titles::Entry>>>(
                        "bindings/titles.jsonc",
                    )
                    .unwrap()[&character(role)]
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
        ledger.normal_variety[0] = 3;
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
        ledger.escape_cancellations = 3;
        party.battles.sheena_escapes = 50;
        assert_eq!(awarded(&mut party, Some(&actor), &ledger, 0), [14, 15]);
    }

    #[test]
    fn equipment_title_checks_its_wearer() {
        let (mut party, mut actor, ledger) = fixture(Character::Zelos);
        let equipment = equipment([238, 288, 330, 444, 0, 366]);
        party.members[0].equipment = equipment.clone();
        assert!(awarded(&mut party, Some(&actor), &ledger, 0).is_empty());
        party.members[Character::Zelos as usize - 1].equipment = equipment;
        actor.control = Control::Auto;
        assert_eq!(awarded(&mut party, Some(&actor), &ledger, 0), [14]);
    }

    #[test]
    fn equipment_rules_follow_declared_recipient_and_keep_shipped_notice_order()
    -> anyhow::Result<()> {
        let (mut party, actor, mut ledger) = fixture(Character::Zelos);
        party.members[5].equipment = equipment([238, 288, 330, 0, 444, 375]);
        ledger.normal_variety[0] = 3;
        ledger.achievements[0].strategy_orders = 4;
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
                    ResultNotice::Title { title: key, .. } => session()
                        .namespace
                        .as_ref()
                        .unwrap()
                        .document::<BTreeMap<CharacterKey, NativeBindings<titles::Entry>>>(
                            "bindings/titles.jsonc"
                        )
                        .unwrap()[&character(Character::Zelos)]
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
                l.achievements[0].commanded_alone = n != 0
            }),
            (Character::Lloyd, 28, 256, false, |p, _, n| {
                p.battles.hard_victories = n
            }),
            (Character::Colette, 16, 400, false, |p, _, n| {
                p.members[1].technique_uses = [
                    (
                        super::super::test_support::native_key(session(), 223).unwrap(),
                        n / 2,
                    ),
                    (
                        super::super::test_support::native_key(session(), 224).unwrap(),
                        n - n / 2,
                    ),
                ]
                .into();
            }),
            (Character::Colette, 17, 1, false, |_, l, n| {
                l.achievements[0].stayed_poisoned = n != 0
            }),
            (Character::Colette, 18, 10, true, |_, l, n| {
                l.achievements[0].repeated_technique = n
            }),
            (Character::Genis, 16, 5, false, |_, l, n| {
                l.achievements[0].weapon_changes = n as u8
            }),
            (Character::Genis, 17, 15, false, |_, l, n| {
                l.achievements[0].resisted_spells = n as u8
            }),
            (Character::Genis, 19, 6, false, |_, l, n| {
                l.achievements[0].spell_elements = (1 << n) - 1
            }),
            (Character::Raine, 16, 5, false, |_, l, n| {
                l.deaths[0] = n as u8
            }),
            (Character::Sheena, 16, 2, true, |_, l, n| {
                l.achievements[0].unison_starts = n as u8
            }),
            (Character::Zelos, 12, 3, true, |_, l, n| {
                l.normal_variety[0] = n as u8
            }),
            (Character::Zelos, 15, 4, false, |_, l, n| {
                l.achievements[0].strategy_orders = n as u8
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
            (Character::Kratos, 10, 3, true, |_, l, n| {
                l.normal_variety[0] = n as u8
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
    fn command_titles_do_not_borrow_another_actors_commands() {
        for (character, title) in [(Character::Lloyd, 25), (Character::Zelos, 15)] {
            let (mut party, mut actor, mut ledger) = fixture(character);
            let mut other = ledger.achievements[0].clone();
            other.assist_commands = 10;
            other.strategy_orders = 4;
            ledger.achievements.push(other.clone());
            assert!(!awarded(&mut party, Some(&actor), &ledger, 0).contains(&title));
            ledger.achievements[0] = other;
            actor.control = Control::Auto;
            assert!(awarded(&mut party, Some(&actor), &ledger, 0).contains(&title));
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
                (Character::Genis, _) => ledger.achievements[0].acted = true,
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
            ledger.normal_variety.resize(4, 0);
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
