//! Named titles: one owner for growth, costumes, captions and award parameters.
use crate::prelude::*;
use crate::{
    characters::{self, CharacterBound},
    menu_data,
};
use serde_json::Value;

pub type Key = crate::resources::Key<Entry>;

impl crate::characters::CharacterBound for Entry {
    const BINDINGS: &'static str = "bindings/titles.jsonc";
}

impl Key {
    /// The high byte is a zero-based roster index. The low byte selects the owner's title.
    pub fn from_native(library: &Library, number: u16) -> Result<Option<&Self>> {
        let Some(owner) = library.native_binding::<characters::Entry>(
            characters::Entry::FAMILY,
            u32::from(number >> 8) + 1,
        )?
        else {
            return Ok(None);
        };
        if !library.contains_key(Entry::BINDINGS) {
            return Ok(None);
        }
        // Binding ownership was checked against the selected catalogue when opening the library.
        Ok(owner
            .bindings::<Entry>(library)?
            .and_then(|b| b.find(u32::from(number & 255))))
    }

    pub fn native_id(&self, library: &Library) -> Result<u16> {
        let owner = &library.entry(self)?.character;
        let local = owner
            .bindings::<Entry>(library)?
            .context("character has no native title selectors")?
            .original(self)?;
        let character = library.original_asset(&owner.reference())?;
        ((1..=256).contains(&character) && local <= 255)
            .require("native title selector exceeds packed16 layout")?;
        Ok((((character - 1) << 8) | local) as u16)
    }
}

impl crate::resources::Resource for Entry {
    resource_paths!("title", "titles");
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

#[symphonia_script::asset(sparse(awards), omit_none, strict)]
pub struct Entry {
    pub character: crate::characters::Key,
    #[serde(default)]
    pub order: i32,
    /// Ranked battle awards compete for one slot per character. Lower values win.
    pub battle_priority: Option<i32>,
    /// Native units in statistic order, converted from points at admission.
    #[asset_schema(as = "BTreeMap<Statistic, f64>")]
    #[serde(
        default,
        with = "growth",
        skip_serializing_if = "crate::defaults::is_default"
    )]
    pub growth: [u8; 7],
    pub costume: Option<crate::costumes::Key>,
    pub awards: BTreeMap<String, Award>,
    #[serde(default, skip_serializing_if = "crate::menu::Caption::missing")]
    #[asset_schema(as = "Value")]
    pub text: crate::menu::Caption<menu_data::NamedText>,
}

asset_choices! {
    #[derive(PartialOrd, Ord)]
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
}
impl Statistic {
    /// Native fixed-point units per displayed stat point.
    pub fn scale(self) -> f64 {
        if matches!(self, Self::Hp | Self::Tp) {
            1.
        } else {
            10.
        }
    }
}

mod growth {
    use super::*;
    use serde::{Deserialize, Deserializer, Serializer, de::Error};

    pub fn serialize<S: Serializer>(growth: &[u8; 7], out: S) -> Result<S::Ok, S::Error> {
        out.collect_map(
            Statistic::ALL
                .into_iter()
                .zip(growth)
                .filter_map(|(stat, &n)| (n != 0).then(|| (stat, f64::from(n) / stat.scale()))),
        )
    }

    pub fn deserialize<'de, D: Deserializer<'de>>(input: D) -> Result<[u8; 7], D::Error> {
        let mut units = [0; 7];
        for (stat, points) in BTreeMap::<Statistic, f64>::deserialize(input)? {
            let value = points * stat.scale();
            if !(0. ..=255.).contains(&value) || (value - value.round()).abs() >= 1e-9 {
                return Err(D::Error::custom(format!(
                    "invalid title growth for {stat:?}: HP/TP use whole points, other stats use tenths"
                )));
            }
            units[stat as usize] = value.round() as u8;
        }
        Ok(units)
    }
}

pub(crate) fn awards(catalogue: &crate::resources::Catalogue<Entry>) -> menu_data::TitleAwardRules {
    let mut awards = Vec::new();
    for (title, entry) in catalogue.iter() {
        awards.extend(entry.awards.values().map(|award| menu_data::TitleAward {
            character: entry.character.clone(),
            title: title.clone(),
            priority: entry.battle_priority,
            award: award.clone(),
        }));
    }
    awards.sort_by_key(menu_data::TitleAward::notice_order);
    awards
}
