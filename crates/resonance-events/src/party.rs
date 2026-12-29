//! Session-owned party state. Rendering and event bytecode do not own inventory.
pub use resonance_content::session::MAX_EXPERIENCE;
use resonance_content::{
    arte::document::Key as ArteKey, characters::Key as CharacterKey, cooking::Key as RecipeKey,
    costumes::Key as CostumeKey, ex_skills::Key as ExSkillKey, items::Key as ItemKey,
    titles::Key as TitleKey,
};
use resonance_content::{
    grade::MAX_GRADE,
    session::{
        BASE_STAT_LIMITS, MAX_COOKING_MASTERY, MAX_FORMATION_SIZE, MAX_GALD, MAX_OVERLIMIT,
        MAX_TECHNIQUE_BALANCE, SessionData,
    },
};
use std::collections::{BTreeMap, BTreeSet};
mod assignments;
#[cfg(test)]
mod battle_flags_tests;
mod battles;
mod bestiary;
pub use battles::{BattleStatistics, SpeciesHistory};
mod conditions;
mod cooking;
mod crafting;
pub use crafting::CraftError;
mod dolls;
pub use dolls::DollProgress;
mod ex_skills;
pub use bestiary::MonsterKnowledge;
mod items;
pub mod new_game_plus;
mod recovery;
mod stats;
mod strategy;
mod techniques;
mod travel;
pub use conditions::{Ailments, Poison, StatBuff};
pub use cooking::{Cooking, CookingError, Meal};
pub use items::{EncounterModifier, EquipmentInventoryFull};
pub use stats::{EquipmentTraits, Stats};
pub use strategy::SavedStrategyPreset;
pub use travel::Travel;

// Shared by save recovery and strict validation.
const MAX_UNISON_GAUGE: u8 = 200;
const MAX_GAME_CLEARS: u8 = 100;

#[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Member {
    pub character: CharacterKey,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub name: Option<String>,
    pub costume: CostumeKey,
    /// Rules and owner identity are rebound on load, not duplicated in saves.
    #[serde(skip)]
    rules: Option<std::sync::Arc<resonance_content::menu_data::MenuData>>,
    /// Events may temporarily equip a title that has not been learned.
    pub title: TitleKey,
    pub titles: BTreeSet<TitleKey>,
    /// Negative favors technical arts; positive favors strike arts.
    #[serde(deserialize_with = "recovery::number")]
    pub technique_balance: i8,
    pub affinity: i32,
    #[serde(deserialize_with = "recovery::number")]
    pub level: u8,
    #[serde(deserialize_with = "recovery::number")]
    pub experience: u32,
    #[serde(deserialize_with = "recovery::array")]
    pub base_stats: [u16; 7],
    #[serde(deserialize_with = "recovery::number")]
    pub hp: u16,
    #[serde(deserialize_with = "recovery::number")]
    pub tp: u16,
    pub ailments: Ailments,
    pub queued_buffs: BTreeSet<StatBuff>,
    #[serde(deserialize_with = "recovery::number")]
    pub luck: u8,
    #[serde(deserialize_with = "recovery::number")]
    pub overlimit: u8,
    pub equipment: [Option<ItemKey>; 6],
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub narikiri_doll: Option<ItemKey>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub doll_progress: Option<DollProgress>,
    pub techniques: BTreeSet<ArteKey>,
    pub unison_arte: Option<ArteKey>,
    pub arte_bindings: Vec<resonance_content::input::ArteBinding>,
    #[serde(default, skip_serializing_if = "BTreeSet::is_empty")]
    pub disabled_techniques: BTreeSet<ArteKey>,
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    #[serde(deserialize_with = "recovery::counts")]
    pub technique_uses: BTreeMap<ArteKey, u16>,
    /// Action, skill/magic policy, and starting position.
    pub strategy: [u8; 3],
    #[serde(deserialize_with = "recovery::counts")]
    pub cooking: BTreeMap<RecipeKey, u8>,
    pub ex_skills: [Option<ExSkillKey>; 4],
    pub ex_gems: [u8; 4],
    #[serde(default, skip_serializing_if = "BTreeSet::is_empty")]
    pub compound_ex_skills: BTreeSet<ExSkillKey>,
    /// Highlights for recently learned compound skills.
    #[serde(default, skip_serializing_if = "BTreeSet::is_empty")]
    pub recent_compound_ex_skills: BTreeSet<ExSkillKey>,
}

impl Member {
    pub fn saved_name<'a, 'f>(
        &'a self,
        font: impl Into<Option<&'f resonance_content::font::BitmapFont>>,
    ) -> Option<std::borrow::Cow<'a, str>> {
        let name = self.name.as_deref()?;
        Some(match font.into() {
            Some(font) => font.player_text(name),
            None => name.into(),
        })
    }

    /// Only the saved override may come from a different language's keyboard.
    /// Keep authored defaults subject to the normal glyph checks.
    pub fn rendered_name<'a, 'f>(
        &'a self,
        data: &'a resonance_content::menu_data::MenuData,
        font: impl Into<Option<&'f resonance_content::font::BitmapFont>>,
    ) -> anyhow::Result<std::borrow::Cow<'a, str>> {
        self.saved_name(font)
            .or_else(|| self.display_name(data).map(Into::into))
            .ok_or_else(|| anyhow::anyhow!("missing character name for {}", self.character))
    }

    pub fn display_name<'a>(
        &'a self,
        data: &'a resonance_content::menu_data::MenuData,
    ) -> Option<&'a str> {
        self.name
            .as_deref()
            .or_else(|| data.initial_names.get(&self.character).map(String::as_str))
    }

    fn new(data: &SessionData, key: &CharacterKey) -> anyhow::Result<Self> {
        let character = data
            .characters
            .get(key)
            .ok_or_else(|| anyhow::anyhow!("character {key} is not playable"))?;
        // The session keeps the preloaded base costume even when the story
        // starts this member in another outfit.
        let starting_outfit = if let Some(namespace) = &data.namespace {
            namespace
                .catalogue()?
                .get(key)?
                .title_carry_reset_costume
                .as_ref()
        } else {
            None
        };
        let member = Self {
            character: key.clone(),
            name: None,
            costume: starting_outfit.unwrap_or(&character.costume).clone(),
            rules: data.rules.clone(),
            title: character.title.clone(),
            titles: character.titles.clone(),
            technique_balance: character.technique_balance,
            affinity: character.affinity,
            level: character.level,
            experience: character.experience,
            base_stats: character.base_stats,
            hp: character.base_stats[0],
            tp: character.base_stats[1],
            ailments: Ailments::default(),
            queued_buffs: BTreeSet::new(),
            luck: character.luck,
            overlimit: character.overlimit,
            equipment: character.equipment.clone(),
            narikiri_doll: None,
            doll_progress: None,
            techniques: character.techniques.clone(),
            unison_arte: data
                .rules
                .as_ref()
                .and_then(|rules| {
                    character.allowed_techniques.iter().find(|id| {
                        character.techniques.contains(id) && rules.can_assign_unison(key, id)
                    })
                })
                .cloned(),
            arte_bindings: assignments::initial_bindings(&character.shortcuts),
            disabled_techniques: BTreeSet::new(),
            technique_uses: BTreeMap::new(),
            strategy: [0; 3],
            cooking: character.cooking.clone(),
            ex_skills: character.ex_skills.clone(),
            ex_gems: character.ex_gems,
            compound_ex_skills: character.compound_ex_skills.clone(),
            recent_compound_ex_skills: character.recent_compound_ex_skills.clone(),
        };
        member.validate_loadout(data)?;
        Ok(member)
    }

    /// Validate every active reference before any stat table is indexed.
    fn validate_loadout(&self, data: &SessionData) -> anyhow::Result<()> {
        let initial = data
            .characters
            .get(&self.character)
            .ok_or_else(|| anyhow::anyhow!("unknown saved character {}", self.character))?;
        self.validate_ex(data.rules.as_ref().map(|rules| &rules.ex_skills))?;
        for (slot, key) in self.equipment.iter().enumerate() {
            if let Some(key) = key {
                anyhow::ensure!(
                    data.items
                        .get(key)
                        .is_some_and(|item| item.fits_slot(&self.character, slot))
                        && data
                            .rules
                            .as_ref()
                            .is_none_or(|rules| rules.items.contains_key(key)),
                    "invalid saved equipment {key} in slot {slot} for {}",
                    self.character
                );
            }
        }
        if let Some(rules) = &data.rules {
            for key in self.titles.iter().chain([&self.title]) {
                anyhow::ensure!(
                    rules
                        .titles
                        .get(key)
                        .is_some_and(|title| title.character == self.character),
                    "invalid saved title {key} for {}",
                    self.character
                );
            }
        } else {
            anyhow::ensure!(
                self.title == initial.title && self.titles.is_subset(&initial.titles),
                "saved titles require prepared rules"
            );
        }
        if let Some(namespace) = &data.namespace {
            let costume = namespace
                .catalogue::<resonance_content::costumes::Entry>()?
                .get(&self.costume)?;
            anyhow::ensure!(
                costume.character == self.character,
                "costume belongs to another character"
            );
        } else {
            anyhow::ensure!(
                self.costume == initial.costume,
                "saved costume requires captured metadata"
            );
        }
        Ok(())
    }

    pub fn ordered_titles(
        &self,
        titles: &BTreeMap<TitleKey, resonance_content::menu_data::Title>,
    ) -> Vec<&TitleKey> {
        let mut owned: Vec<_> = self.titles.iter().collect();
        owned.sort_by_key(|&key| (titles.get(key).map(|title| title.order), key));
        owned
    }

    pub fn costume_title(
        &self,
        titles: &BTreeMap<TitleKey, resonance_content::menu_data::Title>,
    ) -> Option<TitleKey> {
        self.ordered_titles(titles)
            .into_iter()
            .find(|key| {
                titles
                    .get(*key)
                    .is_some_and(|title| title.costume.as_ref() == Some(&self.costume))
            })
            .cloned()
    }
}

/// Preserve every learned arte, but display only the last one learned at each level.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ExperienceGain {
    pub techniques: Vec<ArteKey>,
    pub notices: Vec<ArteKey>,
}

#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize)]
pub struct TechniqueShortcut {
    pub character: CharacterKey,
    pub technique: ArteKey,
}

#[cfg(test)]
use crate::menu_fixture as native_test_source;

#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    use resonance_content::session::{CharacterDefinition, ItemDefinition, StatGrowth};

    use super::native_test_source as native_source;

    #[test]
    fn script_item_and_title_selectors_keep_their_width() {
        use crate::ResourceLibrary;
        use symphonia_script_vm::{NativeAssetResolver, NativeValue};

        let (_root, library) = native_source::library_with(|root| {
            native_source::write(
                root,
                "bindings/items.jsonc",
                &serde_json::json!({
                    "1": native_source::item(1), "32769": native_source::item(2)
                }),
            )
        })
        .unwrap();
        let resources = ResourceLibrary {
            library: Some(library),
            ..Default::default()
        };
        for (id, selectors) in [(1, vec![1]), (2, vec![32769, -32767])] {
            let expected = native_source::item(id);
            let asset = ResourceLibrary::asset(&expected);
            for number in selectors {
                assert_eq!(
                    resources.item(&NativeValue::Scalar(number)).unwrap(),
                    expected
                );
                assert!(
                    resources
                        .matches_native(asset.asset_ref().unwrap(), number)
                        .unwrap()
                );
            }
            for number in [65537, -65535] {
                assert!(resources.item(&NativeValue::Scalar(number)).is_err());
                assert!(
                    !resources
                        .matches_native(asset.asset_ref().unwrap(), number)
                        .unwrap()
                );
            }
        }
        let title = resources
            .key::<resonance_content::titles::Entry>(&NativeValue::Scalar(0))
            .unwrap();
        let asset = ResourceLibrary::asset(&title);
        for number in [65536, -65536] {
            assert!(
                resources
                    .key::<resonance_content::titles::Entry>(&NativeValue::Scalar(number))
                    .is_err()
            );
            assert!(
                !resources
                    .matches_native(asset.asset_ref().unwrap(), number)
                    .unwrap()
            );
        }
    }

    pub(crate) fn native_data() -> SessionData {
        static SOURCE: std::sync::OnceLock<resonance_content::library::Library> =
            std::sync::OnceLock::new();
        let library = SOURCE.get_or_init(|| {
            native_source::library_with(|root| {
                let path = resonance_content::session::PARTY_RULES;
                let mut rules: serde_json::Value =
                    serde_json::from_slice(&std::fs::read(root.join(path))?)?;
                rules["experience"] = serde_json::json!([0, 0, 10, 30, 60]);
                native_source::write(root, path, &rules)?;
                for id in 1..=9 {
                    let path = native_source::character(id).entry_path();
                    let mut row: serde_json::Value =
                        serde_json::from_slice(&std::fs::read(root.join(&path))?)?;
                    row["initial"]["techniques"] = serde_json::json!([]);
                    native_source::write(root, &path, &row)?;
                }
                Ok(())
            })
            .unwrap()
            .1
        });
        SessionData::load(&native_source::files(library).unwrap()).unwrap()
    }

    pub(crate) fn key<T: resonance_content::resources::Resource>(
        id: u16,
    ) -> resonance_content::resources::Key<T> {
        resonance_content::resources::Key::new(format!("{}/test-{id}", T::ROOT)).unwrap()
    }

    pub(crate) fn data() -> SessionData {
        SessionData {
            rules: None,
            namespace: None,
            experience: vec![0, 0, 10, 30, 60],
            initial: resonance_content::session::NewGameDefaults {
                start_field: key(0),
                start_position: [0.; 3],
                start_heading: 0.,
                start_idle: None,
                new_game_plus_field: key(0),
                members: (0..9).map(key).collect(),
                formation: vec![key(0)],
                leader: key(0),
                chef: key(0),
                items: BTreeMap::new(),
                gald: 0,
                recipes: BTreeSet::new(),
            },
            items: (0..4)
                .map(|id| {
                    (
                        key(id),
                        ItemDefinition {
                            equipment_kind: (id != 0)
                                .then_some(symphonia_constants::EquipmentClass::Weapon),
                            allowed_characters: resonance_content::items::Characters::Group(
                                resonance_content::items::CharacterGroup::All,
                            ),
                            stack_limit: if id == 3 { 1 } else { 20 },
                        },
                    )
                })
                .collect(),
            characters: (0..9)
                .map(|id| {
                    (
                        key(id),
                        CharacterDefinition {
                            costume: key(id),
                            title: key(id),
                            titles: [key(id)].into(),
                            cooking: BTreeMap::new(),
                            ex_skills: [None, None, None, None],
                            ex_gems: [0; 4],
                            compound_ex_skills: BTreeSet::new(),
                            recent_compound_ex_skills: BTreeSet::new(),
                            technique_balance: 0,
                            affinity: 0,
                            level: 1,
                            experience: 0,
                            base_stats: [100, 20, 30, 40, 50, 60, 70],
                            luck: 10,
                            overlimit: 50,
                            equipment: [None, None, None, None, None, None],
                            techniques: BTreeSet::new(),
                            allowed_techniques: vec![key(10)],
                            shortcuts: [None, None, None, None],
                            growth: std::array::from_fn(|_| StatGrowth {
                                base: 1,
                                random: 1,
                                title_bonus: 0,
                            }),
                            level_techniques: [(2, vec![key(10)])].into(),
                        },
                    )
                })
                .collect(),
        }
    }

    #[test]
    fn crafting_checks_combined_materials_and_capacity_before_mutating_inventory() {
        use resonance_content::menu_data::crafting::Recipe;
        let data = data();
        let mut party = Party::new(&data, Default::default()).unwrap();
        let recipe = Recipe {
            result: key(3),
            ingredients: [(key(1), 3)].into(),
        };
        party.items = [(key(1), 2)].into();
        assert_eq!(
            party.craft(&data, &recipe),
            Err(CraftError::MissingMaterials)
        );
        assert_eq!(party.items, [(key(1), 2)].into());
        party.items = [(key(1), 3), (key(3), 1)].into();
        assert_eq!(party.craft(&data, &recipe), Err(CraftError::InventoryFull));
        assert_eq!(party.items, [(key(1), 3), (key(3), 1)].into());
        party.items.remove(&key(3));
        party.craft(&data, &recipe).unwrap();
        assert_eq!(party.items, [(key(3), 1)].into());
        // An ingredient can also be the result, including a currently full stack.
        party
            .craft(
                &data,
                &Recipe {
                    result: key(3),
                    ingredients: [(key(3), 1)].into(),
                },
            )
            .unwrap();
        assert_eq!(party.items, [(key(3), 1)].into());
    }

    #[test]
    fn percentage_recovery_and_damage_preserve_conditions_and_clamp_vitals() {
        let mut party = Party::new(&data(), Default::default()).unwrap();
        party.members[0].hp = 60;
        party.members[0].tp = 7;
        party.members[0].ailments.paralysis = true;
        party.adjust_vitals_percent([50, -50]);
        assert_eq!((party.members[0].hp, party.members[0].tp), (100, 0));
        party.adjust_vitals_percent([-100, 100]);
        assert_eq!((party.members[0].hp, party.members[0].tp), (1, 20));
        assert!(party.members[0].ailments.paralysis);
    }

    #[test]
    fn field_damage_leaves_one_hp_without_reviving_or_spending_tp() {
        let mut party = Party::new(&data(), Default::default()).unwrap();
        party.members[0].hp = 1;
        party.members[1].hp = 0;
        party.members[2].hp = 100;
        party.members[3].hp = 9;
        party.damage_hp_percent(10);
        assert_eq!(
            party.members[..4].iter().map(|m| m.hp).collect::<Vec<_>>(),
            [1, 0, 90, 1]
        );
        assert_eq!(party.members[2].tp, 20);
    }

    #[test]
    fn saved_overlimit_is_a_percentage() {
        let mut data = data();
        for percentage in [0, 100] {
            data.characters.get_mut(&key(0)).unwrap().overlimit = percentage;
            let mut party = Party::new(&data, Default::default()).unwrap();
            party.validate(&data).unwrap();
            for invalid in [101, 255] {
                party.members[0].overlimit = invalid;
                assert!(party.validate(&data).is_err());
            }
        }
    }

    #[test]
    fn new_game_starts_with_empty_battle_history() {
        let party = Party::new(&data(), Default::default()).unwrap();
        assert_eq!(party.battles, BattleStatistics::default());
        let mut saved = serde_json::to_value(party).unwrap();
        saved.as_object_mut().unwrap().remove("battles");
        assert!(serde_json::from_value::<Party>(saved).is_err());
    }

    #[test]
    fn current_techniques_and_forgotten_use_counts_survive_save_restore() {
        let mut data = data();
        let character = data.characters.get_mut(&key(0)).unwrap();
        character.allowed_techniques = vec![key(10), key(11)];
        character.techniques = [key(10)].into();
        let added = key::<resonance_content::characters::Entry>(10);
        let definition = character.clone();
        data.characters.insert(added.clone(), definition);
        let mut party = Party::new(&data, Default::default()).unwrap();
        party.formation = data.initial.members[..MAX_FORMATION_SIZE].to_vec();
        assert!(!party.add_member(&data, &added).unwrap());
        assert!(party.member(&added).is_none());
        party.formation = data.initial.formation.clone();
        assert!(party.add_member(&data, &added).unwrap());
        assert!(!party.add_member(&data, &added).unwrap());
        assert_eq!(party.members.last().unwrap().character, added);
        party.members[0].technique_uses.insert(key(11), 42);
        let saved = crate::SavedProgress {
            script_globals: vec![0; 0x100],
            script_assets: Vec::new(),
            party,
            event_flags: Default::default(),
            event_records: Default::default(),
            script_state: Default::default(),
            random_state: 7,
            gameplay_random: Default::default(),
            tick: 0,
        };
        let encoded = serde_json::to_value(saved).unwrap();
        let restored: crate::SavedProgress = serde_json::from_value(encoded.clone()).unwrap();
        let party = restored.into_state(&data).unwrap().party.unwrap();
        assert_eq!(party.members[0].techniques, [key(10)].into());
        assert_eq!(party.members[0].technique_uses[&key(11)], 42);
        assert_eq!(party.members.last().unwrap().character, added);
        assert_eq!(serde_json::to_value(party).unwrap(), encoded["party"]);
    }

    #[test]
    fn starting_techniques_are_not_limited_to_a_64_bit_mask() {
        let mut data = data();
        let character = data.characters.get_mut(&key(0)).unwrap();
        character.allowed_techniques = (1..=65).map(key).collect();
        character.techniques = character.allowed_techniques.iter().cloned().collect();
        character.level_techniques = [(2, character.allowed_techniques.clone())].into();
        let party = Party::new(&data, Default::default()).unwrap();
        assert_eq!(party.members[0].techniques.len(), 65);
    }

    #[test]
    fn field_leaders_need_hp_and_cannot_be_petrified() {
        let data = data();
        let mut party = Party::new(&data, Default::default()).unwrap();
        for hp in [0, 1] {
            let member = &mut party.members[0];
            member.hp = hp;
            assert_eq!(member.knocked_out(), hp == 0);
            assert_eq!(member.can_lead_field(), hp != 0);
            party.validate(&data).unwrap();
        }
        party.members[0].ailments.petrified = true;
        assert!(!party.members[0].can_lead_field());
        party.validate(&data).unwrap();
    }

    #[test]
    fn zero_maximum_hp_cannot_revive_and_small_revivals_restore_one_hp() {
        let mut data = data();
        data.characters.get_mut(&key(0)).unwrap().base_stats[0] = 0;
        let mut party = Party::new(&data, Default::default()).unwrap();
        party.validate(&data).unwrap();
        assert!(!party.members[0].revive(30));
        party.heal(|| 0);
        assert!(party.members[0].knocked_out());
        party.validate(&data).unwrap();
        party.raise_level(&data, 0, 2, None, || 0).unwrap();
        assert_eq!(party.members[0].hp, 1);
        party.validate(&data).unwrap();
        party.members[0].hp = 0;
        assert!(party.members[0].revive(30));
        assert_eq!(party.members[0].hp, 1);
        party.validate(&data).unwrap();
    }

    #[test]
    fn usage_limit_applies_to_learned_and_forgotten_techniques() {
        let data = data();
        let mut party = Party::new(&data, Default::default()).unwrap();
        for learned in [false, true] {
            party.members[0].techniques = if learned {
                [key(10)].into()
            } else {
                Default::default()
            };
            party.members[0].technique_uses.insert(key(10), 999);
            assert!(party.validate(&data).is_ok());
            party.members[0].technique_uses.insert(key(10), 1000);
            assert!(party.validate(&data).is_err());
        }
    }

    #[test]
    fn level_acquisition_uses_catalogue_order_and_preserves_disabled_membership() {
        for battle_growth in [false, true] {
            let mut data = data();
            data.characters.get_mut(&key(0)).unwrap().allowed_techniques =
                vec![key(12), key(10), key(11)];
            data.characters.get_mut(&key(0)).unwrap().techniques = [key(11)].into();
            data.characters.get_mut(&key(0)).unwrap().level_techniques =
                [(2, vec![key(10), key(11), key(12)])].into();

            let mut party = Party::new(&data, Default::default()).unwrap();
            party.members[0].disabled_techniques.insert(key(11));
            if battle_growth {
                party
                    .gain_experience(&data, 0, 10, [0; 7], |_| Ok(true), || 0)
                    .unwrap();
            } else {
                party.raise_level(&data, 0, 2, None, || 0).unwrap();
            }
            assert_eq!(
                party.members[0].techniques,
                [key(10), key(11), key(12)].into()
            );
            assert_eq!(party.members[0].disabled_techniques, [key(11)].into());
            assert_eq!(
                party.members[0].active_shortcuts(),
                [Some(key(12)), Some(key(10)), None, None]
            );
            assert!(party.members[0].technique_uses.is_empty());
            party.validate(&data).unwrap();
        }
    }

    #[test]
    fn event_acquisition_preserves_disabled_choices_shortcuts_and_use_counts() {
        use std::sync::Arc;
        let main: [u16; 12] = [
            0x0200, 1, 0, 0x3000, 0x4000, 0x0200, 10, 0, 0x3000, 0x4000, 0x202e, 0x20ff,
        ];
        let mut words = vec![10, 0, 0, 1, 0, 2, 0, 42, 0, main.len() as u16];
        words.extend(main);
        words.push(0x20ff);
        let program = Arc::new(
            symphonia_script::Program::decode(
                &words
                    .into_iter()
                    .flat_map(u16::to_be_bytes)
                    .collect::<Vec<_>>(),
            )
            .unwrap(),
        );
        for already_learned in [false, true] {
            let data = native_data();

            let arte = native_source::arte(10);
            let mut party = Party::new(&data, Default::default()).unwrap();
            party.members[0].technique_uses.insert(arte.clone(), 42);
            if already_learned {
                party.members[0].techniques.insert(arte.clone());
                party.members[0].disabled_techniques.insert(arte.clone());
            }
            let resources = crate::ResourceLibrary {
                library: data.namespace.clone(),
                session_data: Some(Arc::new(data)),
                ..Default::default()
            };
            let world = crate::GameWorld {
                party: Some(party),
                ..Default::default()
            };
            let mut events = crate::EventRuntime::with_state(
                program.clone(),
                Arc::new(resources),
                world,
                Default::default(),
            )
            .unwrap();
            events.step().unwrap();
            let member = &events.world.party.as_ref().unwrap().members[0];
            assert_eq!(member.techniques, [arte.clone()].into());
            assert_eq!(member.disabled_techniques.contains(&arte), already_learned);
            assert_eq!(member.active_shortcuts(), [None, None, None, None]);
            assert_eq!(member.technique_uses[&arte], 42);
        }
    }

    pub(super) fn technique_menu() -> resonance_content::menu_data::MenuData {
        use resonance_content::menu_data::{Technique, TechniqueUse::*};
        let techniques: BTreeMap<ArteKey, _> = [
            (0, None),
            (0, None),
            (0, None),
            (0, None),
            (
                8,
                Some(Recover {
                    hp: 30,
                    party: false,
                }),
            ),
            (48, Some(Revive { hp: 40 })),
            (10, Some(Cure { party: false })),
            (
                28,
                Some(Recover {
                    hp: 45,
                    party: true,
                }),
            ),
            (24, Some(Cure { party: true })),
        ]
        .into_iter()
        .enumerate()
        .map(|(id, (tp, field_use))| {
            (
                key(id as u16),
                Technique {
                    target: Default::default(),
                    tp,
                    spell: field_use.is_some(),
                    unison_usable: false,
                    rank: 0,
                    element: 0,
                    level: 0,
                    route: 0,
                    prerequisite: None,
                    alternatives: if id == 2 {
                        vec![key(2), key(3)]
                    } else {
                        Vec::new()
                    },
                    elemental: false,
                    field_use,
                },
            )
        })
        .collect();
        let titles: BTreeMap<TitleKey, _> = (0..9)
            .map(|id| {
                (
                    key(id),
                    resonance_content::menu_data::Title {
                        character: key(id),
                        order: 0,
                        growth: [0; 7],
                        costume: None,
                    },
                )
            })
            .collect();
        let skills: BTreeMap<ExSkillKey, _> = (31..47)
            .map(|id| {
                (
                    key(id),
                    resonance_content::menu_data::ExSkill {
                        effects: BTreeSet::new(),
                        stat_bonuses: Vec::new(),
                        save_point_tp_cost: Some(1),
                        tendency: None,
                        activation: resonance_content::menu_data::ExActivation::Constant,
                    },
                )
            })
            .collect();
        let characters: BTreeMap<CharacterKey, _> = (0..9)
            .map(|id| {
                (
                    key(id),
                    resonance_content::menu_data::CharacterExSkills {
                        levels: std::array::from_fn(|level| {
                            std::array::from_fn(|choice| key(31 + level as u16 * 4 + choice as u16))
                        }),
                        compounds: Default::default(),
                    },
                )
            })
            .collect();
        let gem_items = [1, 2, 3, 1, 2].map(key::<resonance_content::items::Entry>);
        serde_json::from_value(serde_json::json!({
            "grade_shop":{"options":[],"labels":{}}, "titles":titles, "techniques":techniques,
            "special_guards":{},
            "world_map":{"field_locations":{},"shops":{}},
            "ex_skills":{"skills":skills,"characters":characters,"gem_items":gem_items}
        }))
        .unwrap()
    }

    #[test]
    fn costume_unlock_depends_on_owned_titles_and_selected_outfit() {
        use resonance_content::menu_data::Title;
        let titles: BTreeMap<TitleKey, _> = [None, Some(key(2)), Some(key(1))]
            .into_iter()
            .enumerate()
            .map(|(index, costume)| {
                (
                    key(index as u16 + 1),
                    Title {
                        character: key(0),
                        order: index as i32,
                        growth: [0; 7],
                        costume,
                    },
                )
            })
            .collect();
        let mut party = Party::new(&data(), Default::default()).unwrap();
        let member = &mut party.members[0];
        member.titles = [key(1), key(2)].into();
        member.costume = key(2);
        member.title = key(1);
        assert_eq!(member.costume_title(&titles), Some(key(2)));
        member.title = key(3); // Scripts can temporarily equip an unlearned title.
        assert_eq!(member.costume_title(&titles), Some(key(2)));
        member.costume = key(1);
        assert_eq!(member.costume_title(&titles), None, "title 3 is not owned");
        member.costume = key(0);
        assert_eq!(member.costume_title(&titles), None, "default has no unlock");
    }

    #[test]
    fn saved_titles_are_checked_against_each_characters_prepared_rules() {
        let mut data = data();
        let mut menus = technique_menu();
        for id in 10..50 {
            menus.titles.insert(
                key(id),
                resonance_content::menu_data::Title {
                    character: key(0),
                    order: 0,
                    growth: [0; 7],
                    costume: None,
                },
            );
        }
        data.rules = Some(std::sync::Arc::new(menus));
        let mut party = Party::new(&data, Default::default()).unwrap();
        party.members[0].title = key(32);
        party.members[0].titles.insert(key(32));
        let mut loaded: Party =
            serde_json::from_slice(&serde_json::to_vec(&party).unwrap()).unwrap();
        loaded.bind_rules(&data);
        loaded.validate(&data).unwrap();
        let saved = serde_json::to_value(&loaded).unwrap();
        assert!(saved["members"][0].get("rules").is_none());
        for (owner, equipped, owned) in [(0, 0, 50), (0, 50, 50), (1, 0, 2), (0, 1, 1)] {
            let mut invalid = saved.clone();
            invalid["members"][owner]["title"] =
                serde_json::to_value(key::<resonance_content::titles::Entry>(equipped)).unwrap();
            invalid["members"][owner]["titles"] = serde_json::json!([
                key::<resonance_content::titles::Entry>(0),
                key::<resonance_content::titles::Entry>(owned)
            ]);
            let invalid: Party = serde_json::from_value(invalid).unwrap();
            assert!(invalid.validate(&data).is_err());
        }
        data.rules = None;
        assert!(loaded.validate(&data).is_err());
        Party::new(&data, Default::default())
            .unwrap()
            .validate(&data)
            .unwrap();
    }

    #[test]
    fn menu_forgetting_preserves_use_counts_and_clears_assignments() {
        let mut menus = technique_menu();
        menus.techniques.get_mut(&key(2)).unwrap().alternatives = (2..=7).map(key).collect();
        let mut data = data();
        let character = data.characters.get_mut(&key(0)).unwrap();
        character.allowed_techniques = (1..=7).map(key).collect();
        character.level_techniques.clear();
        character.techniques = character.allowed_techniques.iter().cloned().collect();
        let mut party = Party::new(&data, Default::default()).unwrap();
        party.formation = vec![key(0), key(1), key(2)];
        party.members[1].techniques.insert(key(10));
        party.members[0].disabled_techniques.insert(key(2));
        party.members[0].technique_uses.insert(key(2), 500);
        party.members[0].set_active_shortcuts([Some(key(1)), None, Some(key(3)), None]);
        let shortcut = |character: usize, technique| {
            Some(TechniqueShortcut {
                character: key(u16::try_from(character).unwrap_or(u16::MAX)),
                technique: key(technique),
            })
        };
        assert!(party.assign_technique(0, 1, shortcut(0, 2)).unwrap());
        assert!(!party.assign_technique(0, 1, shortcut(0, 2)).unwrap());
        assert!(party.assign_technique(2, 4, shortcut(0, 3)).unwrap());
        let before = serde_json::to_value(&party).unwrap();
        for (slot, owner, tech) in [(1, 1, 10), (4, usize::MAX, 3), (4, 0, 20), (6, 0, 2)] {
            assert!(
                party
                    .assign_technique(0, slot, shortcut(owner, tech))
                    .is_err()
            );
        }
        assert_eq!(serde_json::to_value(&party).unwrap(), before);
        party.members[0].doll_progress = Some(DollProgress::default());
        assert!(!party.forget_technique(&menus, 0, &key(2)).unwrap());
        party.members[0].doll_progress = None;
        assert!(!party.forget_technique(&menus, 0, &key(1)).unwrap());
        assert!(party.forget_technique(&menus, 0, &key(2)).unwrap());
        assert_eq!(party.members[0].techniques, [key(1)].into());
        assert_eq!(party.members[0].technique_uses[&key(2)], 500);
        assert!(party.members[0].disabled_techniques.is_empty());
        assert_eq!(
            party.members[0].active_shortcuts(),
            [Some(key(1)), None, None, None]
        );
        assert_eq!(party.members[2].assist_shortcuts()[0], None);
        party.validate(&data).unwrap();
    }

    #[test]
    fn disabling_both_arte_paths_cleans_the_whole_roster_without_losing_counts() {
        let mut data = data();
        let mut menus = technique_menu();
        menus.techniques.get_mut(&key(2)).unwrap().route = 1;
        menus.techniques.get_mut(&key(3)).unwrap().route = 2;
        menus.techniques.get_mut(&key(4)).unwrap().route = 3;
        data.rules = Some(std::sync::Arc::new(menus));
        for character in data.characters.values_mut() {
            character.allowed_techniques = vec![key(1), key(2), key(3), key(4)];
            character.techniques = character.allowed_techniques.iter().cloned().collect();
            character.level_techniques.clear();
        }
        let mut party = Party::new(&data, Default::default()).unwrap();
        for (index, member) in party.members.iter_mut().enumerate() {
            member.technique_balance = [-100, 0, 100][index % 3];
            member.set_active_shortcuts([Some(key(1)), Some(key(2)), Some(key(3)), Some(key(4))]);
            member.disabled_techniques = [key(2), key(3)].into();
            member.technique_uses = [(key(2), 145), (key(3), 234)].into();
            let other = (index + 1) % 9;
            member
                .arte_bindings
                .push(resonance_content::input::ArteBinding {
                    chord: resonance_content::input::InputChord::shortcut(4).unwrap(),
                    caster: Some(key(other as u16)),
                    technique: key(if other % 3 == 2 { 2 } else { 3 }),
                });
        }
        party.settings.preferences.learn_both_arte_paths = true;
        let encoded = serde_json::to_value(&party).unwrap();
        assert_eq!(encoded["settings"]["learn_both_arte_paths"], true);
        let mut loaded: Party = serde_json::from_value(encoded).unwrap();
        assert!(loaded.settings.preferences.learn_both_arte_paths);
        loaded.bind_rules(&data);
        loaded.forget_opposite_path_artes();
        for member in &loaded.members {
            let kept = if member.technique_balance <= 0 { 2 } else { 3 };
            assert_eq!(member.techniques, [key(1), key(kept), key(4)].into());
            assert_eq!(member.disabled_techniques, [key(kept)].into());
            assert_eq!(
                member.active_shortcuts(),
                if kept == 2 {
                    [Some(key(1)), Some(key(2)), None, Some(key(4))]
                } else {
                    [Some(key(1)), None, Some(key(3)), Some(key(4))]
                }
            );
            assert_eq!(member.assist_shortcuts(), [None, None]);
            assert_eq!(member.technique_uses, [(key(2), 145), (key(3), 234)].into());
        }
        loaded.settings.preferences.learn_both_arte_paths = false;
        let encoded = serde_json::to_value(&loaded).unwrap();
        assert_eq!(encoded["settings"]["learn_both_arte_paths"], false);
        let restored: Party = serde_json::from_value(encoded).unwrap();
        assert!(!restored.settings.preferences.learn_both_arte_paths);
        restored.validate(&data).unwrap();
    }

    #[test]
    fn field_techniques_heal_cure_revive_and_reject_without_spending_tp() {
        let menus = technique_menu();
        let mut party = Party::new(&data(), Default::default()).unwrap();
        party.formation = vec![key(0), key(3)];
        party.members[3].techniques.extend([key(4), key(5), key(6)]);
        party.members[3].base_stats[1] = 100;
        party.members[3].tp = 100;
        party.members[0].hp = 1;
        assert_eq!(
            party.cast_technique(&menus, 3, 0, &key(4), false).unwrap(),
            Some(symphonia_constants::ServiceCue::Recovery)
        );
        assert_eq!((party.members[0].hp, party.members[3].tp), (31, 92));
        for (hp, petrified, tp) in [(100, false, 92), (1, true, 92), (1, false, 7)] {
            party.members[0].hp = hp;
            party.members[3].ailments.petrified = petrified;
            party.members[3].tp = tp;
            let before = serde_json::to_value(&party).unwrap();
            assert_eq!(
                party.cast_technique(&menus, 3, 0, &key(4), false).unwrap(),
                None
            );
            assert_eq!(serde_json::to_value(&party).unwrap(), before);
        }
        party.members[3].ailments = Default::default();
        party.members[3].tp = 100;
        party.members[0].hp = 0;
        party.members[0].tp = 0;
        party.members[0].ailments.poison = Poison::Both;
        party.members[0].queued_buffs.insert(StatBuff::AttackUp);
        assert_eq!(
            party.cast_technique(&menus, 3, 0, &key(5), false).unwrap(),
            Some(symphonia_constants::ServiceCue::Remedy)
        );
        assert_eq!(
            (
                party.members[0].hp,
                party.members[0].tp,
                party.members[0].ailments
            ),
            (40, 0, Ailments::default())
        );
        assert_eq!(party.members[3].tp, 52);
        party.members[0].ailments = Ailments {
            poison: Poison::Both,
            paralysis: true,
            petrified: true,
            curse: true,
        };
        assert_eq!(
            party.cast_technique(&menus, 3, 0, &key(6), false).unwrap(),
            Some(symphonia_constants::ServiceCue::Remedy)
        );
        assert!(party.members[0].ailments.is_empty());
        assert_eq!(party.members[0].queued_buffs, [StatBuff::AttackUp].into());
        assert_eq!(party.members[3].tp, 42);
        let before = serde_json::to_value(&party).unwrap();
        assert!(party.cast_technique(&menus, 9, 0, &key(4), false).is_err());
        assert!(party.cast_technique(&menus, 3, 0, &key(99), false).is_err());
        assert_eq!(
            party.cast_technique(&menus, 3, 8, &key(4), false).unwrap(),
            None
        );
        assert_eq!(serde_json::to_value(&party).unwrap(), before);
    }

    #[test]
    fn group_field_techniques_include_reserves_skip_knockouts_and_charge_once() {
        let menus = technique_menu();
        let mut party = Party::new(&data(), Default::default()).unwrap();
        party.formation = vec![key(0), key(1), key(2), key(3), key(4)];
        party.members[3].techniques.extend([key(7), key(8)]);
        party.members[3].base_stats[1] = 100;
        party.members[3].tp = 100;
        let ailments = Ailments {
            poison: Poison::Both,
            paralysis: true,
            petrified: true,
            curse: true,
        };
        for index in [0, 2, 4] {
            party.members[index].hp = 1;
            party.members[index].ailments = ailments;
        }
        party.members[1].hp = 0;
        party.members[1].ailments = ailments;
        assert_eq!(
            party.cast_technique(&menus, 3, 1, &key(7), false).unwrap(),
            Some(symphonia_constants::ServiceCue::Recovery)
        );
        assert_eq!(party.members[3].tp, 72);
        assert_eq!(
            party.cast_technique(&menus, 3, 1, &key(8), false).unwrap(),
            Some(symphonia_constants::ServiceCue::Remedy)
        );
        assert_eq!(party.members[3].tp, 48);
        for index in [0, 2, 4] {
            assert_eq!(
                (party.members[index].hp, party.members[index].ailments),
                (46, Ailments::default())
            );
        }
        assert_eq!(
            (party.members[1].hp, party.members[1].ailments),
            (0, ailments)
        );
        let before = serde_json::to_value(&party).unwrap();
        assert_eq!(
            party.cast_technique(&menus, 3, 4, &key(8), false).unwrap(),
            None
        );
        assert_eq!(serde_json::to_value(&party).unwrap(), before);
    }

    #[test]
    fn only_a_learned_guard_uses_max_tp_for_a_shared_arte() {
        let mut menus = technique_menu();
        let arte = key(10);
        menus.techniques.insert(
            arte.clone(),
            resonance_content::menu_data::Technique {
                tp: 8,
                ..Default::default()
            },
        );
        menus.special_guards.insert(key(0), arte.clone());
        let mut data = data();
        data.rules = Some(std::sync::Arc::new(menus));
        let mut party = Party::new(&data, Default::default()).unwrap();
        let menus = data.rules.as_ref().unwrap();
        assert_eq!(party.members[0].technique_cost(menus, &arte, false), 8);
        for member in &mut party.members[..2] {
            member.techniques.insert(arte.clone());
            member.base_stats[1] = 179;
        }
        assert_eq!(party.members[0].technique_cost(menus, &arte, false), 17);
        assert_eq!(party.members[1].technique_cost(menus, &arte, false), 8);
        party.members[0].base_stats[1] = 9;
        assert_eq!(party.members[0].technique_cost(menus, &arte, false), 8);
    }

    #[test]
    fn equipment_and_save_point_skills_apply_the_actual_cast_cost() {
        use resonance_content::menu_data::TpDiscount;
        let mut menus = technique_menu();
        let item: resonance_content::menu_data::Item = serde_json::from_value(serde_json::json!({
            "category":0,"battle_usable":false,"equipment_stats":vec![0;7],
            "price":0,"transforms_to":null
        }))
        .unwrap();
        menus.items = (0..3).map(|id| (key(id), item.clone())).collect();
        menus.items.get_mut(&key(1)).unwrap().properties.tp_discount = TpDiscount::Third;
        menus.items.get_mut(&key(2)).unwrap().properties.tp_discount = TpDiscount::Half;
        let mut data = data();
        data.items.get_mut(&key(1)).unwrap().equipment_kind =
            Some(symphonia_constants::EquipmentClass::Accessory);
        data.items.get_mut(&key(2)).unwrap().equipment_kind =
            Some(symphonia_constants::EquipmentClass::Accessory);
        data.rules = Some(std::sync::Arc::new(menus.clone()));
        let mut party = Party::new(&data, Default::default()).unwrap();
        party.formation = vec![key(0), key(3)];
        party.members[3].techniques.insert(key(4));
        party.members[3].equipment[3] = Some(key(1));
        assert_eq!(party.members[3].technique_cost(&menus, &key(4), false), 5);
        party.members[3].equipment[3] = Some(key(2));
        assert_eq!(party.members[3].technique_cost(&menus, &key(4), false), 4);
        party.items.insert(key(1), 1);
        assert!(party.set_ex_gem(&data, 3, 0, 1).unwrap());
        assert!(party.set_ex_skill(&data, 3, 0, &key(31)).unwrap());
        party.members[0].hp = 1;
        party.members[3].tp = 1;
        assert_eq!(party.members[3].technique_cost(&menus, &key(4), true), 1);
        let before = serde_json::to_value(&party).unwrap();
        assert_eq!(
            party.cast_technique(&menus, 3, 0, &key(4), false).unwrap(),
            None
        );
        assert_eq!(serde_json::to_value(&party).unwrap(), before);
        assert_eq!(
            party.cast_technique(&menus, 3, 0, &key(4), true).unwrap(),
            Some(symphonia_constants::ServiceCue::Recovery)
        );
        assert_eq!((party.members[0].hp, party.members[3].tp), (31, 0));
        assert_eq!(
            party.cast_technique(&menus, 3, 0, &key(4), true).unwrap(),
            None
        );
    }

    #[test]
    fn ailments_and_queued_buffs_roundtrip() {
        let data = data();
        let mut party = Party::new(&data, Default::default()).unwrap();
        for petrified in [false, true] {
            let ailments = Ailments {
                poison: Poison::Both,
                paralysis: true,
                petrified,
                curse: true,
            };
            party.members[0].ailments = ailments;
            party.members[0]
                .queued_buffs
                .insert(StatBuff::MagicDefenseUp);
            let value = serde_json::to_value(&party).unwrap();
            let loaded: Party = serde_json::from_value(value.clone()).unwrap();
            assert_eq!(loaded.members[0].ailments, ailments);
            assert_eq!(
                loaded.members[0].queued_buffs,
                [StatBuff::MagicDefenseUp].into()
            );
            loaded.validate(&data).unwrap();
            assert_eq!(serde_json::to_value(loaded).unwrap(), value);
        }
        let native = serde_json::to_value(&party).unwrap();
        for missing in ["ailments", "queued_buffs"] {
            let mut incomplete = native.clone();
            incomplete["members"][0]
                .as_object_mut()
                .unwrap()
                .remove(missing);
            assert!(serde_json::from_value::<Party>(incomplete).is_err());
        }
        let mut legacy = native;
        legacy["members"][0]["conditions"] = serde_json::json!(0);
        assert!(serde_json::from_value::<Party>(legacy).is_err());
    }

    #[test]
    fn equipment_transfers_items_and_tracks_stack_limits_and_discoveries() {
        let data = data();
        let mut party = Party::new(&data, Default::default()).unwrap();
        party.change_item(&data, &key(1), 3).unwrap();
        party.change_item(&data, &key(2), 1).unwrap();
        party.equip(&data, 0, &key(1)).unwrap();
        assert_eq!(party.items[&key(1)], 2);
        party.equip(&data, 0, &key(2)).unwrap();
        assert_eq!(party.items[&key(1)], 3);
        assert!(!party.items.contains_key(&key(2)));
        assert_eq!(party.members[0].equipment[0], Some(key(2)));
        party.unequip(&data, 0, 0).unwrap();
        assert_eq!(party.items[&key(2)], 1);
        assert_eq!(party.members[0].equipment[0], None);
        assert!(party.change_item(&data, &key(3), 10).unwrap());
        assert_eq!(party.items[&key(3)], 1);
        assert!(!party.change_item(&data, &key(3), 1).unwrap());
        party.change_item(&data, &key(3), -8).unwrap();
        assert!(!party.items.contains_key(&key(3)));
        assert!(party.found_items.contains(&key(3)));
        assert_eq!(party.recent_items[0], key(3));
    }

    #[test]
    fn an_equipment_swap_with_no_room_leaves_inventory_and_equipment_intact() {
        let data = data();
        let mut party = Party::new(&data, Default::default()).unwrap();
        party.change_item(&data, &key(3), 1).unwrap();
        party.equip(&data, 0, &key(3)).unwrap();
        party.change_item(&data, &key(3), 1).unwrap();
        party.change_item(&data, &key(1), 2).unwrap();
        let before = party.items.clone();
        assert!(party.equip(&data, 0, &key(1)).is_err());
        assert_eq!(party.items, before);
        assert_eq!(party.members[0].equipment[0], Some(key(3)));
        assert!(party.unequip(&data, 0, 0).is_err());
        assert_eq!(party.items, before);
        assert_eq!(party.members[0].equipment[0], Some(key(3)));
    }

    #[test]
    fn malformed_equipped_item_is_a_transaction_error_without_partial_swap() {
        let mut data = data();
        let mut party = Party::new(&data, Default::default()).unwrap();
        party.change_item(&data, &key(1), 1).unwrap();
        party.members[0].equipment[0] = Some(key(u16::MAX));
        let before = serde_json::to_value(&party).unwrap();

        let error = party.equip_slot(&data, 0, 0, Some(&key(1))).unwrap_err();

        assert_eq!(error.to_string(), "unknown equipped item");
        assert_eq!(serde_json::to_value(&party).unwrap(), before);

        party.members[0].equipment[0] = None;
        data.rules = Some(std::sync::Arc::new(technique_menu()));
        party.bind_rules(&data);
        party.validate(&data).unwrap();
        let before = serde_json::to_value(&party).unwrap();
        assert_eq!(
            party
                .equip_slot(&data, 0, 0, Some(&key(1)))
                .unwrap_err()
                .to_string(),
            "equipment properties were not prepared for item items/test-1"
        );
        assert_eq!(serde_json::to_value(&party).unwrap(), before);
        data.characters.get_mut(&key(0)).unwrap().equipment[0] = Some(key(1));
        assert!(Party::new(&data, Default::default()).is_err());
    }

    #[test]
    fn saved_equipment_and_edits_share_slot_and_character_eligibility() {
        let mut data = data();
        data.items.get_mut(&key(1)).unwrap().allowed_characters =
            resonance_content::items::Characters::Named(vec![key(0)]);
        data.items.get_mut(&key(2)).unwrap().equipment_kind =
            Some(symphonia_constants::EquipmentClass::Accessory);
        data.items.get_mut(&key(3)).unwrap().equipment_kind = None;
        let mut party = Party::new(&data, Default::default()).unwrap();
        party.validate(&data).unwrap(); // Empty equipment is valid.
        for id in 1..=3 {
            party.change_item(&data, &key(id), 2).unwrap();
        }
        for (member, slot, id) in [(0, 3, 1), (1, 0, 1), (0, 0, 3)] {
            let before = serde_json::to_value(&party).unwrap();
            assert!(
                !party
                    .equip_slot(&data, member, slot, Some(&key(id)))
                    .unwrap()
            );
            assert_eq!(serde_json::to_value(&party).unwrap(), before);

            let mut saved = party.clone();
            saved.members[member].equipment[slot] = Some(key(id));
            assert!(saved.validate(&data).is_err());
            data.characters
                .get_mut(&key(member as u16))
                .unwrap()
                .equipment[slot] = Some(key(id));
            assert!(Party::new(&data, Default::default()).is_err());
            data.characters
                .get_mut(&key(member as u16))
                .unwrap()
                .equipment[slot] = None;
        }
        assert!(party.equip_slot(&data, 0, 0, Some(&key(1))).unwrap());
        for slot in [3, 4] {
            assert!(party.equip_slot(&data, 0, slot, Some(&key(2))).unwrap());
        }
        party.validate(&data).unwrap();
        assert_eq!(
            party.members[0].equipment,
            [Some(key(1)), None, None, Some(key(2)), Some(key(2)), None]
        );
        party.unequip(&data, 0, 0).unwrap();
        party.validate(&data).unwrap();
        assert_eq!(party.items[&key(1)], 2);
        data.rules = Some(std::sync::Arc::new(technique_menu()));
        assert_eq!(
            party.validate(&data).unwrap_err().to_string(),
            format!(
                "invalid saved equipment {} in slot 3 for {}",
                key::<resonance_content::items::Entry>(2),
                party.members[0].character
            )
        );
    }

    #[test]
    fn field_growth_and_healing_use_saved_gameplay_randomness() {
        use std::sync::Arc;
        use symphonia_script::NativeCall;
        let data = Arc::new(native_data());
        let mut words = vec![4, 0, 0, 0];
        for (call, args) in [
            (NativeCall::RaisePartyMemberLevel, &[1, 3][..]),
            (NativeCall::AdjustPartyVitals, &[0][..]),
        ] {
            for &arg in args {
                words.extend([0x0200, arg, 0, 0x3000, 0x4000]);
            }
            words.push(0x2000 | u16::from(call as u8));
        }
        words.push(0x20ff);
        let program = Arc::new(
            symphonia_script::Program::decode(
                &words
                    .into_iter()
                    .flat_map(u16::to_be_bytes)
                    .collect::<Vec<_>>(),
            )
            .unwrap(),
        );
        let resources = Arc::new(crate::ResourceLibrary {
            library: data.namespace.clone(),
            session_data: Some(data.clone()),
            ..Default::default()
        });
        let gameplay = crate::GameplayRandom::new(41);
        let run = |cosmetic| {
            let mut party = Party::new(&data, Default::default()).unwrap();
            party.members[0].hp = 1;
            party.members[0].ailments.poison = Poison::Both;
            let events = crate::EventRuntime::with_state(
                program.clone(),
                resources.clone(),
                crate::GameWorld {
                    party: Some(party),
                    random_state: cosmetic,
                    gameplay_random: gameplay,
                    ..Default::default()
                },
                Default::default(),
            )
            .unwrap();
            assert_eq!(events.world.random_state, cosmetic);
            assert_ne!(events.world.gameplay_random, gameplay);
            let party = events.world.party.unwrap();
            assert_eq!(party.members[0].level, 3);
            assert!(
                party
                    .members
                    .iter()
                    .all(|member| [member.hp, member.tp] == member.maximum_vitals()
                        && member.ailments.is_empty())
            );
            (
                party
                    .members
                    .iter()
                    .map(|member| (member.base_stats, member.luck))
                    .collect::<Vec<_>>(),
                events.world.gameplay_random,
            )
        };
        assert_eq!(run(0), run(u32::MAX));
    }

    #[test]
    fn level_recovery_and_currency_update_persistent_state() {
        let data = data();
        let mut party = Party::new(&data, Default::default()).unwrap();
        let mut draws = 0;
        party
            .raise_level(&data, 0, 3, None, || {
                draws += 1;
                3
            })
            .unwrap();
        assert_eq!(draws, 14);
        assert_eq!(party.members[0].experience, 30);
        assert_eq!(party.members[0].hp, 104);
        assert_eq!(party.members[0].tp, 24);
        assert_eq!(
            party.members[0].active_shortcuts(),
            [Some(key(10)), None, None, None]
        );
        party
            .raise_level(&data, 0, 2, None, || {
                panic!("lower level must not draw random numbers")
            })
            .unwrap();
        assert_eq!(party.members[0].level, 3);
        party.members[0].ailments.poison = Poison::Both;
        party.members[0].queued_buffs.insert(StatBuff::AttackUp);
        party.members[0].hp = 1;
        party.heal(|| 207);
        assert_eq!(party.members[0].hp, 104);
        assert!(party.members[0].ailments.is_empty());
        assert!(party.members[0].queued_buffs.is_empty());
        assert_eq!(party.members[0].luck, 7);
        assert_eq!(party.members[0].overlimit, 40);
        assert_eq!(party.add_gald(500), 500);
        assert_eq!(party.add_gald(-600), 0);
        assert_eq!(party.spent_gald, 500);
        assert_eq!(party.add_gald(i32::MAX), 99_999_999);
    }
    #[test]
    fn scripted_minimal_recovery_revives_only_incapacitated_members() {
        let mut party = Party::new(&data(), Default::default()).unwrap();
        for (member, hp, paralysis, petrified, curse) in [
            (0, 0, true, false, false),
            (1, 80, false, true, true),
            (2, 60, true, false, false),
        ] {
            party.members[member].ailments = Ailments {
                paralysis,
                petrified,
                curse,
                ..Default::default()
            };
            party.members[member].hp = hp;
            party.members[member].tp = 7;
            party.members[member].luck = 33;
            party.members[member].overlimit = 50;
        }
        party.revive_incapacitated();
        assert_eq!(
            party.members[..3]
                .iter()
                .map(|m| (
                    m.hp,
                    m.ailments.paralysis,
                    m.ailments.petrified,
                    m.ailments.curse
                ))
                .collect::<Vec<_>>(),
            [
                (1, true, false, false),
                (1, false, false, true),
                (60, true, false, false)
            ]
        );
        for member in &party.members[..3] {
            assert_eq!((member.tp, member.luck, member.overlimit), (7, 33, 50));
        }
    }

    #[test]
    fn battle_growth_preserves_experience_vitals_and_technique_owner_order() {
        let mut data = data();
        data.characters.get_mut(&key(0)).unwrap().allowed_techniques =
            vec![key(12), key(10), key(11), key(13), key(14), key(99)];
        data.characters.get_mut(&key(0)).unwrap().level_techniques = [
            (2, vec![key(10), key(11), key(12), key(99)]),
            (3, vec![key(13)]),
            (4, vec![key(14)]),
        ]
        .into();
        data.characters.get_mut(&key(0)).unwrap().growth[0].random = 0;
        let mut party = Party::new(&data, Default::default()).unwrap();
        party.members[0].techniques.insert(key(99));
        party.members[0].hp = 17;
        party.members[0].tp = 3;
        party.members[0].ailments.poison = Poison::Mild;
        let mut draws = 0;
        let learned = party
            .gain_experience(
                &data,
                0,
                37,
                [1; 7],
                |id| {
                    assert!(
                        id != &key(14) && id != &key(99),
                        "policy queried for an ineligible technique"
                    );
                    Ok(id != &key(11))
                },
                || {
                    draws += 1;
                    3
                },
            )
            .unwrap();
        assert_eq!(draws, 14); // Even a zero-random growth range consumes a draw.
        assert_eq!(party.members[0].level, 3);
        assert_eq!(party.members[0].experience, 37);
        assert_eq!((party.members[0].hp, party.members[0].tp), (17, 3));
        assert_eq!(party.members[0].ailments.poison, Poison::Mild);
        assert_eq!(party.members[0].base_stats[0], 104);
        assert_eq!(learned.techniques, [key(12), key(10), key(13)]);
        assert_eq!(learned.notices, [key(10), key(13)]);
        assert_eq!(
            party.members[0].active_shortcuts(),
            [Some(key(12)), Some(key(10)), Some(key(13)), None]
        );
        party
            .gain_experience(&data, 0, 0, [1; 7], |_| Ok(true), || panic!("no new level"))
            .unwrap();
        assert_eq!(party.members[0].experience, 37);
        party
            .gain_experience(&data, 0, u32::MAX, [1; 7], |_| Ok(true), || 0)
            .unwrap();
        assert_eq!(party.members[0].experience, 9_999_999);
        assert_eq!((party.members[0].hp, party.members[0].tp), (17, 3));
    }
}

#[derive(Debug, Clone, serde::Deserialize)]
#[serde(from = "SavedSettings")]
pub struct Settings {
    pub preferences: resonance_content::menu_data::CustomizeSettings,
    /// Manual 0, semi-auto 1, auto 2; one entry per battle controller.
    pub battle_controls: [u8; 4],
}

/// Only the difficulty and arte-path choice affect restoring this playthrough.
/// Device and display settings belong to config.toml.
#[derive(serde::Serialize, serde::Deserialize)]
#[serde(deny_unknown_fields)]
struct SavedSettings {
    battle_controls: [u8; 4],
    battle_rank: u8,
    learn_both_arte_paths: bool,
}
impl serde::Serialize for Settings {
    fn serialize<S: serde::Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        SavedSettings {
            battle_controls: self.battle_controls,
            battle_rank: self.preferences.battle_rank,
            learn_both_arte_paths: self.preferences.learn_both_arte_paths,
        }
        .serialize(serializer)
    }
}
impl From<SavedSettings> for Settings {
    fn from(saved: SavedSettings) -> Self {
        Self {
            battle_controls: saved.battle_controls,
            preferences: resonance_content::menu_data::CustomizeSettings {
                battle_rank: saved.battle_rank,
                learn_both_arte_paths: saved.learn_both_arte_paths,
                ..Default::default()
            },
        }
    }
}
impl Default for Settings {
    fn default() -> Self {
        Self {
            preferences: Default::default(),
            battle_controls: [1, 2, 2, 2],
        }
    }
}

#[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Party {
    /// Progress for unavailable content travels with the party, outside live gameplay.
    #[serde(default, skip_serializing_if = "recovery::Inactive::is_empty")]
    pub(crate) inactive: std::sync::Arc<recovery::Inactive>,
    /// Saved Unison gauge; battle units are this value shifted left four.
    #[serde(deserialize_with = "recovery::number")]
    pub unison_gauge: u8,
    pub battles: BattleStatistics,
    pub new_game_plus: new_game_plus::State,
    /// Completed playthroughs, queried by original field scripts.
    #[serde(deserialize_with = "recovery::number")]
    pub game_clears: u8,
    pub battle_rules: crate::battle::Rules,
    pub figurines: BTreeSet<resonance_content::figurine::Key>,
    pub figurine_reserved_flags: BTreeSet<u16>,
    pub monsters: BTreeMap<resonance_content::monster::Key, MonsterKnowledge>,
    pub travel: Travel,
    pub cooking: Cooking,
    /// Preset orders are saved together. Each caption can be renamed independently.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub strategy_presets: Option<[SavedStrategyPreset; 3]>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub encounter_modifier: Option<EncounterModifier>,
    /// Movement phase survives field transitions, but is not saved progression.
    #[serde(skip)]
    pub(crate) field_steps: u16,
    /// The ending temporarily enables event voices across several fields.
    /// Config writes always use the player's original preference.
    #[serde(skip)]
    pub(crate) event_voiceover_override: Option<bool>,
    /// Steam starts on movie 13, then replays alternate from movie zero.
    #[serde(skip)]
    pub(crate) use_second_opening: bool,
    pub viewed_skits:
        BTreeSet<resonance_content::resources::Key<resonance_content::skit::document::Definition>>,
    pub members: Vec<Member>,
    pub formation: Vec<CharacterKey>,
    pub field_leader: Option<CharacterKey>,
    pub leader_locked: bool,
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub stored_dolls: BTreeMap<ItemKey, DollProgress>,
    #[serde(deserialize_with = "recovery::counts")]
    pub items: BTreeMap<ItemKey, u8>,
    pub found_items: BTreeSet<ItemKey>,
    pub recent_items: Vec<ItemKey>,
    #[serde(deserialize_with = "recovery::number")]
    pub gald: u32,
    /// Grade is stored in hundredths; script purchases use whole Grade amounts.
    #[serde(deserialize_with = "recovery::number")]
    pub grade_hundredths: u32,
    pub collectors_book_complete: bool,
    pub monster_book_complete: bool,
    pub figurine_book_complete: bool,
    #[serde(deserialize_with = "recovery::number")]
    pub spent_gald: u32,
    pub settings: Settings,
}
impl Party {
    pub fn event_voiceover(&self) -> bool {
        self.event_voiceover_override
            .unwrap_or(self.settings.preferences.event_voiceover)
    }

    pub fn field_audio_levels(&self) -> [u8; 3] {
        let volumes = &self.settings.preferences.volumes;
        [
            volumes.music,
            volumes.effects,
            if self.event_voiceover() {
                volumes.voice
            } else {
                0
            },
        ]
    }

    fn validate_battle_flags(flags: u16) -> anyhow::Result<()> {
        anyhow::ensure!(
            flags & !crate::battle::Rules::SUPPORTED_MODIFIERS == 0,
            "unsupported saved battle flags {flags:#06x}"
        );
        Ok(())
    }

    /// Replace stored battle flags and return their previous value.
    pub fn exchange_battle_flags(&mut self, value: i32) -> anyhow::Result<u16> {
        let flags = u16::try_from(value)
            .map_err(|_| anyhow::anyhow!("unsupported saved battle flags {value}"))?;
        Ok(std::mem::replace(&mut self.battle_rules.modifiers, flags))
    }

    /// The leader flag is independent of story availability.
    pub fn initial_unison_full(&self) -> anyhow::Result<bool> {
        Self::validate_battle_flags(self.battle_rules.modifiers)?;
        Ok(self.battle_rules.modifiers & crate::battle::Rules::UNISON_FULL != 0)
    }

    /// Keep the selected leader unless absent, knocked out or petrified.
    /// The manual selection lock does not prevent this automatic fallback.
    pub fn member_index(&self, character: &CharacterKey) -> Result<usize, String> {
        self.members
            .iter()
            .position(|member| &member.character == character)
            .ok_or_else(|| format!("party has no character {character}"))
    }
    pub fn member(&self, character: &CharacterKey) -> Option<&Member> {
        self.members
            .iter()
            .find(|member| &member.character == character)
    }
    /// Initialize an admitted character only when explicitly acquired, retaining roster order.
    pub fn acquire_member(
        &mut self,
        data: &SessionData,
        key: &CharacterKey,
    ) -> Result<usize, String> {
        if let Some(index) = self
            .members
            .iter()
            .position(|member| &member.character == key)
        {
            return Ok(index);
        }
        let mut member = Member::new(data, key).map_err(|e| format!("{e:#}"))?;
        member.apply_starting_hp(&self.new_game_plus.benefits);
        let orders = self
            .strategy_presets
            .as_ref()
            .map(|_| {
                data.rules
                    .as_ref()
                    .ok_or("strategy rules are missing")?
                    .strategy
                    .presets
                    .iter()
                    .map(|preset| {
                        preset
                            .get(key)
                            .copied()
                            .ok_or("character strategy defaults are missing")
                    })
                    .collect::<Result<Vec<_>, _>>()
            })
            .transpose()?;
        if let (Some(presets), Some(orders)) = (&mut self.strategy_presets, orders) {
            for (preset, orders) in presets.iter_mut().zip(orders) {
                preset.members.insert(key.clone(), orders);
            }
        }
        let index = self.members.len();
        self.members.push(member);
        Ok(index)
    }

    pub fn add_member(&mut self, data: &SessionData, key: &CharacterKey) -> Result<bool, String> {
        if self.formation.len() >= MAX_FORMATION_SIZE || self.formation.contains(key) {
            return Ok(false);
        }
        self.acquire_member(data, key)?;
        self.formation.push(key.clone());
        self.restore_field_leader();
        Ok(true)
    }

    pub fn restore_field_leader(&mut self) -> Option<CharacterKey> {
        let available = |key: &CharacterKey| self.member(key).is_some_and(Member::can_lead_field);
        if !self
            .field_leader
            .as_ref()
            .is_some_and(|key| self.formation.contains(key) && available(key))
        {
            self.field_leader = self
                .formation
                .iter()
                .find(|key| available(key))
                .cloned()
                .or_else(|| {
                    self.field_leader
                        .as_ref()
                        .filter(|key| self.formation.contains(key))
                        .cloned()
                })
                .or_else(|| self.formation.first().cloned());
        }
        self.field_leader.clone()
    }

    pub fn validate(&self, data: &SessionData) -> anyhow::Result<()> {
        use anyhow::ensure;
        ensure!(
            self.members.iter().all(|m| m
                .name
                .as_ref()
                .is_none_or(|name| (1..=12).contains(&name.chars().count())
                    && !name.chars().any(char::is_control))),
            "invalid saved character name"
        );
        self.settings.preferences.validate()?;
        self.battles.validate()?;
        self.travel.validate()?;
        ensure!(
            self.game_clears <= MAX_GAME_CLEARS,
            "invalid saved game clear count"
        );
        for (key, knowledge) in &self.monsters {
            let catalogue = data.catalogue::<resonance_content::monster::Monster>()?;
            if let Ok(definition) = catalogue.get(key) {
                ensure!(
                    usize::from(knowledge.variant) < definition.statistics.len(),
                    "invalid saved monster variant for {key}"
                );
            }
        }
        ensure!(
            self.member(&self.cooking.chef).is_some()
                && self
                    .cooking
                    .recipe
                    .as_ref()
                    .is_none_or(|key| self.cooking.known.contains(key))
                && self
                    .members
                    .iter()
                    .all(|m| m.cooking.values().all(|&v| v <= MAX_COOKING_MASTERY)),
            "invalid saved cooking state"
        );
        if let Some(presets) = &self.strategy_presets {
            for (index, preset) in presets.iter().enumerate() {
                resonance_content::menu_data::StrategyPreset::validate_parts(
                    preset.name.as_deref(),
                    &preset.members,
                )?;
                for member in &self.members {
                    ensure!(
                        preset.members.contains_key(&member.character),
                        "saved strategy preset {} lacks orders for {}",
                        index + 1,
                        member.character
                    );
                }
            }
        }
        ensure!(
            !self.members.is_empty()
                && self
                    .members
                    .iter()
                    .map(|m| &m.character)
                    .collect::<BTreeSet<_>>()
                    .len()
                    == self.members.len()
                && self.formation.len() <= MAX_FORMATION_SIZE
                && self
                    .field_leader
                    .as_ref()
                    .is_none_or(|key| self.formation.contains(key))
                && (self.field_leader.is_some() || self.formation.is_empty())
                && self.formation.iter().all(|key| self.member(key).is_some())
                && self.formation.iter().collect::<BTreeSet<_>>().len() == self.formation.len()
                && self.settings.battle_controls.iter().all(|v| *v <= 2)
                && self.gald <= MAX_GALD
                && self.grade_hundredths <= MAX_GRADE
                && self.unison_gauge <= MAX_UNISON_GAUGE,
            "invalid saved party"
        );
        for key in &self.figurines {
            data.catalogue::<resonance_content::figurine::Figurine>()?
                .get(key)?;
        }
        ensure!(
            self.figurine_reserved_flags
                .iter()
                .all(|id| (288..328).contains(id)),
            "invalid native figurine bank flag"
        );
        ensure!(
            self.encounter_modifier
                .as_ref()
                .is_none_or(|m| (1..=2).contains(&m.rate)
                    && (1..=EncounterModifier::DURATION).contains(&m.remaining)),
            "invalid saved encounter modifier"
        );
        for (key, count) in &self.items {
            let item = data
                .items
                .get(key)
                .ok_or_else(|| anyhow::anyhow!("missing saved item {key}"))?;
            ensure!(
                *count > 0 && *count <= self.item_limit(item),
                "invalid saved count {count} for {key}"
            );
        }
        ensure!(self.recent_items.len() <= 32, "too many recent items");
        if let Some(namespace) = &data.namespace {
            for key in &self.cooking.known {
                namespace
                    .catalogue::<resonance_content::cooking::Recipe>()?
                    .get(key)?;
            }
        }
        self.validate_dolls(data)?;
        for member in &self.members {
            let definition = data
                .characters
                .get(&member.character)
                .ok_or_else(|| anyhow::anyhow!("unknown saved character {}", member.character))?;
            for key in &member.techniques {
                ensure!(
                    definition.allowed_techniques.contains(key),
                    "invalid saved arte {key} for {}",
                    member.character
                );
            }
            ensure!(
                member.overlimit <= MAX_OVERLIMIT,
                "saved Over Limit percentage exceeds 100"
            );
            member.validate_loadout(data)?;
            let mut recorded = BTreeSet::new();
            let mut chords = BTreeSet::new();
            for binding in &member.arte_bindings {
                let key = &binding.technique;
                let caster = binding.caster.as_ref().unwrap_or(&member.character);
                let learned = match binding.chord.shortcut_slot() {
                    Some(0..4) => member.techniques.contains(key),
                    _ => self
                        .member(caster)
                        .is_some_and(|m| m.can_bind_arte(data, key)),
                };
                ensure!(
                    assignments::valid_shape(binding)
                        && learned
                        && (binding.chord.is_logical() || recorded.insert((caster, key)))
                        && binding
                            .chord
                            .stored_inputs()
                            .is_some_and(|inputs| chords.insert(inputs)),
                    "invalid saved arte assignment"
                );
            }
            let [max_hp, max_tp] = member.vitals_with_rules(data.rules.as_deref());
            ensure!(
                member.level > 0
                    && member
                        .strategy
                        .iter()
                        .zip(resonance_content::menu_data::STRATEGY_COUNTS)
                        .all(|(v, count)| usize::from(*v) < count)
                    && (-MAX_TECHNIQUE_BALANCE..=MAX_TECHNIQUE_BALANCE)
                        .contains(&member.technique_balance)
                    && member.level <= data.max_level()
                    && member.experience <= MAX_EXPERIENCE
                    && member.hp <= max_hp
                    && member.tp <= max_tp
                    && member
                        .base_stats
                        .iter()
                        .zip(BASE_STAT_LIMITS)
                        .all(|(stat, limit)| *stat <= limit)
                    && member.disabled_techniques.iter().all(|id| member.can_bind_arte(data,id))
                    // A saved choice can outlive its member's opener or its placement.
                    && member
                        .unison_arte
                        .as_ref()
                        .is_none_or(|id| member.techniques.contains(id))
                    && member
                        .technique_uses
                        .iter()
                        .all(|(_, count)| *count <= resonance_content::arte::MAX_USES),
                "invalid saved party member"
            );
        }
        Ok(())
    }

    pub fn new(data: &SessionData, settings: Settings) -> anyhow::Result<Self> {
        Ok(Self {
            new_game_plus: Default::default(),
            game_clears: 0,
            unison_gauge: 0,
            battles: BattleStatistics::default(),
            cooking: Cooking {
                known: data.initial.recipes.clone(),
                recipe: data.initial.recipes.first().cloned(),
                chef: data.initial.chef.clone(),
                full: false,
                last_success: false,
            },
            encounter_modifier: None,
            field_steps: 0,
            event_voiceover_override: None,
            use_second_opening: false,
            members: data
                .initial
                .members
                .iter()
                .map(|key| Member::new(data, key))
                .collect::<anyhow::Result<_>>()?,
            formation: data.initial.formation.clone(),
            battle_rules: Default::default(),
            monsters: BTreeMap::new(),
            figurines: BTreeSet::new(),
            inactive: Default::default(),
            figurine_reserved_flags: BTreeSet::new(),
            travel: Travel::default(),
            field_leader: Some(data.initial.leader.clone()),
            leader_locked: false,
            strategy_presets: None,
            viewed_skits: BTreeSet::new(),
            stored_dolls: BTreeMap::new(),
            items: data.initial.items.clone(),
            found_items: data.initial.items.keys().cloned().collect(),
            recent_items: Vec::new(),
            gald: data.initial.gald,
            grade_hundredths: 0,
            collectors_book_complete: false,
            monster_book_complete: false,
            figurine_book_complete: false,
            spent_gald: 0,
            settings,
        })
    }
    pub fn change_item(
        &mut self,
        data: &SessionData,
        id: &ItemKey,
        delta: i32,
    ) -> Result<bool, String> {
        let item = data.items.get(id).ok_or("unknown item")?;
        if delta > 0
            && self
                .members
                .iter()
                .any(|m| m.narikiri_doll.as_ref() == Some(id))
        {
            return Ok(false);
        }
        let limit = self.item_limit(item);
        let previous = self.items.get(id).copied().unwrap_or(0);
        if delta > 0 && previous == limit || delta <= 0 && previous == 0 {
            return Ok(false);
        }
        let count = i32::from(previous)
            .saturating_add(delta)
            .clamp(0, i32::from(limit)) as u8;
        if count == 0 {
            self.items.remove(id);
        } else {
            self.items.insert(id.clone(), count);
        }
        if delta > 0 {
            self.found_items.insert(id.clone());
            self.recent_items.retain(|old| old != id);
            self.recent_items.insert(0, id.clone());
            self.recent_items.truncate(32);
        }
        Ok(true)
    }
    pub fn unequip(
        &mut self,
        data: &SessionData,
        member: usize,
        slot: usize,
    ) -> Result<(), String> {
        self.equip_slot(data, member, slot, None)
            .map(|_| ())
            .map_err(|error| error.to_string())
    }
    pub fn equip(&mut self, data: &SessionData, member: usize, id: &ItemKey) -> Result<(), String> {
        let item = data.items.get(id).ok_or("unknown item")?;
        let character = self.members.get(member).ok_or("unknown party member")?;
        if self.items.get(id).copied().unwrap_or(0) == 0
            || !item.allowed_characters.contains(&character.character)
        {
            return Ok(());
        }
        let Some(slot) = item
            .equipment_kind
            .map(|kind| character.preferred_equipment_slot(kind))
        else {
            return Ok(());
        };
        self.equip_slot(data, member, slot, Some(id))
            .map(|_| ())
            .map_err(|error| error.to_string())
    }
    pub fn add_gald(&mut self, amount: i32) -> u32 {
        let previous = self.gald;
        self.gald = (i64::from(previous) + i64::from(amount)).clamp(0, i64::from(MAX_GALD)) as u32;
        self.spent_gald = self
            .spent_gald
            .saturating_add(previous.saturating_sub(self.gald));
        self.gald
    }
    pub fn heal(&mut self, mut random: impl FnMut() -> u32) {
        for member in &mut self.members {
            [member.hp, member.tp] = member.maximum_vitals();
            member.ailments = Default::default();
            member.queued_buffs.clear();
            member.luck = (random() % 100) as u8;
            member.overlimit = member.overlimit.saturating_sub(10);
        }
    }
    /// Minimal post-battle recovery used by original field scenes.
    pub fn revive_incapacitated(&mut self) {
        for member in &mut self.members {
            if member.hp == 0 || member.ailments.petrified {
                member.hp = 1;
                member.ailments.petrified = false;
            }
        }
        self.restore_field_leader();
    }

    /// Field hazards spare one HP and never revive knocked-out members.
    pub fn damage_hp_percent(&mut self, percent: u16) {
        self.adjust_vitals_percent([-(percent.min(100) as i16), 0]);
    }

    /// Signed percentages of maximum HP and TP; conditions are unchanged.
    pub fn adjust_vitals_percent(&mut self, percent: [i16; 2]) {
        for member in &mut self.members {
            let maximum = member.maximum_vitals();
            for (index, current) in [&mut member.hp, &mut member.tp].into_iter().enumerate() {
                if index == 0 && *current == 0 && percent[0] < 0 {
                    continue;
                }
                let delta = i32::from(maximum[index]) * i32::from(percent[index]) / 100;
                let minimum = i32::from(index == 0 && percent[0] < 0);
                *current =
                    (i32::from(*current) + delta).clamp(minimum, i32::from(maximum[index])) as u16;
            }
        }
    }
    pub fn raise_level(
        &mut self,
        data: &SessionData,
        index: usize,
        level: u8,
        title_growth: Option<[u8; 7]>,
        mut random: impl FnMut() -> u32,
    ) -> Result<(), String> {
        if level == 0 || level > data.max_level() {
            return Err("invalid target level".into());
        }
        let member = self.members.get_mut(index).ok_or("unknown party member")?;
        let definition = data
            .characters
            .get(&member.character)
            .ok_or("unknown character definition")?;
        while member.level < level {
            member.grow_level(definition, title_growth, &mut random);
            member.experience = data.experience[usize::from(member.level)];
        }
        member.hp = member.base_stats[0];
        member.tp = member.base_stats[1];
        member.acquire_level_techniques(definition, |_| Ok(true))?;
        Ok(())
    }

    /// Battle growth retains accumulated EXP and current HP/TP. The caller
    /// supplies the active/reserve technique gate from the prepared catalogue.
    pub fn gain_experience(
        &mut self,
        data: &SessionData,
        index: usize,
        amount: u32,
        title_growth: [u8; 7],
        can_learn: impl Fn(&ArteKey) -> Result<bool, String>,
        mut random: impl FnMut() -> u32,
    ) -> Result<ExperienceGain, String> {
        let member = self.members.get_mut(index).ok_or("unknown party member")?;
        let definition = data
            .characters
            .get(&member.character)
            .ok_or("unknown character definition")?;
        member.experience = member.experience.saturating_add(amount).min(MAX_EXPERIENCE);
        let mut learned = ExperienceGain::default();
        while member.level < data.max_level()
            && member.experience >= data.experience[usize::from(member.level) + 1]
        {
            member.grow_level(definition, Some(title_growth), &mut random);
            let techniques = member.acquire_level_techniques(definition, &can_learn)?;
            if let Some(technique) = techniques.last() {
                learned.notices.push(technique.clone());
            }
            learned.techniques.extend(techniques);
            member.clamp_vitals();
        }
        Ok(learned)
    }
}
