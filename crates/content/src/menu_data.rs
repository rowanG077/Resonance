//! Item and title descriptions and statistics shared by player menu pages.
use anyhow::{Context, Result, ensure};
use indexmap::IndexMap;
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet};
mod cooking;
pub mod crafting;
mod customize;
pub mod document;
mod ex_skills;
mod manual;
mod presentation;
mod rename;
mod status;
mod strategy;
mod synopsis;
mod text;
mod title_awards;
pub mod world_map;
pub use cooking::*;
pub use customize::*;
pub use ex_skills::*;
pub use manual::*;
pub use presentation::*;
pub use rename::*;
pub use status::*;
pub use strategy::{
    STRATEGY_COUNTS, STRATEGY_NAME_CHARACTERS, StrategyData, StrategyOption, StrategyPreset,
};
pub use synopsis::*;
pub use text::*;
pub use title_awards::*;
pub use world_map::*;

pub const MANUAL_PATH: &str = "game/menu/manual.jsonc";
pub const GRADE_SHOP_PATH: &str = "game/menu/grade-shop.jsonc";
pub const CRAFTING_PATH: &str = "game/menu/crafting.jsonc";
pub const WORLD_MAP_PATH: &str = "game/menu/world-map.jsonc";
pub const PRESENTATION_PATH: &str = "game/menu/presentation.jsonc";
pub const MONSTER_BOOK_PATH: &str = "game/menu/monster-book.jsonc";
pub const FIGURINES_PATH: &str = "game/menu/figurines.jsonc";
pub const SYNOPSIS_PATH: &str = "game/menu/synopsis.jsonc";
pub const CUSTOMIZE_PATH: &str = crate::options::PATH;
pub const RENAME_PATH: &str = "game/menu/rename.jsonc";

#[derive(
    Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, symphonia_script::AssetSchema,
)]
#[serde(rename_all = "snake_case")]
pub enum ItemView {
    CollectorsBook,
    MonsterList,
    FigurineBook,
    TrainingManual,
    SylvarantMap,
    TetheallaMap,
    NameEditor,
}

// Projected menu data uses numeric categories, while authored items use names.
mod menu_category {
    use serde::{Deserialize, Deserializer, Serializer};
    use symphonia_constants::ItemCategory;

    pub fn serialize<S: Serializer>(
        value: &ItemCategory,
        serializer: S,
    ) -> Result<S::Ok, S::Error> {
        serializer.serialize_u8(value.raw())
    }

    pub fn deserialize<'de, D: Deserializer<'de>>(
        deserializer: D,
    ) -> Result<ItemCategory, D::Error> {
        ItemCategory::try_from(u8::deserialize(deserializer)?).map_err(serde::de::Error::custom)
    }
}

impl Item {
    /// Preserve the original item scan within a category or a display-name
    /// tie. Added items follow in catalogue key order.
    pub fn sort_priority(&self) -> u64 {
        self.native_order.map_or(u64::MAX, u64::from)
    }

    /// Inventory tabs omit the unclassified entries.
    pub fn inventory_category(&self) -> Option<usize> {
        self.category
            .inventory_tab()
            .map(symphonia_constants::InventoryTab::index)
    }
}

/// The corresponding resource catalogues publish these entries in sorted key
/// order. Keep that order when loading serialized menu data as well, so every
/// transient UI handle agrees with the catalogue even after a mod adds entries.
pub type MenuItems = IndexMap<crate::items::Key, Item>;
pub type MenuTechniques = IndexMap<crate::arte::document::Key, Technique>;

fn catalogue_order<'de, D, K, V>(deserializer: D) -> Result<IndexMap<K, V>, D::Error>
where
    D: serde::Deserializer<'de>,
    K: Deserialize<'de> + Ord + std::hash::Hash,
    V: Deserialize<'de>,
{
    let mut entries = IndexMap::deserialize(deserializer)?;
    entries.sort_keys();
    Ok(entries)
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct MenuData {
    pub grade_shop: crate::grade::Shop,
    #[serde(default)]
    pub group_item_gate: Option<crate::characters::Key>,
    #[serde(default, deserialize_with = "catalogue_order")]
    pub items: MenuItems,
    #[serde(default)]
    pub titles: BTreeMap<crate::titles::Key, Title>,
    #[serde(default)]
    pub title_awards: TitleAwardRules,
    #[serde(default)]
    pub initial_names: BTreeMap<crate::characters::Key, String>,
    #[serde(default, deserialize_with = "catalogue_order")]
    pub techniques: MenuTechniques,
    #[serde(default)]
    pub unison_members: BTreeSet<crate::characters::Key>,
    /// An offensive arte can be a guard for just one of its owners.
    #[serde(default)]
    pub special_guards: BTreeMap<crate::characters::Key, crate::arte::document::Key>,
    #[serde(default)]
    pub strategy: StrategyData,
    #[serde(default)]
    pub cooking: CookingData,
    #[serde(default)]
    pub crafting: crafting::Data,
    #[serde(default)]
    pub status: StatusData,
    pub world_map: WorldMapData,
    #[serde(default)]
    pub ex_skills: ExSkillData,
    #[serde(default)]
    pub presentation: MenuPresentation,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct Technique {
    pub target: crate::arte::TechniqueTarget,
    pub tp: u8,
    #[serde(default)]
    pub spell: bool,
    pub unison_usable: bool,
    /// Authored technique category marker.
    pub rank: u8,
    pub element: u8,
    pub level: u16,
    /// 0: either route, 1: technical, 2: strike, 3: learned by an event.
    pub route: u8,
    pub prerequisite: Option<crate::arte::document::Key>,
    pub alternatives: Vec<crate::arte::document::Key>,
    #[serde(default)]
    pub elemental: bool,
    pub field_use: Option<TechniqueUse>,
}

#[derive(
    Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, symphonia_script::AssetSchema,
)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum TechniqueUse {
    Recover { hp: u8, party: bool },
    Cure { party: bool },
    Revive { hp: u8 },
}

impl TechniqueUse {
    pub fn targets_all(self) -> bool {
        matches!(
            self,
            Self::Recover { party: true, .. } | Self::Cure { party: true }
        )
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Item {
    #[serde(with = "menu_category")]
    pub category: symphonia_constants::ItemCategory,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub native_order: Option<u32>,
    #[serde(default)]
    pub field_usable: bool,
    /// Original item usage bit2, independent of the field-use effect.
    pub battle_usable: bool,
    #[serde(default)]
    pub view: Option<ItemView>,
    /// Slash, thrust, defense, intelligence, accuracy, evasion, luck.
    pub equipment_stats: [i16; 7],
    #[serde(default)]
    pub properties: EquipmentProperties,
    /// Base sale value; shop purchase prices apply the trade multiplier.
    pub price: u32,
    pub transforms_to: Option<crate::items::Key>,
    pub field_use: Option<ItemUse>,
    pub attention: Option<ItemAttention>,
    #[serde(default)]
    pub meal_recovery_excluded: bool,
    #[serde(default)]
    pub battle_use: Option<crate::items::BattlePolicy>,
    #[serde(default)]
    pub icon: Option<crate::items::Icon>,
    #[serde(default)]
    pub model: Option<crate::battle_model::document::EquipmentKey>,
}

#[derive(Debug, Clone, Copy, Serialize, Deserialize, symphonia_script::AssetSchema)]
#[serde(rename_all = "snake_case")]
pub enum ItemAttention {
    LowHp,
    LowTp,
    LowVitals,
    Knockout,
    /// A physical ailment curable by an ordinary remedy.
    Ailment,
    AllAilments,
    MagicalAilment,
}

#[derive(Debug, Clone, Copy, Serialize, Deserialize, symphonia_script::AssetSchema)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum ItemUse {
    Recover {
        hp: u8,
        tp: u8,
        party: bool,
    },
    Revive,
    Cure,
    /// Flat HP and TP use whole points. Other flat bonuses use tenths.
    Herb {
        stat: usize,
        amount: u16,
        percent: bool,
    },
    Transform,
    EncounterRate {
        rate: u8,
    },
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Title {
    pub character: crate::characters::Key,
    #[serde(default)]
    pub order: i32,
    /// Same order as the character's seven base growth statistics.
    pub growth: [u8; 7],
    /// Unlocks this variant in the costume selector when the title is owned.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub costume: Option<crate::costumes::Key>,
}

pub(crate) struct PreparedRules {
    pub menu: MenuData,
    pub inventory: BTreeMap<crate::items::Key, crate::session::ItemDefinition>,
    pub learning: BTreeMap<crate::characters::Key, Vec<crate::arte::document::Key>>,
}

impl MenuData {
    /// Admit optional labels independently while keeping gameplay records typed.
    pub fn load(files: &crate::prepared::Files) -> Result<Self> {
        Ok(Self::prepare_rules(files)?.menu)
    }

    pub(crate) fn prepare_rules(files: &crate::prepared::Files) -> Result<PreparedRules> {
        let mut items = crate::items::load(files)?;
        let techniques = crate::arte::document::load(files)?;
        for (key, item) in &mut items.menu {
            if let Some(form) = &mut item.properties.battle_form {
                ensure!(
                    item.category == symphonia_constants::ItemCategory::Doll,
                    "battle form requires a doll item: {key}"
                );
                let profile = files
                    .catalogue::<crate::battle_rules::Character>()?
                    .get(&form.profile)?;
                form.prepare(&techniques, profile)
                    .with_context(|| format!("invalid Narikiri Doll {key}"))?;
            }
        }
        let source = files.document::<document::Presentation>(PRESENTATION_PATH)?;
        let monster_labels = files.document_arc::<crate::monster::Labels>(MONSTER_BOOK_PATH)?;
        let world = files.document::<world_map::document::Document>(WORLD_MAP_PATH)?;
        let grade_shop = files
            .document::<crate::grade::Shop>(GRADE_SHOP_PATH)?
            .clone();
        let crafting = files
            .document::<crafting::document::Document>(CRAFTING_PATH)?
            .prepare(files)?;
        let world_map = world.prepare(files)?;
        let shop_names = world_map
            .shops
            .iter()
            .map(|(key, shop)| (key.clone(), shop.name.clone()))
            .collect();
        let mut presentation = MenuPresentation::prepare(
            source,
            &world.names,
            Some(shop_names),
            crate::monster::MonsterBook::from_labels(&monster_labels, files),
            files.diagnostics(),
        )?;
        // A combo conflict should name the same action as the keymap editor.
        let options = files
            .document::<crate::options::Document>(CUSTOMIZE_PATH)
            .ok();
        let actions = crate::input::StandardAction::ALL.map(|action| action.label_key());
        for key in actions.into_iter().chain(["keymap_back"]) {
            let label = options
                .and_then(|doc| doc.labels.get(key))
                .unwrap_or_else(|| &crate::options::engine().labels[key]);
            presentation.labels.insert(key.into(), label.clone());
        }
        let group_item_gate = files
            .document::<crate::session::PartyRules>(crate::session::PARTY_RULES)?
            .group_item_gate
            .clone();
        let strategy = files.document::<crate::strategy::Document>(crate::strategy::PATH)?;
        let strategy_rules = strategy.prepare(files.catalogue::<crate::characters::Entry>()?)?;
        presentation.strategy = Some(strategy.captions(files.diagnostics())?);
        presentation.labels.extend(
            crate::menu::decode_labels(
                strategy.labels.clone(),
                files.diagnostics(),
                "Strategy label",
            )?
            .into_iter()
            .map(|(key, value)| (format!("strategy_{key}"), value)),
        );
        let ex_skills = crate::ex_skills::prepare(files, &items.menu)?;
        presentation.ex_skills = crate::ex_skills::captions(files, files.diagnostics())?;
        let cooking = crate::cooking::prepare(files)?;
        presentation.cooking = crate::cooking::captions(files, files.diagnostics())?;
        let mut initial_names = BTreeMap::new();
        let mut special_guards = BTreeMap::new();
        let profiles = files.catalogue::<crate::battle_rules::Character>()?;
        for (key, entry) in files.catalogue::<crate::characters::Entry>()?.iter() {
            if entry.initial.is_some() {
                initial_names.insert(key.clone(), entry.name.clone());
            }
            if let Some(profile) = &entry.battle
                && let Some(guard) = &profiles.get(profile)?.special_guard
            {
                special_guards.insert(key.clone(), guard.arte.clone());
            }
        }
        presentation.names = crate::characters::full_names(files)?;
        if let Some(text) = &mut presentation.status {
            text.equipment_effects = items.description_text(files.diagnostics())?;
        }
        if let Some(text) = &mut presentation.items {
            text.items = items.entries.captions(files.diagnostics())?;
        }
        let titles = crate::titles::load(files)?;
        presentation.titles = Some(titles.entries.captions(files.diagnostics())?);
        presentation.techniques = Some(techniques.catalogue.entries.captions(files.diagnostics())?);
        let data = Self {
            grade_shop,
            group_item_gate,
            items: items.menu,
            titles: titles.rules,
            title_awards: titles.awards,
            initial_names,
            techniques: techniques.menu,
            unison_members: techniques.unison_members,
            special_guards,
            strategy: strategy_rules,
            cooking,
            crafting,
            status: items.status,
            world_map,
            ex_skills,
            presentation,
        };
        Ok(PreparedRules {
            menu: data,
            inventory: items.inventory,
            learning: techniques.catalogue.learning,
        })
    }

    pub fn can_assign_unison(
        &self,
        owner: &crate::characters::Key,
        arte: &crate::arte::document::Key,
    ) -> bool {
        self.unison_members.contains(owner)
            && self.special_guards.get(owner) != Some(arte)
            && self
                .techniques
                .get(arte)
                .is_some_and(|tech| tech.unison_usable)
    }

    /// UI zero is an empty selection; these handles never enter source or saves.
    pub fn item_ui_key(&self, handle: u16) -> Option<&crate::items::Key> {
        self.items.get_index(ui_index(handle)?).map(|(key, _)| key)
    }
    pub fn item_ui(&self, handle: u16) -> Option<&Item> {
        self.items
            .get_index(ui_index(handle)?)
            .map(|(_, item)| item)
    }
    pub fn item_ui_handle(&self, key: &crate::items::Key) -> Result<u16> {
        ui_handle(self.items.get_index_of(key).context("unknown item")?)
    }
    pub fn arte_ui_key(&self, handle: u16) -> Option<&crate::arte::document::Key> {
        self.techniques
            .get_index(ui_index(handle)?)
            .map(|(key, _)| key)
    }
    pub fn arte_ui_handle(&self, key: &crate::arte::document::Key) -> Result<u16> {
        ui_handle(self.techniques.get_index_of(key).context("unknown arte")?)
    }

    /// Complete cook-time validation, including pages a session may never open.
    pub fn validate(&self) -> Result<()> {
        self.grade_shop.validate()?;
        self.validate_gameplay()?;
        self.validate_presentation()?;
        for text in self.texts() {
            ensure!(
                text.len() <= 4096 && text.chars().all(|c| !c.is_control() || c == '\n'),
                "invalid menu text {text:?}"
            );
        }
        Ok(())
    }

    /// Shared inventory, character, technique and battle data. Optional page
    /// resources are validated when that page is selected.
    pub fn validate_gameplay(&self) -> Result<()> {
        ensure!(
            self.items.len() <= usize::from(u16::MAX)
                && self.techniques.len() <= usize::from(u16::MAX),
            "menu catalogue exceeds UI handle capacity"
        );
        ensure!(
            self.items.keys().is_sorted() && self.techniques.keys().is_sorted(),
            "menu entries must follow catalogue key order"
        );
        ensure!(!self.items.is_empty(), "empty item catalogue");
        ensure!(
            self.initial_names.values().all(|name| !name.is_empty()
                && name.len() <= 48
                && !name.chars().any(char::is_control)),
            "invalid initial character name"
        );
        for (key, item) in &self.items {
            ensure!(
                item.transforms_to
                    .as_ref()
                    .is_none_or(|key| self.items.contains_key(key)),
                "invalid item transformation: {key}"
            );
        }
        for (key, tech) in &self.techniques {
            ensure!(
                tech.rank <= 2
                    && tech.route <= 3
                    && tech.element <= 8
                    && tech
                        .prerequisite
                        .as_ref()
                        .is_none_or(|key| self.techniques.contains_key(key))
                    && tech
                        .alternatives
                        .iter()
                        .all(|key| self.techniques.contains_key(key)),
                "invalid technique {key}"
            );
        }
        self.strategy.validate_rules()?;
        self.cooking.validate(&self.items)?;
        self.crafting.validate(&self.items)?;
        self.ex_skills.validate_rules(&self.items)?;
        Ok(())
    }

    pub fn label(&self, key: &str) -> Result<&str> {
        presentation::required_label(&self.presentation.labels, key)
    }

    pub fn texts(&self) -> impl Iterator<Item = &str> {
        self.initial_names
            .values()
            .map(String::as_str)
            .chain(self.presentation.texts())
            .chain(
                self.world_map
                    .locations
                    .values()
                    .map(|location| location.name.as_str()),
            )
            .chain(self.crafting.texts())
    }
}

/// This is the only encoding for the legacy menu's explicit empty-selection protocol.
pub fn ui_handle(index: usize) -> Result<u16> {
    u16::try_from(index.checked_add(1).context("UI handle overflow")?)
        .context("catalogue exceeds UI handle capacity")
}
pub fn ui_index(handle: u16) -> Option<usize> {
    handle.checked_sub(1).map(usize::from)
}
