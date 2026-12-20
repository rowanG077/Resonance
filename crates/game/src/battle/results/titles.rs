use super::{CharacterKey, ResultNotice, TitleKey};
use anyhow::Result;
use resonance_battle::{Actor, ActorId, Control, Ledger, TitleMilestone};
use resonance_content::{
    battle_rules::FormationKey,
    items::Key as ItemKey,
    menu_data::{TitleAward, equipment_matches},
    titles::{BattleCheck, Condition},
};
use resonance_events::party::{BattleStatistics, Member};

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
    pub encounter: &'a FormationKey,
    pub level_difference: i8,
}

impl CompletedBattle<'_> {
    /// An award triggered in combat is ordered by its first qualifying event.
    /// Final checks run after all live milestones, including combo thresholds.
    fn earned_at(
        &self,
        id: Option<ActorId>,
        rule: &TitleAward,
        history: &BattleStatistics,
        member: &Member,
        leader: Option<&[Option<ItemKey>; 6]>,
    ) -> Option<usize> {
        use BattleCheck::*;
        let (manual, at_entry, formation, check) = match &rule.award.condition {
            Condition::Level { minimum } => {
                return (member.level >= *minimum).then_some(usize::MAX);
            }
            Condition::Combo { minimum } => {
                let facts = &self.ledger.achievements[id?];
                let combo = if rule.priority.is_some() {
                    facts.title_combo
                } else {
                    self.ledger.maximum_combo
                };
                // Even positions are the gaps before, between and after live checks.
                return (combo >= *minimum).then(|| {
                    2 * facts
                        .title_milestones
                        .partition_point(|&(_, combo, _)| combo < *minimum)
                });
            }
            Condition::Equipment {
                check_leader,
                requirements,
            } => {
                id?;
                let items = if *check_leader {
                    leader?
                } else {
                    &member.equipment
                };
                return equipment_matches(requirements, items).then_some(usize::MAX);
            }
            Condition::Battle {
                manual,
                at_entry,
                formation,
                check,
            } => (*manual, *at_entry, formation, check),
        };
        let id = id?;
        let roster = self.roster;
        let ledger = self.ledger;
        let actor = &self.actors[id];
        let facts = &ledger.achievements[id];
        if at_entry && !facts.available_at_entry
            || formation
                .as_ref()
                .is_some_and(|required| required != self.encounter)
        {
            return None;
        }
        // Check control at the moment of the event, even after a later mode change.
        let live = |required| {
            facts
                .title_milestones
                .iter()
                .position(|&(seen, _, controlled)| {
                    (!manual || controlled) && seen.reaches(required)
                })
                .map(|index| 2 * index + 1)
        };
        let eligible = match *check {
            NormalChain { minimum } => return live(TitleMilestone::NormalChain(minimum)),
            RepeatedTechnique { minimum } => {
                return live(TitleMilestone::RepeatedTechnique(minimum));
            }
            Theft { minimum } => return live(TitleMilestone::Theft(minimum)),
            SoleCommand => return live(TitleMilestone::SoleCommand),
            _ if manual && actor.control == Control::Auto => false,
            HardVictories { minimum } => {
                let count = if at_entry {
                    self.hard_victories_at_entry
                } else {
                    history.hard_victories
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
            WoodenBladeOnly => !history.lloyd_non_wooden_blade_used,
            NoEscape => !history.ordinary_escape_used,
            NoDeath => {
                !history.death_this_run
                    && roster
                        .iter()
                        .all(|&(id, _)| ledger.achievements[id].deaths == 0)
            }
            NoGel => !history.battle_gel_used,
            LevelDifferenceAtMost { maximum } => self.level_difference <= maximum,
            LevelDifferenceAtLeast { minimum } => self.level_difference >= minimum,
            Assists { minimum } => {
                roster
                    .iter()
                    .map(|(id, _)| u16::from(ledger.achievements[id].assist_commands))
                    .sum::<u16>()
                    >= u16::from(minimum)
            }
            Deaths { minimum } => facts.deaths >= minimum,
            Survivor {
                minimum_party,
                maximum_alive,
            } => {
                let survivors = roster
                    .iter()
                    .filter(|(id, _)| self.actors[id].available())
                    .count();
                roster.len() >= usize::from(minimum_party)
                    && survivors <= usize::from(maximum_alive)
            }
            Items { minimum } => facts.items >= minimum,
            Potions { minimum } => facts.potions >= minimum,
            Knockdowns { minimum } => facts.knockdowns >= minimum,
            WeaponChanges { minimum } => facts.weapon_changes >= minimum,
            NullifiedContacts { minimum } => facts.nullified_contacts >= minimum,
            GuardBreaks { minimum } => facts.guard_breaks >= minimum,
            HuntingStreak { minimum } => history.hunting_repeats() >= minimum,
            StrategyOrders { minimum } => facts.orders_as_leader >= minimum,
            Voices { minimum } => facts.voices >= minimum,
            UnisonStarts { minimum } => facts.unison_starts >= minimum,
            NoDamageOutsideUnison => !ledger.damage_outside_unison,
            EscapeCancellations { minimum } => ledger.escape_cancellations >= minimum,
            LedEscapes { minimum } => history.sheena_escapes >= minimum,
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

        eligible.then_some(usize::MAX)
    }

    /// Unranked titles unlock independently. Ranked titles share one award per member.
    pub(super) fn award(
        &self,
        rules: &[TitleAward],
        party: &mut resonance_events::party::PartyData,
    ) -> Result<Vec<ResultNotice>> {
        let roster = self.roster;
        let actors = self.actors;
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
                .map(|(id, _)| *id);
            if !actor.map_or(!member.knocked_out() && !member.ailments.petrified, |id| {
                actors[id].available()
            }) {
                continue;
            }
            let mut pending = None;
            for rule in rules.iter().filter(|rule| rule.character == owner) {
                if member.titles.contains(&rule.title) {
                    continue;
                }
                let Some(order) = self.earned_at(
                    actor,
                    rule,
                    &party.battles,
                    member,
                    leader_equipment.as_ref(),
                ) else {
                    continue;
                };
                if let Some(priority) = rule.priority {
                    let rank = (priority, order);
                    if pending.is_none_or(|(previous, _)| rank < previous) {
                        pending = Some((rank, &rule.title));
                    }
                } else {
                    grant_title(&mut member.titles, &owner, &rule.title, &mut notices);
                }
            }
            if let Some((_, title)) = pending {
                grant_title(&mut member.titles, &owner, title, &mut notices);
            }
        }
        Ok(notices)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::battle::{
        party::Character::{self, *},
        results::test_support::{native_battle, native_key, native_session as session},
    };
    use resonance_battle::ActorAvailability;
    use resonance_content::{menu_data::EquipmentRequirement, titles};
    use resonance_events::party::Party;

    fn character(role: Character) -> CharacterKey {
        native_key(session(), u32::from(role as u8)).unwrap()
    }
    fn title(role: Character, selector: u8) -> TitleKey {
        // A rule consumes stable resource identities, not a loaded title
        // catalogue. Shipped bindings are exercised by the encounter tests.
        TitleKey::new(format!("titles/test-{}-{selector:02}", role as u8)).unwrap()
    }
    fn notice(role: Character, selector: u8) -> ResultNotice {
        ResultNotice::Title {
            character: character(role),
            title: title(role, selector),
        }
    }
    use crate::menu_fixture::item;
    fn equipment(ids: [u16; 6]) -> [Option<resonance_content::items::Key>; 6] {
        ids.map(|id| (id != 0).then(|| item(id)))
    }

    fn rule(owner: Character, selector: u8, condition: Condition) -> TitleAward {
        TitleAward {
            character: character(owner),
            title: title(owner, selector),
            priority: None,
            award: titles::Award {
                order: selector.into(),
                condition,
            },
        }
    }

    fn award_rules() -> Vec<TitleAward> {
        use BattleCheck::*;
        let composition = |roster: [Character; 4], minimum| PartyComposition {
            characters: roster.map(character).to_vec(),
            minimum,
        };
        let women = [Colette, Raine, Sheena, Presea];
        let men = [Lloyd, Genis, Kratos, Regal];
        let mut rules: Vec<_> = [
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
            rule(
                owner,
                selector,
                Condition::Battle {
                    manual,
                    at_entry: matches!(check, PartyComposition { .. } | HardVictories { .. }),
                    formation: formation.map(|id| native_key(session(), id).unwrap()),
                    check,
                },
            )
        })
        .collect();
        rules.extend(
            [(20, 15), (40, 16), (100, 17)]
                .map(|(minimum, selector)| rule(Lloyd, selector, Condition::Level { minimum })),
        );
        rules.extend(
            [(10, 18), (30, 19), (60, 20), (100, 21)]
                .map(|(minimum, selector)| rule(Lloyd, selector, Condition::Combo { minimum })),
        );
        rules.push(rule(
            Zelos,
            14,
            Condition::Equipment {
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
            },
        ));
        rules.sort_by_key(TitleAward::notice_order);
        rules
    }

    #[derive(Clone)]
    struct Fixture {
        rules: Vec<TitleAward>,
        party: Party,
        roster: Vec<(ActorId, CharacterKey)>,
        actors: Vec<Actor>,
        ledger: Ledger,
        encounter: u16,
        level_difference: i8,
        reserve: bool,
    }

    fn fixture(role: Character) -> Fixture {
        let mut party = Party::new(session(), Default::default()).unwrap();
        let owner = character(role);
        party.formation = vec![owner.clone()];
        let member = &mut party.members[role as usize - 1];
        member.level = 1;
        member.titles.clear();
        let loadout = crate::battle::party::loadout(member, session()).unwrap();
        let actor = loadout.standing(member).unwrap();
        let ledger = native_battle(vec![actor.clone()]).unwrap().ledger().clone();
        Fixture {
            rules: award_rules(),
            party,
            roster: vec![(ActorId::from_index(0).unwrap(), owner)],
            actors: vec![actor],
            ledger,
            encounter: 0,
            level_difference: 0,
            reserve: false,
        }
    }

    impl Fixture {
        fn rank(&mut self, role: Character, selector: u8, priority: Option<i32>) {
            let key = title(role, selector);
            for rule in self.rules.iter_mut().filter(|r| r.title == key) {
                rule.priority = priority;
            }
        }

        fn check_leader(&mut self, value: bool) {
            let Condition::Equipment { check_leader, .. } = &mut self.equipment().award.condition
            else {
                unreachable!()
            };
            *check_leader = value;
        }

        fn equipment(&mut self) -> &mut TitleAward {
            self.rules
                .iter_mut()
                .find(|r| matches!(r.award.condition, Condition::Equipment { .. }))
                .unwrap()
        }
        // Keep the award recipient's saved formation independent of the live roster.
        fn add_actors(&mut self, others: &[Character]) {
            for &role in others {
                let actor = ActorId::from_index(self.actors.len()).unwrap();
                self.roster.push((actor, character(role)));
                self.actors.push(self.actors[0].clone());
            }
        }

        fn award(&mut self) -> Vec<ResultNotice> {
            CompletedBattle {
                roster: if self.reserve { &[] } else { &self.roster },
                actors: if self.reserve { &[] } else { &self.actors },
                ledger: &self.ledger,
                hard_victories_at_entry: self.party.battles.hard_victories,
                encounter: &native_key(session(), u32::from(self.encounter)).unwrap(),
                level_difference: self.level_difference,
            }
            .award(&self.rules, &mut self.party)
            .unwrap()
        }

        fn sorted(&mut self) -> Vec<ResultNotice> {
            let mut notices = self.award();
            notices.sort_by_key(|notice| match notice {
                ResultNotice::Title { title, .. } => title.clone(),
                _ => unreachable!(),
            });
            notices
        }
    }

    resonance_content::scenarios! {
        level_awards_follow_prepared_thresholds_and_preserve_saved_eligibility(
            f = fixture(Sheena)
        ) {
            {
                f.rules = vec![rule(Sheena, 11, Condition::Level { minimum: 23 })];
                f.party.members[4].level = 22;
            } => [f.award().is_empty()];
            {
                f.party.members[4].level = 23;
                f.actors[0].availability = ActorAvailability::Dead;
            } => [f.award().is_empty()];
            { f.actors[0].availability = ActorAvailability::Active; } =>
                [f.award() => [notice(Sheena, 11)]];
            {
                f.party = serde_json::from_slice(&serde_json::to_vec(&f.party)?)?;
                f.reserve = true;
            } => [f.award().is_empty()];
            {
                f.party.members[4].titles.clear();
                f.party.members[4].ailments.petrified = true;
            } => [f.award().is_empty()];
            { f.party.members[4].ailments.petrified = false; } =>
                [f.award() => [notice(Sheena, 11)]];
        }

        combo_rules_use_declared_recipient_and_threshold_with_final_eligibility(
            f = fixture(Sheena)
        ) {
            {
                f.rules = vec![rule(Sheena, 11, Condition::Combo { minimum: 23 })];
                f.ledger.maximum_combo = 22;
            } => [f.award().is_empty()];
            {
                f.ledger.maximum_combo = 23;
                f.reserve = true;
            } => [f.award().is_empty()];
            {
                f.reserve = false;
                f.actors[0].availability = ActorAvailability::Dead;
            } => [f.award().is_empty()];
            {
                f.actors[0].availability = ActorAvailability::Active;
                f.rank(Sheena, 11, Some(20));
            } => [f.award().is_empty()];
            { f.rank(Sheena, 11, None); } =>
                [f.award() => [notice(Sheena, 11)], f.award().is_empty()];
        }

        completed_battle_grants_all_eligible_titles_once(f = fixture(Lloyd)) {
            {
                f.encounter = 19;
                f.party.members[0].level = 100;
                f.party.members[0].titles.insert(title(Lloyd, 18));
                f.ledger.maximum_combo = 100;
                f.ledger.achievements[0].title_milestones =
                    vec![(TitleMilestone::NormalChain(3), 0, true)];
                f.ledger.achievements[0].assist_commands = 10;
                f.actors[0].availability = ActorAvailability::Dead;
            } => [f.award().is_empty()];
            { f.actors[0].availability = ActorAvailability::Active; } => [
                f.sorted() => [15, 16, 17, 19, 20, 21, 22, 25, 27].map(|id| notice(Lloyd, id)), f.award().is_empty(),
            ];
            {
                f.party.members[0].titles.clear();
                f.reserve = true;
            } => [f.sorted() => [15, 16, 17].map(|id| notice(Lloyd, id))];
        }
    }

    #[test]
    fn ranked_titles_skip_owned_awards_and_respect_combat_order_and_overrides() {
        let mut f = fixture(Lloyd);
        for (priority, ids) in [
            (0, &[27][..]),
            (10, &[28]),
            (20, &[18, 19, 20, 21, 22, 24]),
            (30, &[25]),
            (60, &[15, 16, 17]),
        ] {
            for &id in ids {
                f.rank(Lloyd, id, Some(priority));
            }
        }
        f.party.members[0].level = 100;
        f.party.members[0].titles.insert(title(Lloyd, 18));
        f.party.battles.hard_victories = 255;
        let facts = &mut f.ledger.achievements[0];
        facts.title_combo = 100;
        facts.assist_commands = 10;
        facts.title_milestones = vec![
            (TitleMilestone::SoleCommand, 20, true),
            (TitleMilestone::NormalChain(3), 50, true),
        ];
        // A revival can make Lloyd eligible for live checks after missing entry.
        facts.available_at_entry = false;
        assert_eq!(f.clone().award(), [notice(Lloyd, 24)]);
        f.ledger.achievements[0].available_at_entry = true;
        f.encounter = 19;
        for id in [27, 28, 24, 19, 22, 20, 21, 25, 15, 16, 17] {
            f.reserve = id == 16;
            assert_eq!(f.award(), [notice(Lloyd, id)]);
        }
    }

    #[test]
    fn item_title_uses_the_recipients_actor_slot() {
        let mut f = fixture(Raine);
        f.roster[0].0 = ActorId::from_index(1).unwrap();
        f.actors.push(f.actors[0].clone());
        f.ledger.achievements.resize_with(2, Default::default);
        f.ledger.achievements[0].items = 5;
        f.ledger.achievements[1].items = 4;
        assert!(f.award().is_empty());
        f.ledger.achievements[1].items = 5;
        assert_eq!(f.award(), [notice(Raine, 14)]);
    }

    #[test]
    fn escape_achievements_can_be_awarded_together() {
        let mut f = fixture(Sheena);
        f.ledger.damage_outside_unison = true;
        f.ledger.escape_cancellations = 3;
        f.party.battles.sheena_escapes = 50;
        assert_eq!(f.sorted(), [notice(Sheena, 14), notice(Sheena, 15)]);
    }

    #[test]
    fn equipment_checks_use_the_recipient_unless_the_rule_selects_the_leader() {
        let mut f = fixture(Zelos);
        let gear = equipment([238, 288, 330, 444, 0, 366]);
        f.party.members[0].equipment = gear.clone();
        assert!(f.award().is_empty());
        f.actors[0].control = Control::Auto;
        f.check_leader(true);
        f.add_actors(&[Lloyd]);
        f.actors[1].control = Control::Manual;
        assert_eq!(f.clone().award().len(), 1);
        f.party.members[0].equipment = Default::default();
        f.party.members[Zelos as usize - 1].equipment = gear;
        assert!(f.award().is_empty());
        f.actors[1].control = Control::Auto;
        assert_eq!(f.clone().award().len(), 1);
        f.check_leader(false);
        f.roster.truncate(1);
        f.actors.truncate(1);
        assert_eq!(f.award(), [notice(Zelos, 14)]);
    }

    #[test]
    fn equipment_rules_follow_declared_recipient_and_keep_shipped_notice_order() {
        let mut f = fixture(Zelos);
        f.party.members[5].equipment = equipment([238, 288, 330, 0, 444, 375]);
        let facts = &mut f.ledger.achievements[0];
        facts.title_milestones = vec![(TitleMilestone::NormalChain(3), 0, true)];
        facts.orders_as_leader = 4;
        facts.voices = 50;
        f.add_actors(&[Colette, Raine, Sheena]);
        // A second equipment rule follows Gilgamesh despite its earlier menu position.
        let mut extra = f.equipment().clone();
        extra.title = title(Zelos, 11);
        f.rules.push(extra);
        f.rules.sort_by_key(TitleAward::notice_order);
        assert_eq!(
            f.award(),
            [12, 13, 14, 11, 15, 16].map(|id| notice(Zelos, id))
        );

        let mut f = fixture(Sheena);
        let rule = f.equipment();
        rule.character = character(Sheena);
        rule.title = title(Sheena, 11);
        let Condition::Equipment { requirements, .. } = &mut rule.award.condition else {
            unreachable!()
        };
        requirements[0].items = vec![item(239)];
        f.ledger.damage_outside_unison = true;
        f.party.members[4].equipment = equipment([238, 288, 330, 444, 0, 366]);
        assert!(f.award().is_empty());
        f.party.members[4].equipment[0] = Some(item(239));
        f.reserve = true;
        assert!(f.award().is_empty());
        f.reserve = false;
        f.actors[0].availability = ActorAvailability::Dead;
        assert!(f.award().is_empty());
        f.actors[0].availability = ActorAvailability::Active;
        resonance_content::observe!(f.award() => [notice(Sheena, 11)], f.award().is_empty());
    }

    #[test]
    fn battle_title_thresholds_require_the_full_count_and_award_once() {
        // A threshold row names the recipient, selector, required count and
        // whether the player must control that recipient. A setter only edits
        // the fact under test. Every row exercises below, at and after award.
        type Counter = fn(&mut Fixture, u16);
        macro_rules! counter {
            ($field:ident) => {
                |f, n| f.ledger.achievements[0].$field = n as u8
            };
        }
        use TitleMilestone::{NormalChain, RepeatedTechnique, SoleCommand, Theft};
        fn record(f: &mut Fixture, event: TitleMilestone, manual: bool) {
            f.ledger.achievements[0].title_milestones = vec![(event, 0, manual)];
        }
        let chain: Counter = |f, n| record(f, NormalChain(n as u8), true);
        let cases: &[(Character, u8, u16, bool, Counter)] = &[
            (Lloyd, 24, 1, false, |f, n| {
                f.ledger.achievements[0].title_milestones.clear();
                if n != 0 {
                    record(f, SoleCommand, true)
                }
            }),
            (Lloyd, 28, 255, false, |f, n| {
                f.party.battles.hard_victories = n
            }),
            (Colette, 16, 400, false, |f, n| record(f, Theft(n), false)),
            (Colette, 17, 1, false, |f, n| {
                f.ledger.achievements[0].poisoned_at_entry = n != 0
            }),
            (Colette, 18, 11, false, |f, n| {
                record(f, RepeatedTechnique(n), true)
            }),
            (Genis, 16, 5, false, counter!(weapon_changes)),
            (Genis, 17, 15, false, counter!(nullified_contacts)),
            (Genis, 19, 6, false, |f, n| {
                f.ledger.achievements[0].released_elements = (1 << n) - 1
            }),
            (Raine, 16, 5, false, counter!(deaths)),
            (Sheena, 16, 2, true, counter!(unison_starts)),
            (Zelos, 12, 3, false, chain),
            (Zelos, 15, 4, true, counter!(orders_as_leader)),
            (Zelos, 16, 50, false, counter!(voices)),
            (Presea, 12, 10, false, counter!(guard_breaks)),
            (Presea, 15, 5, true, |f, n| {
                f.party.battles.hunting_streak = n as u8
            }),
            (Regal, 13, 5, false, counter!(potions)),
            (Regal, 15, 3, false, counter!(knockdowns)),
            (Kratos, 10, 3, false, chain),
        ];
        for &(role, title, threshold, needs_control, set) in cases {
            let mut f = fixture(role);
            if role == Colette && title == 17 {
                f.actors[0].conditions = resonance_battle::conditions::Conditions::new(
                    resonance_battle::conditions::Layers {
                        base: resonance_battle::conditions::POISON,
                        ..Default::default()
                    },
                );
            }
            set(&mut f, threshold - 1);
            assert!(
                !f.award().contains(&notice(role, title)),
                "{role:?}: {title}"
            );
            set(&mut f, threshold);
            f.actors[0].control = Control::Auto;
            assert_eq!(
                f.award().contains(&notice(role, title)),
                !needs_control,
                "{role:?}: {title}"
            );
            if needs_control {
                f.actors[0].control = Control::Manual;
                assert!(
                    f.award().contains(&notice(role, title)),
                    "{role:?}: {title}"
                );
            }
            assert!(!f.award().contains(&notice(role, title)));
        }
    }

    #[test]
    fn command_titles_check_party_assists_leader_orders_and_control() {
        for (role, selector) in [(Lloyd, 25), (Zelos, 15)] {
            let mut f = fixture(role);
            let mut other = f.ledger.achievements[0].clone();
            other.assist_commands = 10;
            other.orders_as_leader = 4;
            f.ledger.achievements.push(other.clone());
            assert!(!f.award().contains(&notice(role, selector)));
            f.rank(role, selector, Some(30));
            f.add_actors(&[Raine]);
            assert_eq!(!f.clone().award().is_empty(), role == Lloyd);
            f.ledger.achievements[0] = other;
            assert!(!f.clone().award().is_empty());
            for actor in &mut f.actors {
                actor.control = Control::Auto;
            }
            assert!(f.clone().award().is_empty());
            f.rank(role, selector, None);
            f.roster.truncate(1);
            f.actors.truncate(1);
            assert!(!f.award().contains(&notice(role, selector)));
        }
    }

    #[test]
    fn restraint_titles_reject_disqualifying_actions() {
        for (role, title) in [(Colette, 19), (Colette, 20), (Genis, 18), (Sheena, 17)] {
            let mut f = fixture(role);
            let facts = &mut f.ledger.achievements[0];
            facts.unison_starts = 1;
            match (role, title) {
                (Colette, 19) => facts.used_arte = true,
                (Colette, _) => facts.ran = true,
                (Genis, _) => facts.attacked_or_hit = true,
                _ => f.ledger.damage_outside_unison = true,
            }
            assert!(!f.award().contains(&notice(role, title)));
            f.ledger.achievements[0] = Default::default();
            f.ledger.achievements[0].unison_starts = 1;
            f.ledger.damage_outside_unison = false;
            f.actors[0].control = Control::Auto;
            assert!(!f.award().contains(&notice(role, title)));
            f.actors[0].control = Control::Manual;
            assert!(f.award().contains(&notice(role, title)));
        }
    }

    #[test]
    fn composition_titles_use_active_members_not_reserves() {
        for (role, id, companions) in [
            (Raine, 15, [Colette, Sheena, Presea]),
            (Zelos, 13, [Colette, Raine, Sheena]),
            (Presea, 13, [Lloyd, Genis, Regal]),
            (Presea, 14, [Sheena, Zelos, Regal]),
            (Regal, 12, [Lloyd, Genis, Kratos]),
        ] {
            let mut f = fixture(role);
            f.add_actors(&companions);
            f.party.formation = f.roster.iter().map(|(_, key)| key.clone()).collect();
            f.ledger.achievements.resize_with(4, Default::default);
            let expected = notice(role, id);
            let reserve = f.roster.pop().unwrap();
            assert!(!f.award().contains(&expected));
            f.roster.push(reserve);
            f.rank(role, id, Some(10));
            f.ledger.achievements[0].available_at_entry = false;
            assert!(!f.award().contains(&expected));
            f.ledger.achievements[0].available_at_entry = true;
            f.rank(role, id, None);
            assert!(f.award().contains(&expected));
        }
    }

    #[test]
    fn survivor_and_level_difference_use_the_active_encounter() {
        let mut f = fixture(Raine);
        f.add_actors(&[Lloyd]);
        f.ledger.achievements.resize_with(2, Default::default);
        let survivor = notice(Raine, 17);
        assert!(!f.award().contains(&survivor));
        f.actors[1].availability = ActorAvailability::Dead;
        assert!(f.award().contains(&survivor));

        let mut f = fixture(Regal);
        f.level_difference = 7;
        assert!(f.award().is_empty());
        f.level_difference = 8;
        assert_eq!(f.award(), [notice(Regal, 14)]);
    }

    #[test]
    fn story_challenges_include_deaths_in_the_winning_battle() {
        let mut f = fixture(Colette);
        f.encounter = 15;
        f.ledger.achievements[0].deaths = 1;
        assert!(!f.award().contains(&notice(Colette, 21)));
        f.ledger.achievements[0].deaths = 0;
        f.party
            .battles
            .record_actor_result(&character(Sheena), 0, 1, 0);
        assert!(!f.award().contains(&notice(Colette, 21)));
        // A new run can retain lifetime deaths without losing title eligibility.
        f.party.battles.death_this_run = false;
        assert!(f.award().contains(&notice(Colette, 21)));
    }
}
