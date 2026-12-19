//! Prepared gameplay rules; every owned reference keeps its resource identity.
use crate::{arte::document as artes, characters, cooking, costumes, ex_skills, items, titles};
use anyhow::{Context, Result};
use serde::{Deserialize, Serialize};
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

#[derive(Debug, Clone, Serialize, Deserialize, symphonia_script::AssetSchema)]
#[serde(deny_unknown_fields)]
pub struct PartyRules {
    pub experience: Vec<u32>,
    pub initial: NewGameDefaults,
    #[serde(default)]
    pub group_item_gate: Option<characters::Key>,
}

#[derive(Debug, Clone, Serialize, Deserialize, symphonia_script::AssetSchema)]
#[serde(deny_unknown_fields)]
pub struct NewGameDefaults {
    pub start_field: crate::field::document::Key,
    pub start_position: [f32; 3],
    pub start_heading: f32,
    #[serde(default, skip_serializing_if = "Option::is_none")]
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

#[derive(Debug, Clone, Serialize, Deserialize, symphonia_script::AssetSchema)]
pub struct SessionData {
    #[serde(skip)]
    pub rules: Option<std::sync::Arc<crate::menu_data::MenuData>>,
    #[serde(skip)]
    pub namespace: Option<crate::library::Library>,
    pub items: BTreeMap<items::Key, ItemDefinition>,
    pub characters: BTreeMap<characters::Key, CharacterDefinition>,
    pub experience: Vec<u32>,
    pub initial: NewGameDefaults,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize, symphonia_script::AssetSchema)]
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

#[derive(Debug, Clone, Serialize, Deserialize, symphonia_script::AssetSchema)]
pub struct ItemDefinition {
    pub equipment_kind: Option<symphonia_constants::EquipmentClass>,
    pub allowed_characters: items::Characters,
    pub stack_limit: u8,
}
pub const DEFAULT_ITEM_STACK_LIMIT: u8 = 20;
pub const NARIKIRI_KIND: symphonia_constants::EquipmentClass =
    symphonia_constants::EquipmentClass::Narikiri;
/// The six original equipment indices are also used by event scripts.
pub const NARIKIRI_SLOT: usize = 6;

impl ItemDefinition {
    pub fn fits_slot(&self, character: &characters::Key, slot: usize) -> bool {
        (if slot == NARIKIRI_SLOT {
            self.equipment_kind == Some(NARIKIRI_KIND)
        } else {
            symphonia_constants::EquipmentSlot::ALL
                .get(slot)
                .is_some_and(|slot| self.equipment_kind == Some(slot.equipment_class()))
        }) && self.allowed_characters.contains(character)
    }
}
pub const fn item_stack_limit(category: symphonia_constants::ItemCategory) -> u8 {
    if matches!(category, symphonia_constants::ItemCategory::KeyItem) {
        1
    } else {
        DEFAULT_ITEM_STACK_LIMIT
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, symphonia_script::AssetSchema)]
pub struct CharacterDefinition {
    pub costume: costumes::Key,
    pub title: titles::Key,
    pub titles: BTreeSet<titles::Key>,
    #[serde(default)]
    pub cooking: BTreeMap<cooking::Key, u8>,
    pub ex_skills: [Option<ex_skills::Key>; 4],
    pub ex_gems: [u8; 4],
    pub compound_ex_skills: BTreeSet<ex_skills::Key>,
    pub recent_compound_ex_skills: BTreeSet<ex_skills::Key>,
    #[serde(default)]
    pub technique_balance: i8,
    pub affinity: i32,
    pub level: u8,
    pub experience: u32,
    pub base_stats: [u16; 7],
    pub luck: u8,
    pub overlimit: u8,
    pub equipment: [Option<items::Key>; 6],
    pub techniques: BTreeSet<artes::Key>,
    pub allowed_techniques: Vec<artes::Key>,
    pub shortcuts: [Option<artes::Key>; 4],
    pub growth: [StatGrowth; 7],
    pub level_techniques: BTreeMap<u8, Vec<artes::Key>>,
}
#[derive(Debug, Clone, Serialize, Deserialize, symphonia_script::AssetSchema)]
pub struct StatGrowth {
    pub base: u8,
    pub random: u8,
    pub title_bonus: u8,
}

impl SessionData {
    pub fn catalogue<T: crate::resources::Resource>(
        &self,
    ) -> Result<&crate::resources::Catalogue<T>> {
        self.namespace
            .as_ref()
            .context("session has no captured metadata namespace")?
            .catalogue()
    }
    pub fn document<T: serde::de::DeserializeOwned + Send + Sync + 'static>(
        &self,
        path: &str,
    ) -> Result<&T> {
        self.namespace
            .as_ref()
            .context("session has no captured metadata namespace")?
            .document(path)
    }
    pub fn validate_asset(
        &self,
        reference: &symphonia_script::authored::AssetReference,
    ) -> Result<()> {
        self.namespace
            .as_ref()
            .context("session has no captured metadata namespace")?
            .validate_asset(reference)
    }
    pub fn load(files: &crate::prepared::Files) -> Result<Self> {
        let configuration = files.document::<PartyRules>(PARTY_RULES)?;
        let prepared = crate::menu_data::MenuData::prepare_rules(files)?;
        Ok(Self {
            namespace: Some(
                files
                    .library()
                    .context("session needs a captured library")?
                    .clone(),
            ),
            items: prepared.inventory,
            characters: characters::prepare(files, &prepared.menu, prepared.learning)?,
            experience: configuration.experience.clone(),
            initial: configuration.initial.clone(),
            rules: Some(std::sync::Arc::new(prepared.menu)),
        })
    }
    /// The session has already prepared the gameplay rules. Resolve only the independent text.
    pub fn game_text(&self, diagnostics: &crate::diagnostics::Diagnostics) -> Result<GameText> {
        GameText::from_library(
            self.namespace
                .as_ref()
                .context("session has no captured metadata namespace")?,
            diagnostics,
        )
    }
    /// Thresholds are indexed by level. The original curve includes an extra
    /// sentinel after the last playable level.
    pub fn max_level(&self) -> u8 {
        self.experience.len().saturating_sub(1).min(250) as u8
    }
}

#[test]
fn menu_handles_survive_reordering_and_learning_uses_character_paths() -> Result<()> {
    use serde_json::json;
    let fixture = crate::library::tests::Fixture::new();
    fixture.menu()?;
    let owner = characters::Key::new("characters/lloyd")?;
    let learned = artes::Key::new("battle/artes/learned")?;
    fixture.publish(
        "base",
        "battle/artes/shared/action.jsonc",
        json!({
        "execution":{"kind":"martial","duration":1,"recovery":1,"events":[]}}),
    );
    fixture.publish(
        "base",
        &learned.entry_path(),
        json!({"action":"battle/artes/shared","rules":{"required_level":1}}),
    );
    fixture.publish(
        "base",
        "characters/lloyd/learning.jsonc",
        json!({(learned.as_str()):0}),
    );
    fixture.publish("base",&owner.entry_path(),json!({"name":"Lloyd","growth":{},"initial":{
        "costume":"costumes/lloyd/default","title":"titles/lloyd/default","stats":{"hp":1},"techniques":[learned]}}));
    let files = fixture.files(crate::diagnostics::Diagnostics::new(true))?;
    let session = SessionData::load(&files)?;
    // Serialized object member order must never change battle or menu selections.
    let catalogue = session.rules.as_deref().unwrap();
    let mut reversed = catalogue.clone();
    reversed.items.reverse();
    reversed.techniques.reverse();
    let menu: crate::menu_data::MenuData = serde_json::from_slice(&serde_json::to_vec(&reversed)?)?;
    for key in catalogue.items.keys() {
        let handle = catalogue.item_ui_handle(key)?;
        assert_eq!(menu.item_ui_key(handle), Some(key));
        assert_eq!(menu.item_ui_handle(key)?, handle);
    }
    for key in catalogue.techniques.keys() {
        let handle = catalogue.arte_ui_handle(key)?;
        assert_eq!(menu.arte_ui_key(handle), Some(key));
        assert_eq!(menu.arte_ui_handle(key)?, handle);
    }
    fixture.publish(
        "mod",
        "characters/another/learning.jsonc",
        json!({(learned.as_str()):0}),
    );
    let error = format!("{:#}", fixture.open(&["mod"]).unwrap_err());
    assert!(
        error.contains("missing character resource characters/another"),
        "{error}"
    );
    fixture.publish(
        "mod",
        "characters/another/character.jsonc",
        json!({"name":"Other"}),
    );
    fixture.open(&["mod"])?;
    Ok(())
}
