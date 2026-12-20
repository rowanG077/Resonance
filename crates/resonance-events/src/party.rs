//! Session-owned party state. Rendering and event bytecode do not own inventory.
use crate::prelude::*;
pub use resonance_content::session::MAX_EXPERIENCE;
use resonance_content::{
    arte::MAX_USES,
    font::BitmapFont,
    input::ArteBinding,
    menu_data::{CustomizeSettings, MenuData},
    resources::Catalogue,
    session::{CharacterDefinition, NewGameDefaults},
    titles::Entry as Title,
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
use std::borrow::Cow;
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
pub use dolls::Doll;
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
pub(crate) use items::EquipSource;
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
    data.rules
        .items
        .get(key)
        .is_ok_and(|item| item.fits_slot(owner, slot))
}

fn valid_formation(formation: &[CharacterKey]) -> bool {
    formation.len() <= MAX_FORMATION_SIZE
        && formation
            .iter()
            .enumerate()
            .all(|(i, key)| !formation[..i].contains(key))
}

fn owns_title(rules: &MenuData, owner: &CharacterKey, key: &TitleKey) -> bool {
    rules
        .titles
        .get(key)
        .is_ok_and(|title| &title.character == owner)
}

fn player_name<'a>(name: &'a str, font: Option<&BitmapFont>) -> Cow<'a, str> {
    font.map_or_else(|| name.into(), |font| font.player_text(name))
}

/// Detach only the part of a checkpoint being edited. Changing one member
/// copies the roster of handles and that member, leaving the other members,
/// books and inventory shared. Saves contain the ordinary values.
#[derive(Debug, Clone, PartialEq, Default, serde::Serialize, serde::Deserialize)]
#[serde(transparent)]
pub struct Shared<T>(Arc<T>);

fn share<T>(value: T) -> Shared<T> {
    Shared(Arc::new(value))
}

impl<T> std::ops::Deref for Shared<T> {
    type Target = T;
    fn deref(&self) -> &T {
        &self.0
    }
}

impl<T: Clone> std::ops::DerefMut for Shared<T> {
    fn deref_mut(&mut self) -> &mut T {
        Arc::make_mut(&mut self.0)
    }
}

impl<T, V: From<[T; N]>, const N: usize> From<[T; N]> for Shared<V> {
    fn from(values: [T; N]) -> Self {
        share(V::from(values))
    }
}

impl<T, V: FromIterator<T>> FromIterator<T> for Shared<V> {
    fn from_iter<I: IntoIterator<Item = T>>(iter: I) -> Self {
        share(V::from_iter(iter))
    }
}

impl<'a, T> IntoIterator for &'a Shared<T>
where
    &'a T: IntoIterator,
{
    type Item = <&'a T as IntoIterator>::Item;
    type IntoIter = <&'a T as IntoIterator>::IntoIter;
    fn into_iter(self) -> Self::IntoIter {
        self.0.as_ref().into_iter()
    }
}

impl<'a, T: Clone> IntoIterator for &'a mut Shared<T>
where
    &'a mut T: IntoIterator,
{
    type Item = <&'a mut T as IntoIterator>::Item;
    type IntoIter = <&'a mut T as IntoIterator>::IntoIter;
    fn into_iter(self) -> Self::IntoIter {
        Arc::make_mut(&mut self.0).into_iter()
    }
}

// Keep the initial value next to each saved field, as in scene_state!. A field
// without an initializer starts at Default, but is still required on load unless
// explicitly marked #[serde(default)]. Edited numeric fields opt into saturation.
macro_rules! party_record {
    (@cap $field:expr, "recovery::number", $max:expr) => { $field = $field.min($max) };
    (@cap $field:expr, "recovery::counts", $max:expr) => {
        for value in $field.values_mut() { *value = (*value).min($max); }
    };
    (@cap $field:expr, "recovery::array", $max:expr) => {
        for (value, limit) in $field.iter_mut().zip($max) { *value = (*value).min(limit); }
    };
    (@valid $field:expr, "recovery::array", $max:expr) => {
        $field.iter().zip($max).all(|(&value, limit)| value <= limit)
    };
    (@valid $field:expr, "recovery::number", $max:expr) => { $field <= $max };
    (@valid $field:expr, "recovery::counts", $max:expr) => { $field.values().all(|&n| n <= $max) };

    ($(#[$extra:meta])* $name:ident $(($($arg:ident: $type:ty),*))? {
        $($(#[$attr:meta])* $vis:vis $field:ident: $ty:ty
            $(= $value:expr)? $(=> $codec:tt $(<= $max:expr)?)?,)*
    }) => {
        scene_state! {
            #[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
            #[serde(deny_unknown_fields)]
            $(#[$extra])*
            pub struct $name {
                $($(#[$attr])* $(#[serde(deserialize_with = $codec)])?
                    $vis $field: $ty $(= $value)?,)*
            }
            $(fn initial($($arg: $type),*) -> Self;)?
        }
        impl $name {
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
    /// A permanent character and an equipped doll each keep one independent loadout.
    #[derive(Default, PartialEq, Eq)]
    Training(base: &resonance_content::characters::Initial, unison: Option<ArteKey>) {
        pub techniques: BTreeSet<ArteKey> = base.techniques.iter().cloned().collect(),
        pub unison_arte: Option<ArteKey> = unison,
        pub arte_bindings: Vec<ArteBinding> = assignments::initial_bindings(&base.shortcuts()),
        /// Negative favors technical arts; positive favors strike arts.
        pub technique_balance: i8 = base.technique_balance => "recovery::number",
        #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
        pub technique_uses: BTreeMap<ArteKey, u16> => "recovery::counts" <= MAX_USES,
        pub ex_skills: [Option<ExSkillKey>; 4] = base.gem_slots().map(|g| g.and_then(|g| g.skill.clone())),
        pub ex_gems: [u8; 4] = base.gem_slots().map(|g| g.map_or(0, |g| g.level)),
        #[serde(default, skip_serializing_if = "BTreeSet::is_empty")]
        pub compound_ex_skills: BTreeSet<ExSkillKey> = base.compound_ex_skills.iter().cloned().collect(),
        /// Highlights for recently learned compound skills.
        #[serde(default, skip_serializing_if = "BTreeSet::is_empty")]
        pub recent_compound_ex_skills: BTreeSet<ExSkillKey> = base.recent_compound_ex_skills.iter().cloned().collect(),
    }
}

impl Training {
    fn clamp_progress(&mut self) {
        self.cap_amounts();
        self.technique_balance = self
            .technique_balance
            .clamp(-MAX_TECHNIQUE_BALANCE, MAX_TECHNIQUE_BALANCE);
    }
}

/// An independently editable member of a saved or live party.
pub type Member = Shared<MemberData>;

party_record! {
    MemberData(data: &SessionData, key: &CharacterKey,
               base: &resonance_content::characters::Initial, stats: [u16; 7],
               costume: CostumeKey, unison: Option<ArteKey>) {
        pub character: CharacterKey = key.clone(),
        #[serde(default, skip_serializing_if = "Option::is_none")]
        pub name: Option<String>,
        pub costume: CostumeKey = costume,
        /// Rules and owner identity are rebound on load, not duplicated in saves.
        #[serde(skip)]
        rules: Option<Arc<MenuData>> = Some(data.rules.clone()),
        /// Events may temporarily equip a title that has not been learned.
        pub title: TitleKey = base.title.clone(),
        pub titles: BTreeSet<TitleKey> = base.titles.clone(),
        pub affinity: i32 = base.affinity,
        pub level: u8 = base.level => "recovery::number",
        pub experience: u32 = base.experience => "recovery::number" <= MAX_EXPERIENCE,
        pub base_stats: [u16; 7] = stats => "recovery::array" <= BASE_STAT_LIMITS,
        pub hp: u16 = stats[0] => "recovery::number",
        pub tp: u16 = stats[1] => "recovery::number",
        pub ailments: Ailments,
        pub queued_buffs: BTreeSet<StatBuff>,
        pub luck: u8 = base.luck => "recovery::number",
        pub overlimit: u8 = base.overlimit => "recovery::number",
        pub equipment: [Option<ItemKey>; 6] = base.equipment(),
        #[serde(default, skip_serializing_if = "Option::is_none")]
        pub doll: Option<Box<Doll>>,
        pub training: Training = Training::initial(base, unison),
        #[serde(default, skip_serializing_if = "BTreeSet::is_empty")]
        pub disabled_techniques: BTreeSet<ArteKey>,
        /// Action, skill/magic policy, and starting position.
        pub strategy: [u8; 3],
        pub cooking: BTreeMap<RecipeKey, u8> = base.cooking.clone() => "recovery::counts",
    }
}

impl Member {
    pub fn active_training(&self) -> &Training {
        self.doll.as_ref().map_or(&self.training, |d| &d.training)
    }

    pub fn active_training_mut(&mut self) -> &mut Training {
        let MemberData { doll, training, .. } = &mut **self;
        doll.as_mut().map_or(training, |d| &mut d.training)
    }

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
        let initial = &character.initial;
        let costume = data
            .catalogue()?
            .get(key)?
            .title_carry_reset_costume
            .as_ref()
            .unwrap_or(&initial.costume);
        let unison = character
            .allowed_techniques
            .iter()
            .find(|id| initial.techniques.contains(id) && data.rules.can_assign_unison(key, id));
        let member = share(MemberData::initial(
            data,
            key,
            initial,
            character.base_stats,
            costume.clone(),
            unison.cloned(),
        ));
        member.validate_loadout(data)?;
        Ok(member)
    }

    fn definition<'a>(&self, data: &'a SessionData) -> anyhow::Result<&'a CharacterDefinition> {
        data.characters
            .get(&self.character)
            .with_context(|| format!("unknown saved character {}", self.character))
    }

    /// Check every active reference before stat tables are indexed.
    fn validate_loadout(&self, data: &SessionData) -> anyhow::Result<()> {
        self.validate_ex(&data.rules.ex_skills)?;
        for (slot, key) in self.equipment.iter().enumerate() {
            let Some(key) = key else { continue };
            fits(data, &self.character, slot, key).require_with(|| {
                format!(
                    "invalid saved equipment {key} in slot {slot} for {}",
                    self.character
                )
            })?;
        }
        for key in self.titles.iter().chain([&self.title]) {
            owns_title(&data.rules, &self.character, key)
                .require_with(|| format!("invalid saved title {key} for {}", self.character))?;
        }
        let costume = data.catalogue()?.get(&self.costume)?;
        (costume.character == self.character).require("costume belongs to another character")
    }

    /// Use the same equipment and EX calculations for save admission and strict checks.
    fn checked_vitals(&self, data: &SessionData) -> anyhow::Result<[u16; 2]> {
        self.definition(data)?;
        self.validate_loadout(data)?;
        Ok(self.vitals_with_rules(Some(&data.rules)))
    }

    fn validate_progress(&self, data: &SessionData) -> anyhow::Result<()> {
        let definition = self.definition(data)?;
        let training = &self.training;
        for key in &training.techniques {
            definition
                .allowed_techniques
                .contains(key)
                .require_with(|| format!("invalid saved arte {key} for {}", self.character))?;
        }
        (self.overlimit <= MAX_OVERLIMIT).require("saved Over Limit percentage exceeds 100")?;
        let mut strategy = self
            .strategy
            .iter()
            .zip(resonance_content::menu_data::STRATEGY_COUNTS);
        ((1..=data.max_level()).contains(&self.level)
                && strategy.all(|(&value, count)| usize::from(value) < count)
                && (-MAX_TECHNIQUE_BALANCE..=MAX_TECHNIQUE_BALANCE).contains(&training.technique_balance)
                && self.amounts_valid() && training.amounts_valid()
                && self.disabled_techniques.iter().all(|id| training.can_bind_arte(data, id))
                // A saved choice can outlive its member's opener or its placement.
                && training.unison_arte.as_ref().is_none_or(|id| training.techniques.contains(id))).require("invalid saved party member")
    }

    pub fn ordered_titles(&self, titles: &Catalogue<Title>) -> Vec<&TitleKey> {
        let mut owned: Vec<_> = self.titles.iter().collect();
        owned.sort_by_key(|&key| (titles.get(key).ok().map(|title| title.order), key));
        owned
    }

    pub fn costume_title(&self, titles: &Catalogue<Title>) -> Option<TitleKey> {
        self.ordered_titles(titles)
            .into_iter()
            .find(|key| {
                titles
                    .get(*key)
                    .is_ok_and(|title| title.costume.as_ref() == Some(&self.costume))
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
pub(crate) use crate::scene::fixture;

#[cfg(test)]
pub(crate) mod tests;

scene_state! {
    #[derive(Debug, Clone, serde::Deserialize)]
    #[serde(from = "SavedSettings")]
    pub struct Settings {
        pub preferences: CustomizeSettings,
        /// Manual 0, semi-auto 1, auto 2; one entry per battle controller.
        pub battle_controls: [u8; 4] = DEFAULT_CONTROLS,
    }
}
const DEFAULT_CONTROLS: [u8; 4] = [1, 2, 2, 2];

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

fn item_counts<'de, D: serde::Deserializer<'de>>(
    data: D,
) -> std::result::Result<Shared<BTreeMap<ItemKey, u8>>, D::Error> {
    recovery::counts(data).map(share)
}

/// Checkpoints, menu rollback and predicted frames share progress until an edit.
pub type Party = Shared<PartyData>;

party_record! {
    PartyData(start: &NewGameDefaults, members: Vec<Member>, settings: Settings) {
        /// Movement phase survives field transitions and resets on load.
        #[serde(skip)]
        pub(crate) field_steps: u16,
        /// The ending temporarily enables event voices across several fields.
        /// Config writes always use the player's original preference.
        #[serde(skip)]
        pub(crate) event_voiceover_override: Option<bool>,
        /// Steam starts on movie 13, then replays alternate from movie zero.
        #[serde(skip)]
        pub(crate) use_second_opening: bool,
        /// Progress for unavailable content travels with the party, outside live gameplay.
        #[serde(default, skip_serializing_if = "recovery::Inactive::is_empty")]
        pub(crate) inactive: Shared<recovery::Inactive>,
        /// Saved Unison gauge; battle units are this value shifted left four.
        pub unison_gauge: u8 => "recovery::number" <= MAX_UNISON_GAUGE,
        pub battles: Shared<BattleStatistics>,
        pub new_game_plus: new_game_plus::State,
        /// Completed playthroughs, queried by original field scripts.
        pub game_clears: u8 => "recovery::number",
        pub battle_rules: crate::battle::Rules,
        pub figurines: Shared<BTreeSet<resonance_content::figurine::Key>>,
        pub figurine_reserved_flags: BTreeSet<u16>,
        pub monsters: Shared<BTreeMap<resonance_content::monster::Key, MonsterKnowledge>>,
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
        pub viewed_skits: Shared<BTreeSet<resonance_content::skit::document::Key>>,
        pub members: Shared<Vec<Member>> = share(members),
        pub formation: Vec<CharacterKey> = start.formation.clone(),
        pub field_leader: Option<CharacterKey> = Some(start.leader.clone()),
        pub leader_locked: bool,
        #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
        pub stored_dolls: Shared<BTreeMap<ItemKey, Training>>,
        pub items: Shared<BTreeMap<ItemKey, u8>> = share(start.items.clone()) => "item_counts",
        pub found_items: Shared<BTreeSet<ItemKey>> = start.items.keys().cloned().collect(),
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
    pub fn new(data: &SessionData, settings: Settings) -> anyhow::Result<Self> {
        let start = &data.initial;
        let members = start
            .members
            .iter()
            .map(|key| Member::new(data, key))
            .collect::<anyhow::Result<_>>()?;
        Ok(share(PartyData::initial(start, members, settings)))
    }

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
}

impl PartyData {
    fn validate_battle_flags(flags: u16) -> anyhow::Result<()> {
        (flags & !crate::battle::Rules::SUPPORTED_MODIFIERS == 0)
            .require_with(|| format!("unsupported saved battle flags {flags:#06x}"))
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
            // Check every preset before editing any of them.
            let orders = data
                .rules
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
        if !current
            .and_then(|key| self.member(key))
            .is_some_and(Member::can_lead_field)
        {
            let next = self
                .active_members()
                .find(|m| m.can_lead_field())
                .map(|m| &m.character);
            self.field_leader = next.or(current).or_else(|| self.formation.first()).cloned();
        }
        self.field_leader.clone()
    }

    pub fn validate(&self, data: &SessionData) -> anyhow::Result<()> {
        self.validate_state(data)?;
        for member in &self.members {
            let [hp, tp] = member.checked_vitals(data)?;
            (member.hp <= hp && member.tp <= tp).require("invalid saved party member")?;
        }
        Ok(())
    }

    // Recovery clamps vitals against the same checked maxima. Both paths
    // validate all remaining invariants here.
    fn validate_state(&self, data: &SessionData) -> anyhow::Result<()> {
        let roster: BTreeMap<_, _> = self.members.iter().map(|m| (&m.character, m)).collect();
        let mut names = self.members.iter().filter_map(|m| m.name.as_deref());
        names
            .all(Member::valid_name)
            .require("invalid saved character name")?;
        self.settings.preferences.validate()?;
        self.battles.validate()?;
        self.travel.validate()?;
        (self.game_clears <= MAX_GAME_CLEARS).require("invalid saved game clear count")?;
        if !self.monsters.is_empty() {
            let catalogue = data.catalogue::<resonance_content::monster::Monster>()?;
            for (key, knowledge) in &self.monsters {
                if let Ok(definition) = catalogue.get(key) {
                    (usize::from(knowledge.variant) < definition.statistics.len())
                        .require_with(|| format!("invalid saved monster variant for {key}"))?;
                }
            }
        }
        let cooking = &self.cooking;
        (roster.contains_key(&cooking.chef)
            && cooking
                .recipe
                .as_ref()
                .is_none_or(|key| cooking.known.contains(key))
            && self
                .members
                .iter()
                .flat_map(|m| m.cooking.values())
                .all(|&v| v <= MAX_COOKING_MASTERY))
        .require("invalid saved cooking state")?;
        if let Some(presets) = &self.strategy_presets {
            for (index, preset) in presets.iter().enumerate() {
                resonance_content::menu_data::StrategyPreset::validate_parts(
                    preset.name.as_deref(),
                    &preset.members,
                )?;
                for member in &self.members {
                    preset
                        .members
                        .contains_key(&member.character)
                        .require_with(|| {
                            format!(
                                "saved strategy preset {} lacks orders for {}",
                                index + 1,
                                member.character
                            )
                        })?;
                }
            }
        }
        let formation = &self.formation;
        let leader = self
            .field_leader
            .as_ref()
            .map_or(formation.is_empty(), |key| formation.contains(key));
        (!roster.is_empty()
            && roster.len() == self.members.len()
            && valid_formation(formation)
            && leader
            && formation.iter().all(|key| roster.contains_key(key))
            && self.settings.battle_controls.iter().all(|v| *v <= 2)
            && self.amounts_valid())
        .require("invalid saved party")?;
        if !self.figurines.is_empty() {
            let figures = data.catalogue::<resonance_content::figurine::Figurine>()?;
            for key in &self.figurines {
                figures.get(key)?;
            }
        }
        self.figurine_reserved_flags
            .iter()
            .all(|id| (288..328).contains(id))
            .require("invalid native figurine bank flag")?;
        self.encounter_modifier
            .as_ref()
            .is_none_or(|m| {
                (1..=2).contains(&m.rate)
                    && (1..=EncounterModifier::DURATION).contains(&m.remaining)
            })
            .require("invalid saved encounter modifier")?;
        for (key, count) in &self.items {
            let item = data
                .rules
                .items
                .get(key)
                .with_context(|| format!("missing saved item {key}"))?;
            (*count > 0 && *count <= self.item_limit(item))
                .require_with(|| format!("invalid saved count {count} for {key}"))?;
        }
        (self.recent_items.len() <= 32).require("too many recent items")?;
        if !cooking.known.is_empty() {
            let recipes = data.catalogue::<resonance_content::cooking::Recipe>()?;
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

    pub fn add_gald(&mut self, amount: i32) -> u32 {
        let previous = self.gald;
        self.gald = previous.saturating_add_signed(amount).min(MAX_GALD);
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
            let member = &mut **member;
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
        member.acquire_level_techniques(data, |_| Ok(true))?;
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
            let techniques = member.acquire_level_techniques(data, &can_learn)?;
            if let Some(technique) = techniques.last() {
                learned.notices.push(technique.clone());
            }
            learned.techniques.extend(techniques);
            member.clamp_vitals();
        }
        Ok(learned)
    }
}
