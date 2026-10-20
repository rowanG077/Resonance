//! Prepared gameplay rules; every owned reference keeps its resource identity.
use crate::{arte::document as artes, characters, cooking, costumes, ex_skills, items, titles};
use anyhow::{Context, Result, ensure};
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
    pub version: u32,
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
impl ItemDefinition {
    pub fn fits_slot(&self, character: &characters::Key, slot: usize) -> bool {
        symphonia_constants::EquipmentSlot::ALL
            .get(slot)
            .is_some_and(|slot| self.equipment_kind == Some(slot.equipment_class()))
            && self.allowed_characters.contains(character)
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
        let data = Self {
            version: 1,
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
        };
        data.validate()?;
        Ok(data)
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
    pub fn validate(&self) -> Result<()> {
        ensure!(
            self.version == 1 && !self.characters.is_empty(),
            "invalid session rules"
        );
        ensure!(
            (2..=256).contains(&self.experience.len())
                && self
                    .experience
                    .last()
                    .is_some_and(|&exp| exp <= MAX_EXPERIENCE)
                && self.experience.windows(2).all(|pair| pair[0] <= pair[1]),
            "invalid experience curve"
        );
        let initial = &self.initial;
        ensure!(
            (1..=MAX_FORMATION_SIZE).contains(&initial.formation.len()),
            "new-game formation requires 1 to {MAX_FORMATION_SIZE} members"
        );
        ensure!(initial.gald <= MAX_GALD, "initial gald exceeds {MAX_GALD}");
        let members: BTreeSet<_> = initial.members.iter().collect();
        ensure!(
            members.len() == initial.members.len()
                && initial.formation.contains(&initial.leader)
                && initial.formation.iter().collect::<BTreeSet<_>>().len()
                    == initial.formation.len()
                && members.contains(&initial.chef)
                && initial.formation.iter().all(|key| members.contains(key))
                && initial
                    .members
                    .iter()
                    .all(|key| self.characters.contains_key(key)),
            "invalid new-game character reference"
        );
        ensure!(
            initial.start_position.iter().all(|value| value.is_finite())
                && initial.start_heading.is_finite(),
            "invalid initial field placement"
        );
        ensure!(
            initial.items.iter().all(|(key, count)| *count > 0
                && self
                    .items
                    .get(key)
                    .is_some_and(|item| *count <= item.stack_limit)),
            "invalid initial inventory"
        );
        for (key, item) in &self.items {
            ensure!(
                (1..=99).contains(&item.stack_limit),
                "invalid item definition {key}"
            );
        }
        for (key, character) in &self.characters {
            ensure!(
                character.level > 0
                    && character.overlimit <= MAX_OVERLIMIT
                    && usize::from(character.level) < self.experience.len()
                    && (-MAX_TECHNIQUE_BALANCE..=MAX_TECHNIQUE_BALANCE)
                        .contains(&character.technique_balance),
                "invalid initial level or balance for {key}"
            );
            ensure!(
                character.experience <= MAX_EXPERIENCE,
                "initial experience exceeds {MAX_EXPERIENCE} for {key}"
            );
            ensure!(
                character
                    .base_stats
                    .iter()
                    .zip(BASE_STAT_LIMITS)
                    .all(|(&stat, limit)| stat <= limit),
                "invalid initial statistics for {key}"
            );
            ensure!(
                character
                    .cooking
                    .values()
                    .all(|mastery| *mastery <= MAX_COOKING_MASTERY)
                    && character.ex_gems.iter().all(|level| *level <= 5)
                    && character
                        .ex_gems
                        .iter()
                        .zip(&character.ex_skills)
                        .all(|(level, skill)| *level != 0 || skill.is_none())
                    && character
                        .recent_compound_ex_skills
                        .is_subset(&character.compound_ex_skills),
                "invalid initial cooking or EX selections for {key}"
            );
            if character.ex_gems != [0; 4] || !character.compound_ex_skills.is_empty() {
                let rules = &self
                    .rules
                    .as_ref()
                    .context("initial EX skills require prepared rules")?
                    .ex_skills;
                let choices = rules
                    .characters
                    .get(key)
                    .context("missing initial character EX rules")?;
                ensure!(
                    character
                        .ex_skills
                        .iter()
                        .flatten()
                        .all(|skill| rules.skills.contains_key(skill))
                        && character
                            .compound_ex_skills
                            .iter()
                            .all(|skill| choices.compounds.contains_key(skill)),
                    "invalid initial EX skill reference for {key}"
                );
            }
            ensure!(
                character
                    .equipment
                    .iter()
                    .enumerate()
                    .all(|(slot, item)| item.as_ref().is_none_or(|item| self
                        .items
                        .get(item)
                        .is_some_and(|definition| definition.fits_slot(key, slot)))),
                "invalid initial equipment for {key}"
            );
            ensure!(
                character
                    .techniques
                    .iter()
                    .chain(character.level_techniques.values().flatten())
                    .all(|arte| character.allowed_techniques.contains(arte)),
                "initial arte outside learning catalogue for {key}"
            );
            for shortcut in character.shortcuts.iter().flatten() {
                ensure!(
                    character.techniques.contains(shortcut),
                    "initial shortcut to unlearned arte {shortcut} for {key}"
                );
            }
            ensure!(
                character
                    .level_techniques
                    .keys()
                    .all(|level| *level > 0 && usize::from(*level) < self.experience.len()),
                "invalid learning level for {key}"
            );
        }
        Ok(())
    }
}

#[test]
fn character_techniques_use_their_allowed_catalogue() -> Result<()> {
    use serde_json::json;
    let fixture = crate::library::tests::Fixture::new();
    fixture.menu()?;
    let owner = characters::Key::new("characters/lloyd")?;
    let learned = artes::Key::new("battle/artes/learned")?;
    let outside = artes::Key::new("battle/artes/outside-learning")?;
    fixture.publish(
        "base",
        "battle/artes/shared/action.jsonc",
        json!({
        "execution":{"kind":"martial","duration":1,"recovery":1,"events":[]}}),
    );
    for key in [&learned, &outside] {
        fixture.publish(
            "base",
            &key.entry_path(),
            json!({"action":"battle/artes/shared","rules":{"required_level":1}}),
        );
    }
    fixture.publish(
        "base",
        "characters/lloyd/learning.jsonc",
        json!({"learned":{"arte":learned,"order":0}}),
    );
    fixture.publish("base",&owner.entry_path(),json!({"name":"Lloyd","growth":{},"initial":{
        "costume":"costumes/lloyd/default","title":"titles/lloyd/default","stats":{"hp":1},"techniques":[learned]}}));
    let files = fixture.files(crate::diagnostics::Diagnostics::new(true))?;
    let mut session = SessionData::load(&files)?;
    session.validate()?;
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
    session
        .characters
        .get_mut(&owner)
        .unwrap()
        .techniques
        .insert(outside.clone());
    assert!(session.validate().is_err());
    session
        .characters
        .get_mut(&owner)
        .unwrap()
        .techniques
        .clear();
    session
        .characters
        .get_mut(&owner)
        .unwrap()
        .level_techniques
        .insert(1, vec![outside]);
    assert!(session.validate().is_err());
    fixture.publish(
        "mod",
        "characters/another/learning.jsonc",
        json!({"learned":{"arte":learned,"order":0}}),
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
