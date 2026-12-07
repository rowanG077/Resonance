//! Prepared gameplay rules; every owned reference keeps its resource identity.
use crate::{arte::document as artes, characters, cooking, items, titles};
use anyhow::{Context, Result};
use std::collections::{BTreeMap, BTreeSet};

pub const PARTY_RULES: &str = "game/party.jsonc";

/// Shared by new-game data, party mutations, save admission and recovery.
pub const MAX_FORMATION_SIZE: usize = 8;
pub const MAX_GALD: u32 = 99_999_999;
pub const MAX_EXPERIENCE: u32 = 9_999_999;
pub const MAX_OVERLIMIT: u8 = 100;
pub const MAX_TECHNIQUE_BALANCE: i8 = 100;
pub const MAX_COOKING_MASTERY: u8 = 8;
pub const BASE_STAT_LIMITS: [u16; 7] = [9999, 999, 32767, 32767, 32767, 32767, 32767];

#[symphonia_script::asset(strict)]
pub struct PartyRules {
    pub experience: Vec<u32>,
    pub initial: NewGameDefaults,
    #[serde(default)]
    pub group_item_gate: Option<characters::Key>,
}

#[symphonia_script::asset(omit_none, strict)]
pub struct NewGameDefaults {
    pub start_field: crate::field::document::Key,
    pub start_position: [f32; 3],
    pub start_heading: f32,
    pub start_idle: Option<crate::field::ServiceMotionBinding>,
    pub new_game_plus_field: crate::field::document::Key,
    pub members: Vec<characters::Key>,
    pub formation: Vec<characters::Key>,
    pub leader: characters::Key,
    pub chef: characters::Key,
    #[serde(default)]
    pub items: BTreeMap<items::Key, u8>,
    #[serde(default)]
    pub gald: u32,
    #[serde(default)]
    pub recipes: BTreeSet<cooking::Key>,
}

/// A playable session is prepared from one admitted namespace. Rules and the
/// library are runtime inputs, while saves contain the party's progress.
#[derive(Debug, Clone)]
pub struct SessionData {
    pub rules: std::sync::Arc<crate::menu_data::MenuData>,
    pub namespace: crate::library::Library,
    pub characters: BTreeMap<characters::Key, CharacterDefinition>,
    /// Eligibility is defined once per arte. Each owner keeps a separate ordered repertoire.
    pub automatic_levels: BTreeMap<artes::Key, u8>,
    pub experience: Vec<u32>,
    pub initial: NewGameDefaults,
}

#[symphonia_script::asset(Default)]
pub struct GameText {
    pub characters: BTreeMap<characters::Key, String>,
    pub items: BTreeMap<items::Key, String>,
    pub titles: BTreeMap<titles::Key, String>,
    pub techniques: BTreeMap<artes::Key, String>,
}
impl GameText {
    pub fn load(files: &crate::prepared::Files) -> Result<Self> {
        Self::from_library(
            files
                .library()
                .context("prepared content namespace is unavailable")?,
            files.diagnostics(),
        )
    }

    fn from_library(
        library: &crate::library::Library,
        diagnostics: &crate::diagnostics::Diagnostics,
    ) -> Result<Self> {
        Ok(Self {
            characters: library
                .catalogue::<characters::Entry>()?
                .iter()
                .map(|(key, entry)| (key.clone(), entry.name.clone()))
                .collect(),
            items: library.catalogue::<items::Entry>()?.names(diagnostics)?,
            titles: library.catalogue::<titles::Entry>()?.names(diagnostics)?,
            techniques: library.catalogue::<artes::Entry>()?.names(diagnostics)?,
        })
    }
}

pub const DEFAULT_ITEM_STACK_LIMIT: u8 = 20;
pub const NARIKIRI_KIND: symphonia_constants::EquipmentClass =
    symphonia_constants::EquipmentClass::Narikiri;
/// The six original equipment indices are also used by event scripts.
pub const NARIKIRI_SLOT: usize = 6;

impl items::Entry {
    pub fn equipment_kind(&self) -> Option<symphonia_constants::EquipmentClass> {
        if self.properties.battle_form.is_some() {
            Some(NARIKIRI_KIND)
        } else {
            self.category.equipment_kind()
        }
    }

    pub fn stack_limit(&self) -> u8 {
        self.stack_limit
            .unwrap_or_else(|| item_stack_limit(self.category))
    }

    pub fn fits_slot(&self, character: &characters::Key, slot: usize) -> bool {
        (if slot == NARIKIRI_SLOT {
            self.equipment_kind() == Some(NARIKIRI_KIND)
        } else {
            symphonia_constants::EquipmentSlot::ALL
                .get(slot)
                .is_some_and(|slot| self.equipment_kind() == Some(slot.equipment_class()))
        }) && self.characters.contains(character)
    }
}
pub const fn item_stack_limit(category: symphonia_constants::ItemCategory) -> u8 {
    if matches!(category, symphonia_constants::ItemCategory::KeyItem) {
        1
    } else {
        DEFAULT_ITEM_STACK_LIMIT
    }
}

/// Keep the admitted starting loadout intact. Only fixed-point statistics
/// and level acquisition require a separate gameplay representation.
#[derive(Debug, Clone)]
#[cfg_attr(test, derive(serde::Serialize))]
pub struct CharacterDefinition {
    pub initial: characters::Initial,
    pub base_stats: [u16; 7],
    pub growth: [StatGrowth; 7],
    pub allowed_techniques: Vec<artes::Key>,
}
#[derive(Debug, Clone, Copy, Default)]
#[cfg_attr(test, derive(serde::Serialize))]
pub struct StatGrowth {
    pub base: u8,
    pub random: u8,
    pub title_bonus: u8,
}

impl SessionData {
    pub fn catalogue<T: crate::resources::Resource>(
        &self,
    ) -> Result<&crate::resources::Catalogue<T>> {
        self.namespace.catalogue()
    }
    pub fn document<T: serde::de::DeserializeOwned + Send + Sync + 'static>(
        &self,
        path: &str,
    ) -> Result<&T> {
        self.namespace.document(path)
    }
    pub fn validate_asset(
        &self,
        reference: &symphonia_script::authored::AssetReference,
    ) -> Result<()> {
        self.namespace.validate_asset(reference)
    }
    pub fn load(files: &crate::prepared::Files) -> Result<Self> {
        let configuration = files.document::<PartyRules>(PARTY_RULES)?;
        let prepared = crate::menu_data::MenuData::prepare_rules(files)?;
        Ok(Self {
            namespace: files
                .library()
                .context("session needs a captured library")?
                .clone(),
            characters: characters::prepare(files, &prepared.menu, prepared.learning)?,
            automatic_levels: files
                .catalogue::<artes::Entry>()?
                .iter()
                .filter_map(|(key, arte)| {
                    let rule = &arte.rules.learning;
                    let level = arte.learning_level()?;
                    (rule.route.is_none() && rule.parent.is_none() && rule.prerequisites.is_empty())
                        .then(|| (key.clone(), level))
                })
                .collect(),
            experience: configuration.experience.clone(),
            initial: configuration.initial.clone(),
            rules: std::sync::Arc::new(prepared.menu),
        })
    }
    /// The session has already prepared the gameplay rules. Resolve only the independent text.
    pub fn game_text(&self, diagnostics: &crate::diagnostics::Diagnostics) -> Result<GameText> {
        GameText::from_library(&self.namespace, diagnostics)
    }
    /// Thresholds are indexed by level. The original curve includes an extra
    /// sentinel after the last playable level.
    pub fn max_level(&self) -> u8 {
        self.experience.len().saturating_sub(1).min(250) as u8
    }
}

#[test]
fn menu_handles_survive_reordering_and_learning_uses_character_paths() -> Result<()> {
    let fixture = crate::library::tests::Fixture::new();
    fixture.menu()?;
    let owner = characters::Key::new("characters/lloyd")?;
    let learned = artes::Key::new("battle/artes/learned")?;
    crate::check::install! { fixture, "base";
        "battle/artes/shared/action.jsonc" => json {"execution":{"kind":"martial","duration":1,"recovery":1,"events":[]}};
        &learned.entry_path() => json {"action":"battle/artes/shared","rules":{"required_level":1}};
        "characters/lloyd/learning.jsonc" => json {(learned.as_str()):0};
        &owner.entry_path() => json {"name":"Lloyd","growth":{},"initial":{
            "costume":"costumes/lloyd/default","title":"titles/lloyd/default","stats":{"hp":1},"techniques":[learned]}};
    }
    let files = fixture.files(crate::diagnostics::Diagnostics::new(true))?;
    let session = SessionData::load(&files)?;
    // Serialized object member order must never change battle or menu selections.
    let catalogue = session.rules.as_ref();
    let mut reversed = catalogue.clone();
    reversed.items.reverse();
    reversed.techniques.reverse();
    let menu = crate::check::round_trip(&reversed)?;
    for key in catalogue.items.keys() {
        let handle = catalogue.item_ui_handle(key)?;
        crate::observe!(menu.item_ui_key(handle) => Some(key), menu.item_ui_handle(key)? => handle);
    }
    for key in catalogue.techniques.keys() {
        let handle = catalogue.arte_ui_handle(key)?;
        crate::observe!(menu.arte_ui_key(handle) => Some(key), menu.arte_ui_handle(key)? => handle);
    }
    let missing = "missing character resource characters/another";
    fixture.publish(
        "mod",
        "characters/another/learning.jsonc",
        serde_json::json!({(learned.as_str()):0}),
    );
    fixture.rejects(&["mod"], &[missing]);
    fixture.admit(
        "mod",
        "characters/another/character.jsonc",
        serde_json::json!({"name":"Other"}),
    )?;
    Ok(())
}
