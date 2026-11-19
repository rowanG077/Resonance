use super::{Member, Party, SessionData};
use anyhow::{Result, ensure};
use resonance_content::grade::{Benefit, MAX_GRADE, Shop};
use std::collections::BTreeSet;

#[derive(Debug, Clone, Default, serde::Serialize, serde::Deserialize)]
pub struct State {
    pub benefits: BTreeSet<Benefit>,
    pub purchases: Option<BTreeSet<Benefit>>,
    pub cleared: bool,
}

impl Member {
    pub(super) fn apply_starting_hp(&mut self, benefits: &BTreeSet<Benefit>) {
        if benefits.contains(&Benefit::MinimumHp) {
            self.base_stats[0] = 160;
        } else if benefits.contains(&Benefit::IncreasedHp) {
            self.base_stats[0] = self.base_stats[0].saturating_add(500).min(9999);
        } else {
            return;
        }
        self.hp = self.maximum_vitals()[0];
    }
}

impl Party {
    pub fn record_clear(&mut self, shop: &Shop) -> Result<u8> {
        let previous = self.game_clears;
        if !self.new_game_plus.cleared {
            let refund = shop.cost(&self.new_game_plus.benefits)?;
            self.grade_hundredths = self.grade_hundredths.saturating_add(refund).min(MAX_GRADE);
            self.game_clears = self.game_clears.saturating_add(1).min(100);
            self.new_game_plus.cleared = true;
        }
        Ok(previous)
    }

    pub fn buy_new_game_plus(&mut self, shop: &Shop, purchases: BTreeSet<Benefit>) -> Result<()> {
        ensure!(
            self.new_game_plus.cleared && self.new_game_plus.purchases.is_none(),
            "Grade Shop requires a completed game"
        );
        let cost = shop.cost(&purchases)?;
        ensure!(cost <= self.grade_hundredths, "not enough Grade");
        self.grade_hundredths -= cost;
        self.new_game_plus.purchases = Some(purchases);
        Ok(())
    }

    /// Build from starting definitions, then transfer only purchased categories.
    pub fn start_new_game_plus(&mut self, data: &SessionData) -> Result<()> {
        let selected = self
            .new_game_plus
            .purchases
            .as_ref()
            .ok_or_else(|| anyhow::anyhow!("New Game Plus purchases are missing"))?;
        let has = |benefit| selected.contains(&benefit);
        let mut next = Self::new(data, self.settings.clone())?;
        // Keep a progress record for returning recruits. Only the new game's
        // starting formation is available until a script adds them again.
        for previous in &self.members {
            next.acquire_member(data, &previous.character)
                .map_err(anyhow::Error::msg)?;
        }
        next.game_clears = self.game_clears;
        next.grade_hundredths = self.grade_hundredths;
        next.new_game_plus.benefits = selected.clone();
        if has(Benefit::Gald) {
            next.gald = self.gald;
        }
        if has(Benefit::ExGems) {
            let rules = data
                .rules
                .as_ref()
                .ok_or_else(|| anyhow::anyhow!("EX gem definitions are missing"))?;
            for id in &rules.ex_skills.gem_items {
                if let Some(&count) = self.items.get(id) {
                    next.change_item(data, id, count as i8)
                        .map_err(anyhow::Error::msg)?;
                }
            }
        }
        if has(Benefit::Recipes) {
            next.cooking.known = self.cooking.known.clone();
            next.cooking.recipe = next
                .cooking
                .recipe
                .filter(|key| next.cooking.known.contains(key));
        }
        if has(Benefit::Figurines) {
            next.figurines = self.figurines.clone();
            next.figurine_book_complete = self.figurine_book_complete;
        }
        if has(Benefit::MonsterList) {
            next.monsters = self.monsters.clone();
            next.monster_book_complete = self.monster_book_complete;
        }
        if has(Benefit::CollectorsBook) {
            next.found_items = self.found_items.clone();
            next.collectors_book_complete = self.collectors_book_complete;
        }
        if has(Benefit::WorldMap) {
            next.travel.visited_locations = self.travel.visited_locations.clone();
            next.travel.visited_shops = self.travel.visited_shops.clone();
        }
        if has(Benefit::BattleInfo) {
            next.battles = self.battles.for_new_game_plus();
        }
        for member in &mut next.members {
            member.apply_starting_hp(selected);
            let Some(previous) = self.member(&member.character) else {
                continue;
            };
            member.name = previous.name.clone();
            if has(Benefit::ExSkills) {
                member.ex_skills = previous.ex_skills.clone();
                member.ex_gems = previous.ex_gems;
                member.compound_ex_skills = previous.compound_ex_skills.clone();
            }
            if has(Benefit::Affection) {
                member.affinity = previous.affinity;
            }
            if has(Benefit::CookingAbility) {
                member.cooking = previous.cooking.clone();
            }
            if has(Benefit::Titles) {
                member.title = previous.title.clone();
                member.titles = previous.titles.clone();
                // Carry the independently selected outfit only when a carried
                // title unlocks it. Story variants restart with the new run.
                if data
                    .rules
                    .as_ref()
                    .is_some_and(|rules| previous.costume_title(&rules.titles).is_some())
                {
                    member.costume = previous.costume.clone();
                } else if let Some(namespace) = &data.namespace
                    && let Some(costume) = &namespace
                        .catalogue::<resonance_content::characters::Entry>()?
                        .get(&member.character)?
                        .title_carry_reset_costume
                {
                    member.costume = costume.clone();
                }
            }
            if has(Benefit::Tech) {
                member.techniques = previous.techniques.clone();
                for shortcut in &mut member.shortcuts {
                    if shortcut
                        .as_ref()
                        .is_some_and(|key| !member.techniques.contains(key))
                    {
                        *shortcut = None;
                    }
                }
                member.unison_arte = member
                    .unison_arte
                    .take()
                    .filter(|key| member.techniques.contains(key));
            }
            if has(Benefit::TechUsage) {
                member.technique_uses = previous.technique_uses.clone();
            }
            [member.hp, member.tp] = member.maximum_vitals();
        }
        next.validate(data)?;
        *self = next;
        Ok(())
    }

    pub fn stack_limit(&self) -> u8 {
        if self.new_game_plus.benefits.contains(&Benefit::ThirtyItems) {
            30
        } else {
            resonance_content::session::DEFAULT_ITEM_STACK_LIMIT
        }
    }

    pub fn item_limit(&self, item: &resonance_content::session::ItemDefinition) -> u8 {
        if item.stack_limit > 1 && self.new_game_plus.benefits.contains(&Benefit::ThirtyItems) {
            item.stack_limit.max(self.stack_limit())
        } else {
            item.stack_limit
        }
    }
}

impl crate::GameWorld {
    pub(crate) fn start_new_game_plus(
        &mut self,
        memory: &mut symphonia_script_vm::Memory,
        data: &SessionData,
    ) -> Result<()> {
        let party = self
            .party
            .as_mut()
            .ok_or_else(|| anyhow::anyhow!("party is missing"))?;
        const START: u16 = crate::persistent::STORY_GLOBALS_START;
        const END: u16 = crate::persistent::GLOBAL_BYTES;
        const MINIGAME_GLOBALS: std::ops::Range<u16> = 0x188..0x1b8;
        let keep_games = party
            .new_game_plus
            .purchases
            .as_ref()
            .is_some_and(|selected| selected.contains(&Benefit::MiniGames));
        let cleared = if keep_games {
            vec![START..MINIGAME_GLOBALS.start, MINIGAME_GLOBALS.end..END]
        } else {
            vec![START..END]
        };
        for range in &cleared {
            // Check both boundaries before changing the party or its memory.
            let _ = memory.asset_cells(range.clone())?;
        }
        party.start_new_game_plus(data)?;
        let has = |benefit| party.new_game_plus.benefits.contains(&benefit);
        // These ranges are part of the shipped scripts' persistent-state schema.
        const MEMORY_CIRCLE_FLAGS: std::ops::RangeInclusive<u16> = 850..=898;
        const WORLD_MAP_FLAGS: std::ops::RangeInclusive<u16> = 900..=999;
        self.event_flags.retain(|flag| {
            has(Benefit::MemoryCircles) && MEMORY_CIRCLE_FLAGS.contains(flag)
                || has(Benefit::WorldMap) && WORLD_MAP_FLAGS.contains(flag)
        });
        let zero = symphonia_script_vm::Memory::default();
        for range in cleared {
            memory.copy_from(&zero, range)?;
        }
        if !has(Benefit::PlayTime) {
            self.played_ticks = 0;
            self.reset_play_time = true;
        }
        self.script_state.clear();
        self.event_records.clear();
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::party::tests::key;
    use resonance_content::grade::Purchase;

    #[test]
    fn battle_info_preserves_records_without_disqualifying_new_run_titles() {
        let data = crate::party::tests::data();
        let mut party = Party::new(&data, Default::default()).unwrap();
        party.battles.total = 500;
        party.battles.maximum_combo = 99;
        party.battles.deaths.insert(key(0), 250);
        party.battles.battle_gel_used = true;
        party.battles.lloyd_non_wooden_blade_used = true;
        party.battles.ordinary_escape_used = true;
        party.battles.hunting_symbol = Some(key(42));
        party.battles.hunting_streak = 4;
        // Saves predating the separate eligibility flag retain their restrictions.
        let mut old_save = serde_json::to_value(&party).unwrap();
        old_save["battles"]
            .as_object_mut()
            .unwrap()
            .remove("death_this_run");
        let mut party: Party = serde_json::from_value(old_save).unwrap();
        assert!(party.battles.has_death_this_run());
        party.new_game_plus.purchases = Some([Benefit::BattleInfo].into());
        party.start_new_game_plus(&data).unwrap();
        let mut party: Party =
            serde_json::from_slice(&serde_json::to_vec(&party).unwrap()).unwrap();
        party.validate(&data).unwrap();
        assert_eq!(party.battles.total, 500);
        assert_eq!(party.battles.maximum_combo, 99);
        assert_eq!(party.battles.deaths[&key(0)], 250);
        assert!(!party.battles.battle_gel_used);
        assert!(!party.battles.lloyd_non_wooden_blade_used);
        assert!(!party.battles.ordinary_escape_used);
        assert!(!party.battles.has_death_this_run());
        assert_eq!(party.battles.hunting_symbol, None);
        party.battles.record_actor_result(&key(0), 0, 0, 0);
        assert!(!party.battles.has_death_this_run());
        party.battles.record_actor_result(&key(0), 0, 1, 0);
        assert!(party.battles.has_death_this_run());
        assert_eq!(party.battles.deaths[&key(0)], 250);
    }

    #[test]
    fn carried_titles_keep_independent_outfits_without_carrying_story_costumes() {
        use crate::party::native_test_source as source;
        use resonance_content::{costumes, titles};
        let owner = source::character(1);
        let default = costumes::Key::new("costumes/test-1").unwrap();
        let alternate = costumes::Key::new("costumes/title-carry").unwrap();
        let unowned = costumes::Key::new("costumes/title-unowned").unwrap();
        let second_story = costumes::Key::new("costumes/story-second").unwrap();
        let presea_story = costumes::Key::new("costumes/presea-new-run").unwrap();
        let default_title = titles::Key::new("titles/test-1").unwrap();
        let unlock = titles::Key::new("titles/carry-unlock").unwrap();
        let (_root,library)=source::library_with(|root| {
            for (key,character) in [(&alternate,owner.clone()),(&unowned,owner.clone()),(&second_story,source::character(2)),(&presea_story,source::character(7))] {
                source::write(root,&key.entry_path(),&serde_json::json!({"character":character}))?;
            }
            source::write(root,&unlock.entry_path(),&serde_json::json!({"character":owner,"costume":alternate,"text":{"name":"Outfit","description":""}}))?;
            let path=source::character(7).entry_path();
            let mut character:serde_json::Value=serde_json::from_slice(&std::fs::read(root.join(&path))?)?;
            character["title_carry_reset_costume"]=serde_json::to_value(&presea_story)?;
            source::write(root,&path,&character)
        }).unwrap();
        let data = SessionData::load(&source::files(&library).unwrap()).unwrap();
        for (carry, equipped, costume, owns_costume) in [
            (false, 1, 2, true),
            (true, 1, 2, true),
            (true, 2, 0, true),
            (true, 1, 2, false),
            (true, 2, 1, true),
        ] {
            let mut party = Party::new(&data, Default::default()).unwrap();
            let equipped = if equipped == 1 {
                default_title.clone()
            } else {
                unlock.clone()
            };
            party.members[0].title = equipped.clone();
            if owns_costume {
                party.members[0].titles.insert(unlock.clone());
            }
            party.members[0].costume = match costume {
                0 => default.clone(),
                1 => unowned.clone(),
                _ => alternate.clone(),
            };
            party.members[1].costume = second_story.clone();
            party.members[6].costume = costumes::Key::new("costumes/test-7").unwrap();
            party.new_game_plus.purchases = Some(if carry {
                [Benefit::Titles].into()
            } else {
                Default::default()
            });
            party.start_new_game_plus(&data).unwrap();
            assert_eq!(
                party.members[0].title,
                if carry {
                    equipped
                } else {
                    default_title.clone()
                }
            );
            assert_eq!(
                party.members[0].costume,
                if carry && owns_costume && costume == 2 {
                    alternate.clone()
                } else {
                    default.clone()
                }
            );
            assert_eq!(
                party.members[1].costume,
                costumes::Key::new("costumes/test-2").unwrap()
            );
            assert_eq!(
                party.members[6].costume,
                if carry {
                    presea_story.clone()
                } else {
                    costumes::Key::new("costumes/test-7").unwrap()
                }
            );
            let loaded: Party =
                serde_json::from_slice(&serde_json::to_vec(&party).unwrap()).unwrap();
            assert_eq!(loaded.members[0].costume, party.members[0].costume);
        }
    }

    #[test]
    fn a_new_run_keeps_only_purchased_progress_and_resets_story_and_vitals() {
        let data = crate::party::tests::data();
        for carry in [false, true] {
            let mut party = Party::new(&data, Default::default()).unwrap();
            party.game_clears = 2;
            party.grade_hundredths = 12345;
            party.gald = 789;
            party.members[0].name = Some("Player".into());
            party.members[0].hp = 1;
            party.members[0].ailments.paralysis = true;
            party.members[0].affinity = 42;
            party.members[0].techniques.insert(key(10));
            party.members[0].technique_uses.insert(key(10), 123);
            party.change_item(&data, &key(1), 10).unwrap();
            party.new_game_plus.purchases = Some(if carry {
                [
                    Benefit::Gald,
                    Benefit::Affection,
                    Benefit::TechUsage,
                    Benefit::IncreasedHp,
                    Benefit::PlayTime,
                    Benefit::MemoryCircles,
                    Benefit::MiniGames,
                    Benefit::ThirtyItems,
                ]
                .into()
            } else {
                Default::default()
            });
            let mut world = crate::GameWorld {
                party: Some(party),
                played_ticks: 900,
                event_flags: [850, 900, 2000].into(),
                ..Default::default()
            };
            let mut memory = symphonia_script_vm::Memory::default();
            memory
                .write(0x40, symphonia_script::Width::S32, 99_999_999)
                .unwrap();
            memory
                .write(0x188, symphonia_script::Width::S32, 200)
                .unwrap();
            world.start_new_game_plus(&mut memory, &data).unwrap();
            assert_eq!(memory.read(0x40, symphonia_script::Width::S32).unwrap(), 0);
            assert_eq!(
                memory.read(0x188, symphonia_script::Width::S32).unwrap(),
                if carry { 200 } else { 0 }
            );
            assert_eq!(world.played_ticks, if carry { 900 } else { 0 });
            assert_eq!(world.reset_play_time, !carry);
            assert_eq!(
                world.event_flags,
                if carry {
                    [850].into()
                } else {
                    Default::default()
                }
            );
            let party = world.party.as_mut().unwrap();
            assert_eq!((party.game_clears, party.grade_hundredths), (2, 12345));
            assert!(!party.new_game_plus.cleared);
            assert!(party.new_game_plus.purchases.is_none());
            assert_eq!(party.gald, if carry { 789 } else { 0 });
            assert!(party.items.is_empty());
            let member = &party.members[0];
            assert_eq!(member.name.as_deref(), Some("Player"));
            assert_eq!(member.ailments, Default::default());
            assert_eq!(member.hp, if carry { 600 } else { 100 });
            assert_eq!(member.affinity, if carry { 42 } else { 0 });
            assert!(member.techniques.is_empty());
            assert_eq!(
                member.technique_uses.get(&key(10)).copied(),
                carry.then_some(123)
            );
            party.change_item(&data, &key(1), 50).unwrap();
            party.change_item(&data, &key(3), 50).unwrap();
            assert_eq!(party.items[&key(1)], if carry { 30 } else { 20 });
            assert_eq!(party.items[&key(3)], 1);
            party.validate(&data).unwrap();
        }
    }

    #[test]
    fn later_recruits_get_the_purchased_progress_and_starting_hp_once() {
        let mut data = crate::party::tests::data();
        data.initial.members.truncate(7);
        data.initial.recipes.insert(key(0));
        data.characters
            .get_mut(&key(7))
            .unwrap()
            .techniques
            .insert(key(10));
        data.characters.get_mut(&key(7)).unwrap().shortcuts[0] = Some(key(10));
        for (benefit, starting_hp) in [(Benefit::IncreasedHp, 600), (Benefit::MinimumHp, 160)] {
            let mut party = Party::new(&data, Default::default()).unwrap();
            assert!(party.add_member(&data, &key(7)).unwrap());
            let index = party.member_index(&key(7)).unwrap();
            party.remove_technique(index, &key(10));
            party.members[index].technique_uses.insert(key(10), 37);
            party.cooking.known.clear();
            party.cooking.recipe = None;
            party.new_game_plus.purchases =
                Some([Benefit::Tech, Benefit::TechUsage, Benefit::Recipes, benefit].into());
            party.start_new_game_plus(&data).unwrap();
            assert_eq!(party.formation, data.initial.formation);
            assert!(party.cooking.recipe.is_none());
            assert!(party.member(&key(8)).is_none());
            assert!(party.add_member(&data, &key(7)).unwrap());
            assert!(!party.add_member(&data, &key(7)).unwrap());
            let returning = party.member(&key(7)).unwrap();
            assert_eq!(returning.technique_uses[&key(10)], 37);
            assert!(returning.shortcuts[0].is_none());
            assert_eq!(returning.hp, starting_hp);
            assert!(party.add_member(&data, &key(8)).unwrap());
            assert_eq!(party.member(&key(8)).unwrap().hp, starting_hp);
            party.validate(&data).unwrap();
        }
    }

    #[test]
    fn purchases_are_atomic_and_previous_benefits_are_refunded_once() {
        let shop = Shop {
            options: vec![Purchase {
                benefit: Benefit::Gald,
                price: 10,
                name: "Gald".into(),
                description: "Keep Gald".into(),
                excludes: vec![],
            }],
            labels: Default::default(),
        };
        let mut party = Party::new(&crate::party::tests::data(), Default::default()).unwrap();
        party.grade_hundredths = 250;
        party.new_game_plus.benefits.insert(Benefit::Gald);
        assert_eq!(party.record_clear(&shop).unwrap(), 0);
        party.record_clear(&shop).unwrap();
        assert_eq!((party.game_clears, party.grade_hundredths), (1, 1250));
        assert!(
            party
                .buy_new_game_plus(&shop, [Benefit::Tech].into())
                .is_err()
        );
        assert_eq!(party.grade_hundredths, 1250);
        party
            .buy_new_game_plus(&shop, [Benefit::Gald].into())
            .unwrap();
        assert_eq!(party.grade_hundredths, 250);
        assert!(
            party
                .buy_new_game_plus(&shop, [Benefit::Gald].into())
                .is_err()
        );
        assert_eq!(party.grade_hundredths, 250);
    }
}
