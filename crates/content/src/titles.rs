//! Named titles: one owner for growth, costumes, captions and award parameters.
use crate::{
    characters::{self, CharacterBound},
    library::Library,
    menu_data,
    resources::Resource,
};
use anyhow::{Context, Result, ensure};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::collections::BTreeMap;

pub type Key = crate::resources::Key<Entry>;

impl crate::characters::CharacterBound for Entry {
    const BINDINGS: &'static str = "bindings/titles.jsonc";
}

impl Key {
    /// The high byte is a zero-based roster index. The low byte selects the owner's title.
    pub fn from_native(library: &Library, number: u16) -> Result<Option<&Self>> {
        let Some(owner) =
            library.native_asset_if_bound(characters::Entry::FAMILY, u32::from(number >> 8) + 1)?
        else {
            return Ok(None);
        };
        if !library.contains_key(Entry::BINDINGS) {
            return Ok(None);
        }
        let owner = characters::Key::new(owner.key)?;
        // Binding ownership was checked against the selected catalogue when opening the library.
        Ok(owner
            .bindings::<Entry>(library)?
            .and_then(|b| b.find(u32::from(number & 255))))
    }

    pub fn native_id(&self, library: &Library) -> Result<u16> {
        let owner = &library.catalogue::<Entry>()?.get(self)?.character;
        let local = owner
            .bindings::<Entry>(library)?
            .context("character has no native title selectors")?
            .original(self)?;
        let character = library
            .original_asset(&library.asset_reference(characters::Entry::FAMILY, owner.as_str())?)?;
        ensure!(
            (1..=256).contains(&character) && local <= 255,
            "native title selector exceeds packed16 layout"
        );
        Ok((((character - 1) << 8) | local) as u16)
    }
}

impl crate::resources::Resource for Entry {
    const FAMILY: &'static str = "title";
    const ROOT: &'static str = "titles";
    const ENTRY: &'static str = "title.jsonc";
    fn validate(&self) -> Result<()> {
        self.growth()?;
        Ok(())
    }
    fn validate_links(&self, _owner: &Key, library: &crate::library::Library) -> Result<()> {
        if let Some(costume) = &self.costume {
            crate::resources::property(
                r#"$["costume"]"#,
                crate::characters::require_owner(library, &self.character, costume, |row| {
                    &row.character
                }),
            )?;
        }
        Ok(())
    }
}
mod awards;
pub use awards::*;
#[cfg(test)]
mod tests;

#[derive(Debug, Clone, Serialize, Deserialize, symphonia_script::AssetSchema)]
#[serde(deny_unknown_fields)]
pub struct Entry {
    pub character: crate::characters::Key,
    #[serde(default)]
    pub order: i32,
    /// Ranked battle awards compete for one slot per character. Lower values win.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub battle_priority: Option<i32>,
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub growth: BTreeMap<Statistic, f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub costume: Option<crate::costumes::Key>,
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub awards: BTreeMap<String, Award>,
    #[serde(default, skip_serializing_if = "Value::is_null")]
    pub text: Value,
}

#[derive(
    Debug,
    Clone,
    Copy,
    PartialEq,
    Eq,
    PartialOrd,
    Ord,
    Serialize,
    Deserialize,
    symphonia_script::AssetSchema,
)]
#[serde(rename_all = "snake_case")]
pub enum Statistic {
    Hp,
    Tp,
    Strength,
    Defense,
    Intelligence,
    Evasion,
    Accuracy,
}
impl Statistic {
    pub const ALL: [Self; 7] = [
        Self::Hp,
        Self::Tp,
        Self::Strength,
        Self::Defense,
        Self::Intelligence,
        Self::Evasion,
        Self::Accuracy,
    ];
    /// Native fixed-point units per displayed stat point.
    pub fn scale(self) -> f64 {
        if matches!(self, Self::Hp | Self::Tp) {
            1.
        } else {
            10.
        }
    }
}

impl Entry {
    fn growth(&self) -> Result<[u8; 7]> {
        let mut growth = [0; 7];
        for (i, stat) in Statistic::ALL.into_iter().enumerate() {
            let value = self.growth.get(&stat).copied().unwrap_or_default() * stat.scale();
            ensure!(
                value.is_finite()
                    && (0. ..=255.).contains(&value)
                    && (value - value.round()).abs() < 1e-9,
                "invalid title growth for {stat:?}: HP/TP use whole points, other stats use tenths"
            );
            growth[i] = value.round() as u8;
        }
        Ok(growth)
    }
}

impl crate::menu::Captioned for Entry {
    type Caption = menu_data::NamedText;
    const CAPTION_KIND: &'static str = "title";
    fn text(&self) -> &Value {
        &self.text
    }
}

pub struct Prepared {
    pub rules: BTreeMap<Key, menu_data::Title>,
    pub awards: menu_data::TitleAwardRules,
    pub(crate) entries: crate::resources::Catalogue<Entry>,
}
pub fn load(files: &crate::prepared::Files) -> Result<Prepared> {
    let catalogue = files.catalogue::<Entry>()?;
    let rules = catalogue
        .iter()
        .map(|(key, entry)| {
            Ok((
                key.clone(),
                menu_data::Title {
                    character: entry.character.clone(),
                    order: entry.order,
                    growth: entry.growth()?,
                    costume: entry.costume.clone(),
                },
            ))
        })
        .collect::<Result<_>>()?;
    let mut result = Prepared {
        rules,
        awards: Default::default(),
        entries: catalogue.clone(),
    };
    for (title, entry) in catalogue.iter() {
        if let Some(priority) = entry.battle_priority {
            result.awards.priorities.insert(title.clone(), priority);
        }
    }
    let mut awards: Vec<_> = catalogue
        .iter()
        .flat_map(|(title, entry)| {
            entry
                .awards
                .iter()
                .map(move |(key, award)| (title, entry, key, award))
        })
        .collect();
    awards.sort_by_key(|(title, _, key, award)| (award.order, *title, *key));
    for (key, entry, _, award) in awards {
        let owner = entry.character.clone();
        match &award.condition {
            Condition::Level { minimum } => result.awards.levels.push(menu_data::LevelTitleAward {
                character: owner,
                title: key.clone(),
                minimum: *minimum,
            }),
            Condition::Combo { minimum } => result.awards.combos.push(menu_data::ComboTitleAward {
                character: owner,
                title: key.clone(),
                minimum: *minimum,
            }),
            Condition::Battle {
                manual,
                at_entry,
                formation,
                check,
            } => result.awards.battle.push(menu_data::BattleTitleAward {
                character: owner,
                title: key.clone(),
                order: award.order,
                manual: *manual,
                at_entry: *at_entry,
                formation: formation.clone(),
                check: check.clone(),
            }),
            Condition::Equipment {
                check_leader,
                requirements,
            } => result
                .awards
                .equipment
                .push(menu_data::EquipmentTitleAward {
                    character: owner,
                    title: key.clone(),
                    order: award.order,
                    check_leader: *check_leader,
                    requirements: requirements.clone(),
                }),
        }
    }
    Ok(result)
}
