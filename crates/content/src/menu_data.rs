//! Item and title descriptions and statistics shared by player menu pages.
use crate::prelude::*;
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
pub use strategy::{STRATEGY_COUNTS, STRATEGY_NAME_CHARACTERS, StrategyData, StrategyPreset};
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

#[symphonia_script::asset(snake_case, Copy, PartialEq, Eq)]
pub enum ItemView {
    CollectorsBook,
    MonsterList,
    FigurineBook,
    TrainingManual,
    SylvarantMap,
    TetheallaMap,
    NameEditor,
}

pub use crate::items::{Action as ItemUse, Entry as Item};

impl Item {
    pub fn field_action(&self) -> Option<ItemUse> {
        self.field_usable.then_some(self.field_use).flatten()
    }

    /// Inventory tabs omit the unclassified entries.
    pub fn inventory_category(&self) -> Option<usize> {
        self.category
            .inventory_tab()
            .map(symphonia_constants::InventoryTab::index)
    }
}

/// Derived rules retain the handle order of their admitted resources.
pub type MenuItems = crate::resources::Catalogue<Item>;

/// A placement belongs to the actual arte or its elemental base. Its
/// recipe ingredient may be a third key when the placement is an alias.
pub type UnisonArtes = BTreeMap<
    crate::arte::document::Key,
    (crate::arte::document::Key, crate::battle_unison::Placement),
>;

#[derive(Debug, Clone, Default)]
pub struct MenuData {
    pub grade_shop: crate::grade::Shop,
    pub group_item_gate: Option<crate::characters::Key>,
    pub items: MenuItems,
    pub monsters: crate::monster::Records,
    pub item_order: BTreeMap<crate::items::Key, u32>,
    pub titles: crate::resources::Catalogue<crate::titles::Entry>,
    pub title_awards: TitleAwardRules,
    pub initial_names: BTreeMap<crate::characters::Key, String>,
    pub techniques: crate::resources::Catalogue<crate::arte::document::Entry>,
    /// Eligibility depends on the action and unison tables as well as the arte.
    pub unison_artes: UnisonArtes,
    pub unison_members: BTreeSet<crate::characters::Key>,
    /// An offensive arte can be a guard for just one of its owners.
    pub special_guards: BTreeMap<crate::characters::Key, crate::arte::document::Key>,
    pub strategy: StrategyData,
    pub cooking: CookingData,
    pub crafting: crafting::Data,
    pub status: StatusData,
    pub world_map: WorldMapData,
    pub ex_skills: ExSkillData,
    pub presentation: MenuPresentation,
}

#[symphonia_script::asset(kind, Copy, PartialEq, Eq)]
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

#[symphonia_script::asset(snake_case, Copy)]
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

impl Library {
    /// Playable packages require all menu pages. The library already admitted
    /// their values and bounded their encoded sizes. A partial library for a
    /// tool or editor need not provide the whole menu.
    pub fn check_menu(&self) -> Result<()> {
        for path in [
            MONSTER_BOOK_PATH,
            MANUAL_PATH,
            FIGURINES_PATH,
            SYNOPSIS_PATH,
            CUSTOMIZE_PATH,
            RENAME_PATH,
        ] {
            if !self.contains_key(path) {
                return Err(self.attribute(path, anyhow::anyhow!("missing required menu data")));
            }
        }
        Ok(())
    }
}

impl MenuData {
    /// Admit optional labels independently while keeping gameplay records typed.
    pub fn prepare(library: &Library, diagnostics: &Diagnostics) -> Result<Self> {
        let original = library.catalogue::<Item>()?;
        let mut items = original.clone();
        let status = library.catalogue::<crate::items::Description>()?.clone();
        let techniques = library.artes()?;
        let unison = library
            .document::<crate::battle_unison::Catalogue>(crate::battle_unison::PATH)
            .ok();
        let actions = library.catalogue::<crate::action::Definition>()?;
        let mut unison_artes = UnisonArtes::new();
        for (key, entry) in techniques.entries.iter() {
            let execution = &actions.get(&entry.action)?.execution;
            if let Some((ingredient, placement)) =
                unison.and_then(|u| u.eligible_ingredient(key, entry, execution))
            {
                unison_artes.insert(key.clone(), (ingredient.clone(), placement.clone()));
            }
        }
        // Only dolls acquire derived skills and a prepared unison track.
        for (key, item) in original.iter() {
            if item.properties.battle_form.is_some() {
                (item.stack_limit == Some(1))
                    .require_with(|| format!("Narikiri Dolls must be unique: {key}"))?;
                let form = items.get_mut(key)?.properties.battle_form.as_mut().unwrap();
                (item.category == symphonia_constants::ItemCategory::Doll)
                    .require_with(|| format!("battle form requires a doll item: {key}"))?;
                let profile = library
                    .catalogue::<crate::battle_rules::Character>()?
                    .get(&form.profile)?;
                std::sync::Arc::make_mut(form)
                    .prepare(&techniques.entries, &unison_artes, profile)
                    .with_context(|| format!("invalid Narikiri Doll {key}"))?;
            }
        }
        let source = library.document::<document::Presentation>(PRESENTATION_PATH)?;
        let monsters = library.catalogue::<crate::monster::Monster>()?.clone();
        let world = library.document::<world_map::document::Document>(WORLD_MAP_PATH)?;
        let grade_shop = library
            .document::<crate::grade::Shop>(GRADE_SHOP_PATH)?
            .clone();
        let crafting = library
            .document::<crafting::document::Document>(CRAFTING_PATH)?
            .prepare(library)?;
        let world_map = world.prepare(library)?;
        let mut presentation = MenuPresentation::prepare(
            source,
            &world.names,
            library.document_arc::<crate::monster::Labels>(MONSTER_BOOK_PATH),
            diagnostics,
        )?;
        // A combo conflict should name the same action as the keymap editor.
        let options = library
            .document::<crate::options::Document>(CUSTOMIZE_PATH)
            .ok();
        let actions = crate::input::StandardAction::ALL.map(|action| action.label_key());
        for key in actions.into_iter().chain(["keymap_back"]) {
            let label = options
                .and_then(|doc| doc.labels.get(key))
                .unwrap_or_else(|| &crate::options::engine().labels[key]);
            presentation.labels.insert(key.into(), label.clone());
        }
        let group_item_gate = library
            .document::<crate::session::PartyRules>(crate::session::PARTY_RULES)?
            .group_item_gate
            .clone();
        let strategy = library.document::<crate::strategy::Document>(crate::strategy::PATH)?;
        let strategy_rules = strategy.prepare(library.catalogue::<crate::characters::Entry>()?)?;
        presentation.strategy = Some(strategy.captions(diagnostics)?);
        presentation.labels.extend(
            crate::menu::decode_labels(strategy.labels.clone(), diagnostics, "Strategy label")?
                .into_iter()
                .map(|(key, value)| (format!("strategy_{key}"), value)),
        );
        let ex_skills = crate::ex_skills::prepare(library, &items)?;
        presentation.ex_skills = crate::ex_skills::captions(library, diagnostics)?;
        let cooking = crate::cooking::prepare(library)?;
        presentation.cooking = crate::cooking::captions(library, diagnostics)?;
        let mut initial_names = BTreeMap::new();
        let mut special_guards = BTreeMap::new();
        let profiles = library.catalogue::<crate::battle_rules::Character>()?;
        for (key, entry) in library.catalogue::<crate::characters::Entry>()?.iter() {
            if entry.initial.is_some() {
                initial_names.insert(key.clone(), entry.name.clone());
            }
            if let Some(profile) = &entry.battle
                && let Some(guard) = &profiles.get(profile)?.special_guard
            {
                special_guards.insert(key.clone(), guard.arte.clone());
            }
        }
        presentation.names = crate::characters::full_names(library, diagnostics)?;
        if presentation.status.is_some() {
            status.validate_descriptions(diagnostics)?;
        }
        if presentation.items.is_some() {
            items.validate_captions(library, diagnostics)?;
        }
        let titles = library.catalogue::<crate::titles::Entry>()?;
        titles.validate_captions(library, diagnostics)?;
        techniques.entries.validate_captions(library, diagnostics)?;
        Ok(Self {
            grade_shop,
            group_item_gate,
            items,
            monsters,
            item_order: library.native_priorities::<Item>("bindings/items.jsonc")?,
            titles: titles.clone(),
            title_awards: crate::titles::awards(titles),
            initial_names,
            techniques: techniques.entries.clone(),
            unison_artes,
            unison_members: unison
                .into_iter()
                .flat_map(|u| u.members.keys().cloned())
                .collect(),
            special_guards,
            strategy: strategy_rules,
            cooking,
            crafting,
            status,
            world_map,
            ex_skills,
            presentation,
        })
    }

    pub fn can_assign_unison(
        &self,
        owner: &crate::characters::Key,
        arte: &crate::arte::document::Key,
    ) -> bool {
        self.unison_members.contains(owner)
            && self.special_guards.get(owner) != Some(arte)
            && self.unison_artes.contains_key(arte)
    }

    /// An explicit priority wins over the first native binding. Unbound items
    /// sort last, retaining catalogue order for ties.
    pub fn item_priority(&self, key: &crate::items::Key) -> u64 {
        self.items[key]
            .native_order
            .or_else(|| self.item_order.get(key).copied())
            .map_or(u64::MAX, u64::from)
    }

    /// UI zero is an empty selection; these handles never enter source or saves.
    pub fn item_ui_key(&self, handle: u16) -> Option<&crate::items::Key> {
        self.items.key(ui_index(handle)?).ok()
    }
    pub fn item_ui(&self, handle: u16) -> Option<&Item> {
        self.items
            .entry(ui_index(handle)?)
            .ok()
            .map(|(_, item)| item)
    }
    pub fn item_ui_handle(&self, key: &crate::items::Key) -> Result<u16> {
        ui_handle(self.items.resolve(key)?)
    }
    pub fn arte_ui_key(&self, handle: u16) -> Option<&crate::arte::document::Key> {
        self.techniques.key(ui_index(handle)?).ok()
    }
    pub fn arte_ui_handle(&self, key: &crate::arte::document::Key) -> Result<u16> {
        ui_handle(self.techniques.resolve(key)?)
    }

    /// Check the entire catalogue, including pages a session may never open.
    pub fn validate(&self) -> Result<()> {
        self.grade_shop.validate()?;
        self.validate_gameplay()?;
        self.validate_presentation()?;
        for text in self.texts() {
            (text.len() <= 4096 && (text.chars().all(|c| !c.is_control() || c == '\n')))
                .require_with(|| format!("invalid menu text {text:?}"))?;
        }
        Ok(())
    }

    /// Shared inventory, character, technique and battle data. Optional page
    /// resources are validated when that page is selected.
    pub fn validate_gameplay(&self) -> Result<()> {
        (self.items.len() <= usize::from(u16::MAX)
            && self.techniques.len() <= usize::from(u16::MAX))
        .require("menu catalogue exceeds UI handle capacity")?;
        (!self.items.is_empty()).require("empty item catalogue")?;
        self.initial_names
            .values()
            .all(|name| !name.is_empty() && name.len() <= 48 && !name.chars().any(char::is_control))
            .require("invalid initial character name")?;
        for (key, item) in self.items.iter() {
            item.transforms_to
                .as_ref()
                .is_none_or(|key| self.items.contains_key(key))
                .require_with(|| format!("invalid item transformation: {key}"))?;
        }
        self.monsters.values().try_for_each(Resource::validate)?;
        self.techniques.learning_links()?;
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
            .chain(self.caption_texts())
            .chain(
                self.world_map
                    .locations
                    .values()
                    .map(|location| location.name.as_str()),
            )
            .chain(self.world_map.shops.values().map(|shop| shop.name.as_str()))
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
