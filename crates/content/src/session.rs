//! Prepared gameplay rules; every owned reference keeps its resource identity.
use crate::prelude::*;
use crate::{arte::document as artes, characters, cooking, items};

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

impl PartyRules {
    pub(crate) fn validate(&self) -> Result<()> {
        (self.experience.len() >= 2).require("experience needs a threshold for level 1")?;
        for (level, [previous, next]) in self.experience.array_windows::<2>().enumerate() {
            (next >= previous).require_with(|| {
                format!(
                    "experience decreases from {previous} at level {level} to {next} at level {}",
                    level + 1
                )
            })?;
        }
        Ok(())
    }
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
    pub experience: Vec<u32>,
    pub initial: NewGameDefaults,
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
    pub allowed_techniques: std::sync::Arc<Vec<artes::Key>>,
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
        Self::prepare(files.namespace()?, files.diagnostics())
    }

    /// Save recovery can load the same rules as a playable scene before
    /// scripts, models or sound have been selected.
    pub fn prepare(library: &Library, diagnostics: &Diagnostics) -> Result<Self> {
        let configuration = library.document::<PartyRules>(PARTY_RULES)?;
        let rules = crate::menu_data::MenuData::prepare(library, diagnostics)?;
        Ok(Self {
            namespace: library.clone(),
            characters: characters::prepare(library, &rules)?,
            experience: configuration.experience.clone(),
            initial: configuration.initial.clone(),
            rules: Arc::new(rules),
        })
    }
    /// Thresholds are indexed by level. The original curve includes an extra
    /// sentinel after the last playable level.
    pub fn max_level(&self) -> u8 {
        self.experience.len().saturating_sub(1).min(250) as u8
    }
}

#[test]
fn menu_handles_match_catalogues_and_learning_uses_character_paths() -> Result<()> {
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
    let session = SessionData::prepare(&fixture.open(&[])?, &Diagnostics::new(true))?;
    let menu = &session.rules;
    for (index, key) in session.catalogue::<items::Entry>()?.keys().enumerate() {
        let handle = crate::menu_data::ui_handle(index)?;
        crate::observe!(menu.item_ui_key(handle) => Some(key), menu.item_ui_handle(key)? => handle);
    }
    for (index, key) in session.catalogue::<artes::Entry>()?.keys().enumerate() {
        let handle = crate::menu_data::ui_handle(index)?;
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
