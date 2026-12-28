//! Character names and fresh-game defaults, independent of source storage layouts.
use crate::{
    menu_data,
    session::{CharacterDefinition, StatGrowth},
    titles::{Slot, Statistic},
};
use anyhow::{Context, Result, ensure};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::collections::BTreeMap;
mod initial;
pub use initial::*;
use symphonia_constants::PartyCharacterId;

/// Native portrait, HUD and victory tables follow this published roster order.
pub const NATIVE_PARTY_NAMES: &[&str] = &{
    let party = PartyCharacterId::ALL;
    let mut names = [""; PartyCharacterId::ALL.len()];
    let mut i = 0;
    while i < party.len() {
        names[i] = party[i].resource_name().unwrap();
        i += 1;
    }
    names
};

/// Optional status captions stay independent of required gameplay names.
pub fn full_names(files: &crate::prepared::Files) -> Result<Option<BTreeMap<Key, String>>> {
    files.diagnostics().attempt(
        "character full names",
        files
            .catalogue::<Entry>()?
            .iter()
            .filter(|(_, entry)| entry.initial.is_some())
            .map(|(key, entry)| {
                Ok((
                    key.clone(),
                    if entry.full_name.is_null() {
                        "{name}".into()
                    } else {
                        serde_json::from_value(entry.full_name.clone())?
                    },
                ))
            })
            .collect::<Result<_>>(),
    )
}

#[cfg(test)]
mod tests;

pub type Key = crate::resources::Key<Entry>;

/// Original selectors in these tables are local to one character.
pub trait CharacterBound: crate::resources::Resource {
    const BINDINGS: &'static str;
}

impl Key {
    pub fn bindings<'a, T: CharacterBound>(
        &self,
        library: &'a crate::library::Library,
    ) -> Result<Option<&'a crate::resources::NativeBindings<T>>> {
        Ok(library
            .document::<BTreeMap<Key, crate::resources::NativeBindings<T>>>(T::BINDINGS)?
            .get(self))
    }
}

/// Check the declared owner, without assuming that directory names or native
/// selectors identify the character. Point to both documents on a mismatch.
pub(crate) fn require_owner<T: crate::resources::Resource>(
    library: &crate::library::Library,
    owner: &Key,
    key: &crate::resources::Key<T>,
    character: fn(&T) -> &Key,
) -> Result<()> {
    let actual = character(library.catalogue::<T>()?.get(key)?);
    if actual != owner {
        return crate::resources::property(
            r#"$["character"]"#,
            Err(anyhow::anyhow!(
                "{} {key} belongs to {actual}, expected {owner}",
                T::FAMILY
            )),
        )
        .map_err(|error| library.attribute(&key.entry_path(), error));
    }
    Ok(())
}

pub(crate) fn validate_bindings<T: crate::resources::Resource>(
    bindings: &BTreeMap<Key, crate::resources::NativeBindings<T>>,
    validate: impl Fn(&Key, &crate::resources::Key<T>) -> Result<()>,
) -> Result<()> {
    for (owner, rows) in bindings {
        for (selector, key) in rows.iter() {
            if let Err(error) = validate(owner, key) {
                return crate::resources::property(
                    format!(r#"$[{:?}]["{selector}"]"#, owner.as_str()),
                    Err(error),
                );
            }
        }
    }
    Ok(())
}

fn validate_finishers(
    library: &crate::library::Library,
    owner: &Key,
    key: &crate::battle_rules::ProfileKey,
) -> Result<()> {
    use crate::{action, arte::document as arte, battle_rules};

    let profile = library.catalogue::<battle_rules::Character>()?.get(key)?;
    let sheet = crate::resources::Key::<Learning>::new(owner.as_str())?;
    let learning = library.catalogue::<Learning>()?.get(&sheet).ok();
    let artes = library.catalogue::<arte::Entry>()?;
    let actions = library.catalogue::<action::Definition>()?;
    for (index, rule) in profile.finishers.iter().enumerate() {
        for arte in rule.required_artes() {
            ensure!(
                learning.is_some_and(|list| list.contains_key(arte)),
                "{key} finishers[{index}] requires {arte} in {}",
                sheet.entry_path()
            );
            let action = &artes.get(arte)?.action;
            ensure!(
                !matches!(
                    actions.get(action)?.execution,
                    action::Execution::Unavailable
                ),
                "{key} finishers[{index}] for {owner} requires {arte}, but action {action} is unavailable"
            );
        }
    }
    Ok(())
}

impl crate::resources::Resource for Entry {
    const FAMILY: &'static str = "character";
    const ROOT: &'static str = "characters";
    const ENTRY: &'static str = "character.jsonc";
    fn validate_links(&self, owner: &Key, library: &crate::library::Library) -> Result<()> {
        if let Some(initial) = &self.initial {
            for title in std::iter::once(&initial.title).chain(&initial.titles) {
                if let Err(error) = require_owner(library, owner, title, |row| &row.character) {
                    let paths =
                        library.reference_properties(&owner.entry_path(), title, r#"$["initial"]"#);
                    return crate::resources::property(
                        paths.first().copied().unwrap_or("$"),
                        Err(error),
                    );
                }
            }
            crate::resources::property(
                r#"$["initial"]["costume"]"#,
                require_owner(library, owner, &initial.costume, |row| &row.character),
            )?;
            if let Some(key) = &self.battle {
                crate::resources::property(
                    r#"$["battle"]"#,
                    validate_finishers(library, owner, key),
                )?;
            }
        }
        if let Some(costume) = &self.title_carry_reset_costume {
            crate::resources::property(
                r#"$["title_carry_reset_costume"]"#,
                require_owner(library, owner, costume, |row| &row.character),
            )?;
        }
        if let Some(role) = self.native_role {
            ensure!(
                library.native_key::<Self>(role as u32)? == *owner,
                "native character role belongs to another owner"
            );
        }
        if let Some(slot) = self.native_actor_slot {
            ensure!(
                PartyCharacterId::try_from(slot).is_ok(),
                "invalid native party actor slot {slot}"
            );
            ensure!(
                library.native_key::<Self>(u32::try_from(slot)?)? == *owner,
                "native party actor slot {slot} belongs to another character"
            );
        }
        Ok(())
    }
}
pub type GrowthTable = BTreeMap<Statistic, Gain>;

pub type GrowthKey = crate::resources::Key<GrowthTable>;
impl crate::resources::Resource for GrowthTable {
    const FAMILY: &'static str = "growth";
    const ROOT: &'static str = "growth-profiles";
    const ENTRY: &'static str = "growth.jsonc";
}

pub type Learning = BTreeMap<crate::arte::document::Key, i32>;
impl crate::resources::Resource for Learning {
    const FAMILY: &'static str = "learning";
    const ROOT: &'static str = "characters";
    const ENTRY: &'static str = "learning.jsonc";
    fn validate_links(
        &self,
        sheet: &crate::resources::Key<Self>,
        library: &crate::library::Library,
    ) -> Result<()> {
        // A character may exist before it becomes playable.
        library
            .catalogue::<Entry>()?
            .get(&Key::new(sheet.as_str())?)?;
        Ok(())
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, symphonia_script::AssetSchema)]
#[serde(deny_unknown_fields)]
pub struct Entry {
    pub name: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub world: Option<crate::overworld::document::ModelKey>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub battle: Option<crate::battle_rules::ProfileKey>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub native_role: Option<crate::overworld::PartyCharacter>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub native_actor_slot: Option<i32>,
    /// Story outfit for a new run. The initial costume remains the base field and battle model.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub title_carry_reset_costume: Option<crate::costumes::Key>,
    /// Optional status-page format. The current saved name replaces {name}.
    #[serde(default, skip_serializing_if = "Value::is_null")]
    pub full_name: Value,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub initial: Option<Initial>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub growth: Option<Growth>,
    #[serde(default)]
    pub ex: Option<crate::ex_skills::Character>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, symphonia_script::AssetSchema)]
#[serde(untagged)]
pub enum Growth {
    Shared(GrowthKey),
    Inline(GrowthTable),
}

/// Inclusive gain, in stat points. A number is a fixed gain; a pair is min/max.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, symphonia_script::AssetSchema)]
#[serde(untagged)]
pub enum Gain {
    Fixed(f64),
    Range([f64; 2]),
}

impl Gain {
    /// Convert the fixed gain and the inclusive random addition into stat points.
    pub fn from_parts(stat: Statistic, base: u8, random: u8) -> Self {
        let maximum = f64::from(u16::from(base) + u16::from(random)) / stat.scale();
        let base = f64::from(base) / stat.scale();
        if random == 0 {
            Self::Fixed(base)
        } else {
            Self::Range([base, maximum])
        }
    }
    fn prepare(&self, stat: Statistic, title_bonus: u8) -> Result<StatGrowth> {
        let [base, maximum] = match *self {
            Self::Fixed(n) => [n, n],
            Self::Range(range) => range,
        };
        let base = units(stat, base, 255)?;
        let maximum = units(stat, maximum, 510)?;
        let random = maximum
            .checked_sub(base)
            .context("growth maximum is below minimum")?;
        Ok(StatGrowth {
            base: base as u8,
            random: u8::try_from(random).context("growth range exceeds 255 steps")?,
            title_bonus,
        })
    }
}

fn units(stat: Statistic, points: f64, maximum: u16) -> Result<u16> {
    let value = points * stat.scale();
    ensure!(
        value.is_finite()
            && (0. ..=f64::from(maximum)).contains(&value)
            && (value - value.round()).abs() < 1e-8,
        "invalid {stat:?} value: HP/TP use whole points, other stats use tenths"
    );
    Ok(value.round() as u16)
}

/// Prepare playable owners from the same admitted metadata namespace as menus.
pub(crate) fn prepare(
    files: &crate::prepared::Files,
    menus: &menu_data::MenuData,
    learning: BTreeMap<Key, Vec<crate::arte::document::Key>>,
) -> Result<BTreeMap<Key, CharacterDefinition>> {
    let mut prepared = BTreeMap::new();
    let characters = files.catalogue::<Entry>()?;
    let artes = files.catalogue::<crate::arte::document::Entry>()?;
    for (owner, allowed_techniques) in learning {
        let entry = characters.get(&owner)?;
        let initial = entry
            .initial
            .as_ref()
            .context("learning owner is not playable")?;
        let mut character = initial.prepare()?;
        let title = menus
            .titles
            .get(&initial.title)
            .with_context(|| format!("missing initial title {}", initial.title))?;
        let growth = match entry
            .growth
            .as_ref()
            .context("playable character needs growth")?
        {
            Growth::Inline(table) => table,
            Growth::Shared(key) => files.catalogue::<GrowthTable>()?.get(key)?,
        };
        character.growth = Statistic::ALL
            .into_iter()
            .enumerate()
            .map(|(index, stat)| {
                growth
                    .get(&stat)
                    .unwrap_or(&Gain::Fixed(0.))
                    .prepare(stat, title.growth[index])
            })
            .collect::<Result<Vec<_>>>()?
            .try_into()
            .unwrap();
        character.allowed_techniques = allowed_techniques;
        for key in &character.allowed_techniques {
            let arte = artes.get(key)?;
            if (1..=250).contains(&arte.rules.required_level)
                && arte.rules.learning.route.is_none()
                && !arte.menu.event_only
                && arte.rules.learning.parent.is_none()
                && arte.rules.learning.prerequisites.is_empty()
            {
                character
                    .level_techniques
                    .entry(arte.rules.required_level as u8)
                    .or_default()
                    .push(key.clone());
            }
        }
        prepared.insert(owner, character);
    }
    Ok(prepared)
}
