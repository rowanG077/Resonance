//! Session-owned party state. Rendering and event bytecode do not own inventory.
use anyhow::{Context, ensure};
pub use resonance_content::session::MAX_EXPERIENCE;
use resonance_content::{
    arte::MAX_USES,
    font::BitmapFont,
    input::ArteBinding,
    menu_data::{CustomizeSettings, MenuData, Title},
    session::{CharacterDefinition, NewGameDefaults},
};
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
use std::{borrow::Cow, sync::Arc};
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

// Unavailable equipment is parked during recovery and rejected in live state.
// Both paths consult the same character and slot rules, including dolls.
fn fits(data: &SessionData, owner: &CharacterKey, slot: usize, key: &ItemKey) -> bool {
    data.items
        .get(key)
        .is_some_and(|item| item.fits_slot(owner, slot))
}

fn owns_title(rules: &MenuData, owner: &CharacterKey, key: &TitleKey) -> bool {
    rules
        .titles
        .get(key)
        .is_some_and(|title| &title.character == owner)
}

fn player_name<'a>(name: &'a str, font: Option<&BitmapFont>) -> Cow<'a, str> {
    font.map_or_else(|| name.into(), |font| font.player_text(name))
}

// Keep the initial value next to each saved field, as in world_state!. A field
// without an initializer starts at Default, but is still required on load unless
// explicitly marked #[serde(default)]. Edited numeric fields opt into saturation.
macro_rules! party_record {
    (@initial) => { Default::default() };
    (@initial $value:expr) => { $value };
    (@cap $field:expr, "recovery::number", $max:expr) => { $field = $field.min($max) };
    (@cap $field:expr, "recovery::counts", $max:expr) => {
        for value in $field.values_mut() { *value = (*value).min($max); }
    };
    (@valid $field:expr, "recovery::number", $max:expr) => { $field <= $max };
    (@valid $field:expr, "recovery::counts", $max:expr) => { $field.values().all(|&n| n <= $max) };

    ($(#[$extra:meta])* $name:ident ($($arg:ident: $type:ty),*) {
        $($(#[$attr:meta])* $vis:vis $field:ident: $ty:ty
            $(= $value:expr)? $(=> $codec:tt $(<= $max:expr)?)?,)*
    }) => {
        #[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
        #[serde(deny_unknown_fields)]
        $(#[$extra])*
        pub struct $name {
            $($(#[$attr])* $(#[serde(deserialize_with = $codec)])? $vis $field: $ty,)*
        }
        impl $name {
            fn initial($($arg: $type),*) -> Self {
                Self { $($field: party_record!(@initial $($value)?),)* }
            }
            // Only cap at admission. Strict validation must still detect bad edits.
            fn cap_amounts(&mut self) {
                $($($(party_record!(@cap self.$field, $codec, $max);)?)?)*
            }
            fn amounts_valid(&self) -> bool {
                true $($($(&& party_record!(@valid self.$field, $codec, $max))?)?)*
            }
        }
    };
}
use party_record;

party_record! {
    Member(data: &SessionData, key: &CharacterKey, base: &CharacterDefinition,
           costume: CostumeKey, unison: Option<ArteKey>) {
        pub character: CharacterKey = key.clone(),
        #[serde(default, skip_serializing_if = "Option::is_none")]
        pub name: Option<String>,
        pub costume: CostumeKey = costume,
        /// Rules and owner identity are rebound on load, not duplicated in saves.
        #[serde(skip)]
        rules: Option<Arc<MenuData>> = data.rules.clone(),
        /// Events may temporarily equip a title that has not been learned.
        pub title: TitleKey = base.title.clone(),
        pub titles: BTreeSet<TitleKey> = base.titles.clone(),
        /// Negative favors technical arts; positive favors strike arts.
        pub technique_balance: i8 = base.technique_balance => "recovery::number",
        pub affinity: i32 = base.affinity,
        pub level: u8 = base.level => "recovery::number",
        pub experience: u32 = base.experience => "recovery::number" <= MAX_EXPERIENCE,
        pub base_stats: [u16; 7] = base.base_stats => "recovery::array",
        pub hp: u16 = base.base_stats[0] => "recovery::number",
        pub tp: u16 = base.base_stats[1] => "recovery::number",
        pub ailments: Ailments,
        pub queued_buffs: BTreeSet<StatBuff>,
        pub luck: u8 = base.luck => "recovery::number",
        pub overlimit: u8 = base.overlimit => "recovery::number",
        pub equipment: [Option<ItemKey>; 6] = base.equipment.clone(),
        #[serde(default, skip_serializing_if = "Option::is_none")]
        pub narikiri_doll: Option<ItemKey>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        pub doll_progress: Option<DollProgress>,
        pub techniques: BTreeSet<ArteKey> = base.techniques.clone(),
        pub unison_arte: Option<ArteKey> = unison,
        pub arte_bindings: Vec<ArteBinding> = assignments::initial_bindings(&base.shortcuts),
        #[serde(default, skip_serializing_if = "BTreeSet::is_empty")]
        pub disabled_techniques: BTreeSet<ArteKey>,
        #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
        pub technique_uses: BTreeMap<ArteKey, u16> => "recovery::counts" <= MAX_USES,
        /// Action, skill/magic policy, and starting position.
        pub strategy: [u8; 3],
        pub cooking: BTreeMap<RecipeKey, u8> = base.cooking.clone() => "recovery::counts",
        pub ex_skills: [Option<ExSkillKey>; 4] = base.ex_skills.clone(),
        pub ex_gems: [u8; 4] = base.ex_gems,
        #[serde(default, skip_serializing_if = "BTreeSet::is_empty")]
        pub compound_ex_skills: BTreeSet<ExSkillKey> = base.compound_ex_skills.clone(),
        /// Highlights for recently learned compound skills.
        #[serde(default, skip_serializing_if = "BTreeSet::is_empty")]
        pub recent_compound_ex_skills: BTreeSet<ExSkillKey> = base.recent_compound_ex_skills.clone(),
    }
}

impl Member {
    pub fn saved_name<'a, 'f>(
        &'a self,
        font: impl Into<Option<&'f BitmapFont>>,
    ) -> Option<Cow<'a, str>> {
        Some(player_name(self.name.as_deref()?, font.into()))
    }

    /// Only the saved override may come from a different language's keyboard.
    /// Keep authored defaults subject to the normal glyph checks.
    pub fn rendered_name<'a, 'f>(
        &'a self,
        data: &'a MenuData,
        font: impl Into<Option<&'f BitmapFont>>,
    ) -> anyhow::Result<Cow<'a, str>> {
        self.saved_name(font)
            .or_else(|| self.display_name(data).map(Into::into))
            .ok_or_else(|| anyhow::anyhow!("missing character name for {}", self.character))
    }

    pub fn display_name<'a>(&'a self, data: &'a MenuData) -> Option<&'a str> {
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
        let costume = starting_outfit.unwrap_or(&character.costume).clone();
        let unison = data.rules.as_ref().and_then(|rules| {
            character
                .allowed_techniques
                .iter()
                .find(|id| character.techniques.contains(id) && rules.can_assign_unison(key, id))
        });
        let member = Self::initial(data, key, character, costume, unison.cloned());
        member.validate_loadout(data, character)?;
        Ok(member)
    }

    fn definition<'a>(&self, data: &'a SessionData) -> anyhow::Result<&'a CharacterDefinition> {
        data.characters
            .get(&self.character)
            .with_context(|| format!("unknown saved character {}", self.character))
    }

    /// Check every active reference before stat tables are indexed.
    fn validate_loadout(
        &self,
        data: &SessionData,
        initial: &CharacterDefinition,
    ) -> anyhow::Result<()> {
        self.validate_ex(data.rules.as_ref().map(|rules| &rules.ex_skills))?;
        for (slot, key) in self.equipment.iter().enumerate() {
            let Some(key) = key else { continue };
            ensure!(
                fits(data, &self.character, slot, key)
                    && data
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
                    owns_title(rules, &self.character, key),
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
                && self.amounts_valid()
                && stats.all(|(&value, limit)| value <= limit)
                && self.disabled_techniques.iter().all(|id| self.can_bind_arte(data, id))
                // A saved choice can outlive its member's opener or its placement.
                && self.unison_arte.as_ref().is_none_or(|id| self.techniques.contains(id)),
            "invalid saved party member"
        );
        Ok(())
    }

    pub fn ordered_titles(&self, titles: &BTreeMap<TitleKey, Title>) -> Vec<&TitleKey> {
        let mut owned: Vec<_> = self.titles.iter().collect();
        owned.sort_by_key(|&key| (titles.get(key).map(|title| title.order), key));
        owned
    }

    pub fn costume_title(&self, titles: &BTreeMap<TitleKey, Title>) -> Option<TitleKey> {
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
    pub preferences: CustomizeSettings,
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
            preferences: CustomizeSettings {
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

party_record! {
    Party(start: &NewGameDefaults, members: Vec<Member>, settings: Settings) {
        /// Progress for unavailable content travels with the party, outside live gameplay.
        #[serde(default, skip_serializing_if = "recovery::Inactive::is_empty")]
        pub(crate) inactive: Arc<recovery::Inactive>,
        /// Saved Unison gauge; battle units are this value shifted left four.
        pub unison_gauge: u8 => "recovery::number" <= MAX_UNISON_GAUGE,
        pub battles: BattleStatistics,
        pub new_game_plus: new_game_plus::State,
        /// Completed playthroughs, queried by original field scripts.
        pub game_clears: u8 => "recovery::number",
        pub battle_rules: crate::battle::Rules,
        pub figurines: BTreeSet<resonance_content::figurine::Key>,
        pub figurine_reserved_flags: BTreeSet<u16>,
        pub monsters: BTreeMap<resonance_content::monster::Key, MonsterKnowledge>,
        pub travel: Travel,
        pub cooking: Cooking = Cooking {
            known: start.recipes.clone(),
            recipe: start.recipes.first().cloned(),
            chef: start.chef.clone(),
            full: false,
            last_success: false,
        },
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
        pub viewed_skits: BTreeSet<resonance_content::skit::document::Key>,
        pub members: Vec<Member> = members,
        pub formation: Vec<CharacterKey> = start.formation.clone(),
        pub field_leader: Option<CharacterKey> = Some(start.leader.clone()),
        pub leader_locked: bool,
        #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
        pub stored_dolls: BTreeMap<ItemKey, DollProgress>,
        pub items: BTreeMap<ItemKey, u8> = start.items.clone() => "recovery::counts",
        pub found_items: BTreeSet<ItemKey> = start.items.keys().cloned().collect(),
        pub recent_items: Vec<ItemKey>,
        pub gald: u32 = start.gald => "recovery::number" <= MAX_GALD,
        /// Grade is stored in hundredths; script purchases use whole Grade amounts.
        pub grade_hundredths: u32 => "recovery::number" <= MAX_GRADE,
        pub collectors_book_complete: bool,
        pub monster_book_complete: bool,
        pub figurine_book_complete: bool,
        pub spent_gald: u32 => "recovery::number",
        pub settings: Settings = settings,
    }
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
                && self.amounts_valid(),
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
        let start = &data.initial;
        let members = start
            .members
            .iter()
            .map(|key| Member::new(data, key))
            .collect::<anyhow::Result<_>>()?;
        Ok(Self::initial(start, members, settings))
    }

    fn item_count(&self, id: &ItemKey) -> u8 {
        self.items.get(id).copied().unwrap_or(0)
    }

    fn wears_doll(&self, id: &ItemKey) -> bool {
        self.members
            .iter()
            .any(|m| m.narikiri_doll.as_ref() == Some(id))
    }

    /// Cooking and crafting debit existing stacks without adding recent discoveries.
    fn consume(&mut self, id: &ItemKey, amount: u8) -> bool {
        let Some(count) = self.items.get_mut(id) else {
            return false;
        };
        *count -= amount;
        if *count == 0 {
            self.items.remove(id);
        }
        true
    }

    pub fn change_item(
        &mut self,
        data: &SessionData,
        id: &ItemKey,
        delta: i32,
    ) -> Result<bool, String> {
        let item = data.items.get(id).ok_or("unknown item")?;
        let previous = self.item_count(id);
        let limit = self.item_limit(item);
        if delta > 0 && (previous == limit || self.wears_doll(id)) || delta <= 0 && previous == 0 {
            return Ok(false);
        }
        let count = i32::from(previous)
            .saturating_add(delta)
            .clamp(0, i32::from(limit)) as u8;
        if delta <= 0 {
            self.consume(id, previous - count);
        } else {
            self.items.insert(id.clone(), count);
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
        let Some(kind) = item.equipment_kind else {
            return Ok(());
        };
        if self.item_count(id) == 0 || !item.allowed_characters.contains(&character.character) {
            return Ok(());
        }
        let slot = character.preferred_equipment_slot(kind);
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
    fn growing_member<'a>(
        &mut self,
        data: &'a SessionData,
        index: usize,
    ) -> Result<(&mut Member, &'a CharacterDefinition), String> {
        let member = self.members.get_mut(index).ok_or("unknown party member")?;
        let definition = data
            .characters
            .get(&member.character)
            .ok_or("unknown character definition")?;
        Ok((member, definition))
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
        let (member, definition) = self.growing_member(data, index)?;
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
        let (member, definition) = self.growing_member(data, index)?;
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
