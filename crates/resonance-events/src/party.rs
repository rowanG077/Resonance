//! Session-owned party state. Rendering and event bytecode do not own inventory.
use anyhow::{Context, ensure};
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

    pub(crate) fn valid_name(name: &str) -> bool {
        (1..=12).contains(&name.chars().count()) && !name.chars().any(char::is_control)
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
        member.validate_loadout(data, character)?;
        Ok(member)
    }

    fn definition<'a>(
        &self,
        data: &'a SessionData,
    ) -> anyhow::Result<&'a resonance_content::session::CharacterDefinition> {
        data.characters
            .get(&self.character)
            .with_context(|| format!("unknown saved character {}", self.character))
    }

    /// Check every active reference before stat tables are indexed.
    fn validate_loadout(
        &self,
        data: &SessionData,
        initial: &resonance_content::session::CharacterDefinition,
    ) -> anyhow::Result<()> {
        self.validate_ex(data.rules.as_ref().map(|rules| &rules.ex_skills))?;
        for (slot, key) in self.equipment.iter().enumerate() {
            let Some(key) = key else { continue };
            let fits = data
                .items
                .get(key)
                .is_some_and(|item| item.fits_slot(&self.character, slot));
            ensure!(
                fits && data
                    .rules
                    .as_ref()
                    .is_none_or(|rules| rules.items.contains_key(key)),
                "invalid saved equipment {key} in slot {slot} for {}",
                self.character
            );
        }
        if let Some(rules) = &data.rules {
            for key in self.titles.iter().chain([&self.title]) {
                ensure!(
                    rules
                        .titles
                        .get(key)
                        .is_some_and(|title| title.character == self.character),
                    "invalid saved title {key} for {}",
                    self.character
                );
            }
        } else {
            ensure!(
                self.title == initial.title && self.titles.is_subset(&initial.titles),
                "saved titles require prepared rules"
            );
        }
        if let Some(namespace) = &data.namespace {
            let costume = namespace
                .catalogue::<resonance_content::costumes::Entry>()?
                .get(&self.costume)?;
            ensure!(
                costume.character == self.character,
                "costume belongs to another character"
            );
        } else {
            ensure!(
                self.costume == initial.costume,
                "saved costume requires captured metadata"
            );
        }
        Ok(())
    }

    /// Use the same equipment and EX calculations for save admission and strict checks.
    fn checked_vitals(&self, data: &SessionData) -> anyhow::Result<[u16; 2]> {
        self.validate_loadout(data, self.definition(data)?)?;
        Ok(self.vitals_with_rules(data.rules.as_deref()))
    }

    fn validate_progress(&self, data: &SessionData) -> anyhow::Result<()> {
        let definition = self.definition(data)?;
        for key in &self.techniques {
            ensure!(
                definition.allowed_techniques.contains(key),
                "invalid saved arte {key} for {}",
                self.character
            );
        }
        ensure!(
            self.overlimit <= MAX_OVERLIMIT,
            "saved Over Limit percentage exceeds 100"
        );
        let mut strategy = self
            .strategy
            .iter()
            .zip(resonance_content::menu_data::STRATEGY_COUNTS);
        let mut stats = self.base_stats.iter().zip(BASE_STAT_LIMITS);
        ensure!(
            (1..=data.max_level()).contains(&self.level)
                && strategy.all(|(&value, count)| usize::from(value) < count)
                && (-MAX_TECHNIQUE_BALANCE..=MAX_TECHNIQUE_BALANCE).contains(&self.technique_balance)
                && self.experience <= MAX_EXPERIENCE
                && stats.all(|(&value, limit)| value <= limit)
                && self.disabled_techniques.iter().all(|id| self.can_bind_arte(data, id))
                // A saved choice can outlive its member's opener or its placement.
                && self.unison_arte.as_ref().is_none_or(|id| self.techniques.contains(id))
                && self.technique_uses.values().all(|&count| count <= resonance_content::arte::MAX_USES),
            "invalid saved party member"
        );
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
pub(crate) mod tests;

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
        ensure!(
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

    fn index_of(&self, key: &CharacterKey) -> Option<usize> {
        self.members
            .iter()
            .position(|member| &member.character == key)
    }

    pub fn member_index(&self, character: &CharacterKey) -> Result<usize, String> {
        self.index_of(character)
            .ok_or_else(|| format!("party has no character {character}"))
    }

    pub fn member(&self, character: &CharacterKey) -> Option<&Member> {
        self.index_of(character).map(|i| &self.members[i])
    }

    pub(crate) fn active_members(&self) -> impl Iterator<Item = &Member> {
        self.formation.iter().filter_map(|key| self.member(key))
    }

    /// Initialize an admitted character only when explicitly acquired, retaining roster order.
    pub fn acquire_member(
        &mut self,
        data: &SessionData,
        key: &CharacterKey,
    ) -> Result<usize, String> {
        if let Some(index) = self.index_of(key) {
            return Ok(index);
        }
        let mut member = Member::new(data, key).map_err(|e| format!("{e:#}"))?;
        member.apply_starting_hp(&self.new_game_plus.benefits);
        if let Some(presets) = &mut self.strategy_presets {
            let rules = data.rules.as_ref().ok_or("strategy rules are missing")?;
            // Check every preset before editing any of them.
            let orders = rules
                .strategy
                .presets
                .each_ref()
                .map(|preset| preset.get(key).copied());
            let [Some(a), Some(b), Some(c)] = orders else {
                return Err("character strategy defaults are missing".into());
            };
            for (preset, orders) in presets.iter_mut().zip([a, b, c]) {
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

    pub(crate) fn can_lead(&self, key: &CharacterKey) -> bool {
        self.formation.contains(key) && self.member(key).is_some_and(Member::can_lead_field)
    }

    /// An absent or incapacitated leader yields to the first healthy member,
    /// even when the party's manual selection is locked.
    pub fn restore_field_leader(&mut self) -> Option<CharacterKey> {
        let current = self
            .field_leader
            .as_ref()
            .filter(|key| self.formation.contains(key));
        if !current.is_some_and(|key| self.member(key).is_some_and(Member::can_lead_field)) {
            let next = self
                .active_members()
                .find(|m| m.can_lead_field())
                .map(|m| &m.character)
                .or(current)
                .or_else(|| self.formation.first())
                .cloned();
            self.field_leader = next;
        }
        self.field_leader.clone()
    }

    pub fn validate(&self, data: &SessionData) -> anyhow::Result<()> {
        self.validate_state(data)?;
        for member in &self.members {
            let [hp, tp] = member.checked_vitals(data)?;
            ensure!(
                member.hp <= hp && member.tp <= tp,
                "invalid saved party member"
            );
        }
        Ok(())
    }

    // Recovery clamps vitals against the same checked maxima. Both paths
    // validate all remaining invariants here.
    fn validate_state(&self, data: &SessionData) -> anyhow::Result<()> {
        let roster: BTreeMap<_, _> = self.members.iter().map(|m| (&m.character, m)).collect();
        let mut names = self.members.iter().filter_map(|m| m.name.as_deref());
        ensure!(
            names.all(Member::valid_name),
            "invalid saved character name"
        );
        self.settings.preferences.validate()?;
        self.battles.validate()?;
        self.travel.validate()?;
        ensure!(
            self.game_clears <= MAX_GAME_CLEARS,
            "invalid saved game clear count"
        );
        if !self.monsters.is_empty() {
            let catalogue = data.catalogue::<resonance_content::monster::Monster>()?;
            for (key, knowledge) in &self.monsters {
                if let Ok(definition) = catalogue.get(key) {
                    ensure!(
                        usize::from(knowledge.variant) < definition.statistics.len(),
                        "invalid saved monster variant for {key}"
                    );
                }
            }
        }
        let cooking = &self.cooking;
        ensure!(
            roster.contains_key(&cooking.chef)
                && cooking
                    .recipe
                    .as_ref()
                    .is_none_or(|key| cooking.known.contains(key))
                && self
                    .members
                    .iter()
                    .flat_map(|m| m.cooking.values())
                    .all(|&v| v <= MAX_COOKING_MASTERY),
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
        let formation: BTreeSet<_> = self.formation.iter().collect();
        let leader = self
            .field_leader
            .as_ref()
            .map_or(formation.is_empty(), |key| formation.contains(key));
        ensure!(
            !roster.is_empty()
                && roster.len() == self.members.len()
                && self.formation.len() <= MAX_FORMATION_SIZE
                && leader
                && formation.iter().all(|&key| roster.contains_key(key))
                && formation.len() == self.formation.len()
                && self.settings.battle_controls.iter().all(|v| *v <= 2)
                && self.gald <= MAX_GALD
                && self.grade_hundredths <= MAX_GRADE
                && self.unison_gauge <= MAX_UNISON_GAUGE,
            "invalid saved party"
        );
        if !self.figurines.is_empty() {
            let figures = data.catalogue::<resonance_content::figurine::Figurine>()?;
            for key in &self.figurines {
                figures.get(key)?;
            }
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
                .with_context(|| format!("missing saved item {key}"))?;
            ensure!(
                *count > 0 && *count <= self.item_limit(item),
                "invalid saved count {count} for {key}"
            );
        }
        ensure!(self.recent_items.len() <= 32, "too many recent items");
        if let Some(namespace) = &data.namespace
            && !cooking.known.is_empty()
        {
            let recipes = namespace.catalogue::<resonance_content::cooking::Recipe>()?;
            for key in &cooking.known {
                recipes.get(key)?;
            }
        }
        self.validate_dolls(data)?;
        for member in &self.members {
            member.validate_progress(data)?;
            member.validate_bindings(data, &roster)?;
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
            member.recover();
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
