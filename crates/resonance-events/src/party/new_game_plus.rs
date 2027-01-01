use super::{Member, Party, PartyData, SessionData, Training};
use crate::prelude::*;
use resonance_content::grade::{Benefit, MAX_GRADE, Shop};

#[derive(Debug, Clone, Default, serde::Serialize, serde::Deserialize)]
pub struct State {
    pub benefits: BTreeSet<Benefit>,
    pub purchases: Option<BTreeSet<Benefit>>,
    pub cleared: bool,
}

// Grade Shop purchases copy only the listed fields into fresh starting state.
// Keep conditional choices and quantities with limits outside this list.
macro_rules! carry_fields {
    ($selected:ident, $from:ident => $to:ident, $( $benefit:ident($($($field:ident).+),+) ),+ $(,)?) => {
        $( if $selected.contains(&Benefit::$benefit) {
            $( $to.$($field).+.clone_from(&$from.$($field).+); )+
        } )+
    };
}
pub(super) use carry_fields;

impl Training {
    fn inherit(&mut self, previous: &Self, selected: &BTreeSet<Benefit>) {
        carry_fields!(selected, previous => self,
            ExSkills(ex_gems, ex_skills, compound_ex_skills),
            Tech(techniques),
            TechUsage(technique_uses),
        );
    }
}

impl Member {
    pub(super) fn inherit(
        &mut self,
        previous: &Member,
        selected: &BTreeSet<Benefit>,
        data: &SessionData,
    ) {
        self.name.clone_from(&previous.name);
        self.training.inherit(&previous.training, selected);
        carry_fields!(selected, previous => self,
            Affection(affinity),
            CookingAbility(cooking),
            Titles(title, titles),
        );
        // A carried title must unlock the outfit. Story variants restart with the run.
        if selected.contains(&Benefit::Titles)
            && previous.costume_title(&data.rules.titles).is_some()
        {
            self.costume.clone_from(&previous.costume);
        }
        if selected.contains(&Benefit::Tech) {
            let training = &mut self.training;
            training
                .arte_bindings
                .retain(|b| training.techniques.contains(&b.technique));
            training
                .unison_arte
                .take_if(|key| !training.techniques.contains(key));
        }
    }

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

impl PartyData {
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
        (self.new_game_plus.cleared && self.new_game_plus.purchases.is_none())
            .require("Grade Shop requires a completed game")?;
        let cost = shop.cost(&purchases)?;
        (cost <= self.grade_hundredths).require("not enough Grade")?;
        self.grade_hundredths -= cost;
        self.new_game_plus.purchases = Some(purchases);
        Ok(())
    }
}

impl Party {
    /// Build from starting definitions, then transfer only purchased categories.
    pub fn start_new_game_plus(&mut self, data: &SessionData) -> Result<()> {
        let selected = self
            .new_game_plus
            .purchases
            .as_ref()
            .context("New Game Plus purchases are missing")?;
        let has = |benefit| selected.contains(&benefit);
        let mut next = Self::new(data, self.settings.clone())?;
        *next.inactive = self.inactive.carry_over(selected);
        next.game_clears = self.game_clears;
        next.grade_hundredths = self.grade_hundredths;
        next.new_game_plus.benefits = selected.clone();
        carry_fields!(selected, self => next,
            Gald(gald),
            Recipes(cooking.known),
            Figurines(figurines, figurine_book_complete),
            MonsterList(monsters, monster_book_complete),
            CollectorsBook(collectors_book_complete),
            WorldMap(travel.visited_locations, travel.visited_shops),
        );
        // Recruits outside the starting formation retain their purchased progress.
        // acquire_member applies starting HP once when creating a later recruit.
        for member in &mut next.members {
            member.apply_starting_hp(selected);
        }
        for previous in &self.members {
            let index = next.acquire_member(data, &previous.character).runtime()?;
            let member = &mut next.members[index];
            member.inherit(previous, selected, data);
            [member.hp, member.tp] = member.maximum_vitals();
        }
        if has(Benefit::ExGems) {
            for id in &data.rules.ex_skills.gem_items {
                if let Some(&count) = self.items.get(id) {
                    next.change_item(data, id, i32::from(count)).runtime()?;
                }
            }
        }
        if has(Benefit::Recipes) {
            let cooking = &mut next.cooking;
            cooking.recipe.take_if(|key| !cooking.known.contains(key));
        }
        if has(Benefit::CollectorsBook) {
            next.found_items.extend(self.found_items.iter().cloned());
        }
        if has(Benefit::BattleInfo) {
            *next.battles = self.battles.for_new_game_plus();
        }
        // Worn dolls return to inventory in a new run. Apply the same independent
        // Grade Shop purchases to their progress as to a permanent party member.
        if has(Benefit::Tech) || has(Benefit::TechUsage) || has(Benefit::ExSkills) {
            let stored = self.stored_dolls.iter();
            let worn = self.members.iter().filter_map(|member| {
                let doll = member.doll.as_ref()?;
                Some((&doll.item, &doll.training))
            });
            for (id, previous) in stored.chain(worn) {
                let Some(form) = super::dolls::form(&data.rules, id) else {
                    continue;
                };
                let mut progress = Training::for_doll(form);
                progress.inherit(previous, selected);
                next.stored_dolls.insert(id.clone(), progress);
            }
        }
        next.validate(data)?;
        *self = next;
        Ok(())
    }
}

impl PartyData {
    pub fn stack_limit(&self) -> u8 {
        self.new_game_plus
            .stack_limit(resonance_content::session::DEFAULT_ITEM_STACK_LIMIT)
    }

    pub fn item_limit(&self, item: &resonance_content::items::Entry) -> u8 {
        self.new_game_plus.item_limit(item)
    }
}

impl State {
    pub(super) fn item_limit(&self, item: &resonance_content::items::Entry) -> u8 {
        self.stack_limit(item.stack_limit())
    }
    fn stack_limit(&self, base: u8) -> u8 {
        if base > 1 && self.benefits.contains(&Benefit::ThirtyItems) {
            base.max(30)
        } else {
            base
        }
    }
}

impl crate::GameWorld {
    pub(crate) fn start_new_game_plus(
        &mut self,
        memory: &mut symphonia_script::vm::Memory,
        data: &SessionData,
    ) -> Result<()> {
        let party = self.story.party.as_mut().context("party is missing")?;
        const START: u16 = crate::persistent::STORY_GLOBALS_START;
        const END: u16 = crate::persistent::GLOBAL_BYTES;
        const MINIGAME_GLOBALS: std::ops::Range<u16> = 0x188..0x1b8;
        let keep_games = party
            .new_game_plus
            .purchases
            .as_ref()
            .is_some_and(|selected| selected.contains(&Benefit::MiniGames));
        let cleared: &[_] = if keep_games {
            &[START..MINIGAME_GLOBALS.start, MINIGAME_GLOBALS.end..END]
        } else {
            std::slice::from_ref(&(START..END))
        };
        for range in cleared {
            // Check both boundaries before changing the party or its memory.
            let _ = memory.asset_cells(range.clone())?;
        }
        party.start_new_game_plus(data)?;
        let has = |benefit| party.new_game_plus.benefits.contains(&benefit);
        // These ranges are part of the shipped scripts' persistent-state schema.
        const MEMORY_CIRCLE_FLAGS: std::ops::RangeInclusive<u16> = 850..=898;
        const WORLD_MAP_FLAGS: std::ops::RangeInclusive<u16> = 900..=999;
        self.story.event_flags.retain(|flag| {
            has(Benefit::MemoryCircles) && MEMORY_CIRCLE_FLAGS.contains(flag)
                || has(Benefit::WorldMap) && WORLD_MAP_FLAGS.contains(flag)
        });
        let zero = symphonia_script::vm::Memory::default();
        for range in cleared {
            memory.copy_from(&zero, range.clone())?;
        }
        if !has(Benefit::PlayTime) {
            self.played_ticks = 0;
            self.reset_play_time = true;
        }
        self.story.script_state.clear();
        self.story.event_records.clear();
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::party::tests::{data, key, roster, round_trip, sample};
    use resonance_content::grade::Purchase;
    use symphonia_script::{Width::S32, vm::Memory};

    #[test]
    fn battle_info_preserves_records_without_disqualifying_new_run_titles() {
        let (data, mut party) = sample();
        party.battles.total = 500;
        party.battles.maximum_combo = 99;
        party.battles.record_actor_result(&key(0), 0, 250, 0);
        party.battles.battle_gel_used = true;
        party.battles.lloyd_non_wooden_blade_used = true;
        party.battles.ordinary_escape_used = true;
        party.battles.hunting_symbol = Some(crate::battle::HuntingSymbol::Model(key(42)));
        party.battles.hunting_streak = 4;
        assert!(party.battles.death_this_run);
        party.new_game_plus.purchases = Some([Benefit::BattleInfo].into());
        party.start_new_game_plus(&data).unwrap();
        let mut party = round_trip(&party);
        party.validate(&data).unwrap();
        assert_eq!(party.battles.total, 500);
        assert_eq!(party.battles.maximum_combo, 99);
        assert_eq!(party.battles.deaths[&key(0)], 250);
        assert!(!party.battles.battle_gel_used);
        assert!(!party.battles.lloyd_non_wooden_blade_used);
        assert!(!party.battles.ordinary_escape_used);
        assert!(!party.battles.death_this_run);
        assert_eq!(party.battles.hunting_symbol, None);
        party.battles.record_actor_result(&key(0), 0, 0, 0);
        assert!(!party.battles.death_this_run);
        party.battles.record_actor_result(&key(0), 0, 1, 0);
        assert!(party.battles.death_this_run);
        assert_eq!(party.battles.deaths[&key(0)], 250);
    }

    #[test]
    fn carried_titles_keep_independent_outfits_without_carrying_story_costumes() {
        use crate::party::native_test_source as source;
        use resonance_content::{costumes, titles};
        let owner = source::character(1);
        let costume = |id: &str| costumes::Key::new(format!("costumes/{id}")).unwrap();
        let default = costume("test-1");
        let alternate = costume("title-carry");
        let unowned = costume("title-unowned");
        let second_story = costume("story-second");
        let presea_story = costume("presea-new-run");
        let default_title = titles::Key::new("titles/test-1").unwrap();
        let unlock = titles::Key::new("titles/carry-unlock").unwrap();
        let (_root,library)=source::library_with(|root| {
            use serde_json::json;
            for (key,id) in [(&alternate,1),(&unowned,1),(&second_story,2),(&presea_story,7)]{
                source::write(root,&key.entry_path(),&json!({"character":source::character(id)}))?;
            }
            let title=json!({"character":owner,"costume":alternate,"text":{"name":"Outfit","description":""}});
            source::write(root,&unlock.entry_path(),&title)?;
            let path=source::character(7).entry_path();
            let bytes=std::fs::read(root.join(&path))?;
            let mut character:serde_json::Value=serde_json::from_slice(&bytes)?;
            character["title_carry_reset_costume"]=json!(presea_story);
            source::write(root,&path,&character)
        }).unwrap();
        let data = SessionData::prepare(&library, &Default::default()).unwrap();
        for (carry, equipped, outfit, owns, expected) in [
            (false, &default_title, &alternate, true, &default),
            (true, &default_title, &alternate, true, &alternate),
            (true, &unlock, &default, true, &default),
            (true, &default_title, &alternate, false, &default),
            (true, &unlock, &unowned, true, &default),
        ] {
            let mut party = roster(&data);
            assert_eq!(party.members[6].costume, presea_story);
            let wearer = &mut party.members[0];
            wearer.title = equipped.clone();
            if owns {
                wearer.titles.insert(unlock.clone());
            }
            wearer.costume = outfit.clone();
            party.members[1].costume = second_story.clone();
            party.members[6].costume = costume("test-7");
            party.new_game_plus.purchases =
                Some(carry.then_some(Benefit::Titles).into_iter().collect());
            party.start_new_game_plus(&data).unwrap();
            let wearer = &party.members[0];
            assert_eq!(&wearer.title, if carry { equipped } else { &default_title });
            assert_eq!(
                &wearer.costume, expected,
                "carry={carry} equipped={equipped} outfit={outfit} owns={owns}"
            );
            assert_eq!(party.members[1].costume, costume("test-2"));
            assert_eq!(party.members[6].costume, presea_story);
            assert_eq!(round_trip(&party).members[0].costume, wearer.costume);
        }
    }

    #[test]
    fn a_new_run_keeps_only_purchased_progress_and_resets_story_and_vitals() {
        for carry in [false, true] {
            let (mut data, mut party) = sample();
            party.game_clears = 2;
            party.grade_hundredths = 12345;
            party.gald = 789;
            let member = &mut party.members[0];
            member.name = Some("Player".into());
            member.hp = 1;
            member.ailments.paralysis = true;
            member.affinity = 42;
            member.training.techniques.insert(key(10));
            member.training.technique_uses.insert(key(10), 123);
            party.change_item(&data, &key(1), 10).unwrap();
            use Benefit::*;
            let benefits = [
                Gald,
                Affection,
                TechUsage,
                IncreasedHp,
                PlayTime,
                MemoryCircles,
                MiniGames,
                ThirtyItems,
                CollectorsBook,
            ];
            party.new_game_plus.purchases = Some(benefits.into_iter().filter(|_| carry).collect());
            let mut world = crate::GameWorld {
                story: crate::Story {
                    event_flags: [850, 900, 2000].into(),
                    ..crate::Story::new(party)
                },
                played_ticks: 900,
                ..Default::default()
            };
            let mut memory = Memory::default();
            memory.write(0x40, S32, 99_999_999).unwrap();
            memory.write(0x188, S32, 200).unwrap();
            data.initial.items.insert(key(3), 1);
            world.start_new_game_plus(&mut memory, &data).unwrap();
            resonance_content::observe!(
                memory.read(0x40, S32).unwrap() => 0,
                memory.read(0x188, S32).unwrap() => if carry { 200 } else { 0 },
                world.played_ticks => if carry { 900 } else { 0 },
                world.reset_play_time => !carry,
                world.story.event_flags => carry.then_some(850).into_iter().collect(),
            );
            let party = world.story.party.as_mut().unwrap();
            assert_eq!((party.game_clears, party.grade_hundredths), (2, 12345));
            assert!(!party.new_game_plus.cleared);
            assert!(party.new_game_plus.purchases.is_none());
            assert_eq!(party.gald, if carry { 789 } else { 0 });
            assert_eq!(*party.items, data.initial.items);
            assert!(party.found_items.contains(&key(3)));
            assert_eq!(party.found_items.contains(&key(1)), carry);
            let member = &party.members[0];
            resonance_content::observe!(
                member.name.as_deref() => Some("Player"),
                member.ailments => Default::default(),
                member.hp => if carry { 600 } else { 100 },
                member.affinity => if carry { 42 } else { 0 },
                member.training.techniques.is_empty(),
                member.training.technique_uses.get(&key(10)).copied() => carry.then_some(123),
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
        let mut data = data();
        data.initial.members.truncate(7);
        data.initial.recipes.insert(key(0));
        let recruit = &mut data.characters.get_mut(&key(7)).unwrap().initial;
        recruit.techniques.push(key(10));
        recruit
            .shortcuts
            .insert(resonance_content::characters::Direction::Neutral, key(10));
        for (benefit, starting_hp) in [(Benefit::IncreasedHp, 600), (Benefit::MinimumHp, 160)] {
            let mut party = roster(&data);
            assert!(party.add_member(&data, &key(7)).unwrap());
            let index = party.member_index(&key(7)).unwrap();
            party.remove_technique(index, &key(10));
            party.members[index]
                .training
                .technique_uses
                .insert(key(10), 37);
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
            assert_eq!(returning.training.technique_uses[&key(10)], 37);
            assert!(returning.active_shortcuts()[0].is_none());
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
        let mut party = roster(&data());
        party.grade_hundredths = 250;
        party.new_game_plus.benefits.insert(Benefit::Gald);
        assert_eq!(party.record_clear(&shop).unwrap(), 0);
        party.record_clear(&shop).unwrap();
        assert_eq!((party.game_clears, party.grade_hundredths), (1, 1250));
        for (benefit, allowed, balance) in [
            (Benefit::Tech, false, 1250),
            (Benefit::Gald, true, 250),
            (Benefit::Gald, false, 250),
        ] {
            let result = party.buy_new_game_plus(&shop, [benefit].into());
            assert_eq!(result.is_ok(), allowed, "purchase {benefit:?}");
            assert_eq!(party.grade_hundredths, balance);
        }
    }
}
