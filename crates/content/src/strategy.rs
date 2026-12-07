//! Strategy choices, formation lanes and editable preset defaults.
use crate::{characters, diagnostics::Diagnostics, menu_data as runtime, resources::Catalogue};
use anyhow::{Context, Result, ensure};
use serde_json::Value;
use std::collections::BTreeMap;

mod choices;
pub(crate) use choices::valid_choices;
pub use choices::{PositionStrategy, ResolvedChoices, STRATEGY_COUNTS, TechniqueStrategy};

pub const PATH: &str = "game/strategy.jsonc";

#[symphonia_script::asset(strict)]
pub struct Document {
    /// Action, skill/magic and position. Index zero selects the member default.
    pub groups: [Vec<Choice>; 3],
    pub presets: [Preset; 3],
    pub positions: [Lane; PositionStrategy::ALL.len()],
    pub default_position: Lane,
    #[serde(default)]
    pub default_positions: BTreeMap<characters::Key, Lane>,
    #[serde(default)]
    pub group_labels: Value,
    #[serde(default)]
    pub keyboard: Value,
    #[serde(default)]
    pub keys: Value,
    #[serde(default)]
    pub labels: Value,
}

asset_choices! {
    #[serde(rename_all = "snake_case")]
    pub enum Lane {
        Front,
        Middle,
        Rear,
    }
}
impl Lane {
    pub fn from_index(index: u8) -> Result<Self> {
        Self::ALL
            .get(usize::from(index))
            .copied()
            .with_context(|| format!("invalid strategy lane {index}"))
    }
}

#[symphonia_script::asset(strict)]
pub struct Choice {
    #[serde(default)]
    pub text: Value,
    #[serde(default = "all_characters")]
    pub characters: crate::items::Characters,
}
fn all_characters() -> crate::items::Characters {
    crate::items::Characters::Group(crate::items::CharacterGroup::All)
}
#[symphonia_script::asset(sparse(characters), strict)]
pub struct Preset {
    #[serde(default)]
    pub name: Value,
    pub default: [u8; 3],
    /// Inherit each omitted order independently when the preset changes.
    pub characters: BTreeMap<characters::Key, [Option<u8>; 3]>,
}
#[symphonia_script::asset(strict)]
pub struct Caption {
    pub name: String,
    /// One or two displayed lines; whitespace is significant.
    pub description: Vec<String>,
}

impl Document {
    /// Resolve just the owner-dependent defaults. The selectors already have
    /// the same meaning in the authored table, combat, the menu and saves.
    pub fn prepare(&self, owners: &Catalogue<characters::Entry>) -> Result<runtime::StrategyData> {
        let map = |positions: &BTreeMap<characters::Key, Lane>| {
            owners
                .iter()
                .map(|(key, _)| {
                    (
                        key.clone(),
                        *positions.get(key).unwrap_or(&self.default_position) as u8,
                    )
                })
                .collect()
        };
        let data = runtime::StrategyData {
            positions: self.positions.map(|lane| lane as u8),
            default_positions: map(&self.default_positions),
            groups: self.groups.each_ref().map(|choices| {
                choices
                    .iter()
                    .map(|choice| choice.characters.clone())
                    .collect()
            }),
            presets: self.presets.each_ref().map(|preset| {
                owners
                    .iter()
                    .map(|(key, _)| {
                        let overrides = preset.characters.get(key).copied().unwrap_or_default();
                        (
                            key.clone(),
                            std::array::from_fn(|i| overrides[i].unwrap_or(preset.default[i])),
                        )
                    })
                    .collect()
            }),
        };
        data.validate_rules()?;
        for key in self
            .default_positions
            .keys()
            .chain(self.presets.iter().flat_map(|p| p.characters.keys()))
        {
            owners.get(key)?;
        }
        for options in data.groups.iter().flatten() {
            if let crate::items::Characters::Named(keys) = options {
                for key in keys {
                    owners.get(key)?;
                }
            }
        }
        for preset in &self.presets {
            ensure!(valid_choices(&preset.default), "invalid strategy default");
        }
        Ok(data)
    }

    pub fn captions(&self, diagnostics: &Diagnostics) -> Result<runtime::StrategyText> {
        let mut groups = std::array::from_fn(|_| Vec::new());
        for (group, choices) in groups.iter_mut().zip(&self.groups) {
            for row in choices {
                let caption = serde_json::from_value::<Caption>(row.text.clone())
                    .map_err(Into::into)
                    .and_then(|caption| {
                        ensure!(
                            (1..=2).contains(&caption.description.len()),
                            "strategy description needs one or two lines"
                        );
                        Ok(caption)
                    });
                group.push(diagnostics.attempt("Strategy option", caption)?);
            }
        }
        let keyboard = serde_json::from_value::<String>(self.keyboard.clone())
            .map_err(Into::into)
            .and_then(|text| {
                requirements!("strategy keyboard needs nine rows of ten character cells" =>
                    text.chars().count() == 90, !text.chars().any(char::is_control)
                );
                Ok(text)
            });
        let names = self.presets.iter().map(|p| p.name.clone()).collect();
        Ok(runtime::StrategyText {
            groups,
            keyboard: diagnostics.attempt("Strategy keyboard", keyboard)?,
            keys: diagnostics.decode("Strategy keyboard labels", self.keys.clone())?,
            presets: diagnostics.decode("Strategy presets", Value::Array(names))?,
            labels: diagnostics.decode("Strategy group labels", self.group_labels.clone())?,
        })
    }
}
