//! Named strategy choices, formation lanes and editable preset defaults.
use crate::{characters, diagnostics::Diagnostics, menu_data as runtime, resources::Catalogue};
use anyhow::{Context, Result, ensure};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::collections::BTreeMap;

mod choices;
pub use choices::{PositionStrategy, ResolvedChoices, TechniqueStrategy};

pub const PATH: &str = "game/strategy.jsonc";

#[derive(Debug, Clone, Serialize, Deserialize, symphonia_script::AssetSchema)]
#[serde(deny_unknown_fields)]
pub struct Document {
    pub groups: BTreeMap<Group, Choices>,
    pub presets: Vec<Preset>,
    pub default_position: Lane,
    #[serde(default)]
    pub default_positions: BTreeMap<characters::Key, Lane>,
    #[serde(default)]
    pub keyboard: Value,
    #[serde(default)]
    pub labels: Value,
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
pub enum Group {
    Action,
    SkillMagic,
    Position,
}
impl Group {
    pub const ALL: [Self; 3] = [Self::Action, Self::SkillMagic, Self::Position];
    pub fn index(self) -> usize {
        self as usize
    }
}
#[derive(
    Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, symphonia_script::AssetSchema,
)]
#[serde(rename_all = "snake_case")]
pub enum Lane {
    Front,
    Middle,
    Rear,
}
impl Lane {
    pub fn from_index(index: u8) -> Result<Self> {
        match index {
            0 => Ok(Self::Front),
            1 => Ok(Self::Middle),
            2 => Ok(Self::Rear),
            _ => anyhow::bail!("invalid strategy lane {index}"),
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, symphonia_script::AssetSchema)]
#[serde(deny_unknown_fields)]
pub struct Choices {
    #[serde(default)]
    pub name: Value,
    pub options: Vec<Choice>,
}
#[derive(Debug, Clone, Serialize, Deserialize, symphonia_script::AssetSchema)]
#[serde(deny_unknown_fields)]
pub struct Choice {
    pub name: String,
    #[serde(default)]
    pub text: Value,
    #[serde(default = "all_characters")]
    pub characters: crate::items::Characters,
    /// Fixed lane for position choices 1–6. Choice 0 uses character defaults.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub lane: Option<Lane>,
}
fn all_characters() -> crate::items::Characters {
    crate::items::Characters::Group(crate::items::CharacterGroup::All)
}
#[derive(Debug, Clone, Serialize, Deserialize, symphonia_script::AssetSchema)]
#[serde(deny_unknown_fields)]
pub struct Preset {
    #[serde(default)]
    pub name: Value,
    pub default: Orders,
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub characters: BTreeMap<characters::Key, Overrides>,
}
#[derive(Debug, Clone, Serialize, Deserialize, symphonia_script::AssetSchema)]
#[serde(deny_unknown_fields)]
pub struct Orders {
    pub action: String,
    pub skill_magic: String,
    pub position: String,
}
impl Orders {
    pub fn choices(&self) -> [&str; 3] {
        [&self.action, &self.skill_magic, &self.position]
    }
}
#[derive(Debug, Clone, Default, Serialize, Deserialize, symphonia_script::AssetSchema)]
#[serde(deny_unknown_fields)]
pub struct Overrides {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub action: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub skill_magic: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub position: Option<String>,
}
impl Overrides {
    fn choices(&self) -> [Option<&str>; 3] {
        [
            self.action.as_deref(),
            self.skill_magic.as_deref(),
            self.position.as_deref(),
        ]
    }
}
#[derive(Debug, Clone, Serialize, Deserialize, symphonia_script::AssetSchema)]
#[serde(deny_unknown_fields)]
pub struct Caption {
    pub name: String,
    /// One or two displayed lines; whitespace is significant.
    pub description: Vec<String>,
}
#[derive(Debug, Clone, Serialize, Deserialize, symphonia_script::AssetSchema)]
#[serde(deny_unknown_fields)]
pub struct Keyboard {
    pub rows: [String; 9],
    pub actions: Actions,
    #[serde(default = "blank_modes", skip_serializing_if = "modes_blank")]
    pub mode_labels: [String; 3],
}
fn blank_modes() -> [String; 3] {
    std::array::from_fn(|_| " ".into())
}
fn modes_blank(value: &[String; 3]) -> bool {
    *value == blank_modes()
}
#[derive(Debug, Clone, Serialize, Deserialize, symphonia_script::AssetSchema)]
#[serde(deny_unknown_fields)]
pub struct Actions {
    pub move_right: String,
    pub move_left: String,
    pub delete: String,
    pub confirm: String,
    pub cancel: String,
    pub initial: String,
}

impl Document {
    pub fn prepare(&self, owners: &Catalogue<characters::Entry>) -> Result<runtime::StrategyData> {
        ensure!(
            self.groups.len() == 3 && self.presets.len() == 3,
            "strategy needs three groups and three preset slots"
        );
        let mut data = runtime::StrategyData::default();
        let mut ids: [BTreeMap<&str, u8>; 3] = std::array::from_fn(|_| BTreeMap::new());
        for group in Group::ALL {
            let index = group.index();
            let choices = self.groups.get(&group).context("missing strategy group")?;
            ensure!(
                choices.options.len() == runtime::STRATEGY_COUNTS[index],
                "strategy mode count differs from behavior definitions"
            );
            for (id, row) in choices.options.iter().enumerate() {
                ensure!(
                    !row.name.is_empty() && ids[index].insert(&row.name, id as u8).is_none(),
                    "strategy choice names must be distinct"
                );
                ensure!(
                    !row.characters.is_empty(),
                    "strategy character eligibility must be nonempty"
                );
                if let crate::items::Characters::Named(keys) = &row.characters {
                    for key in keys {
                        owners.get(key)?;
                    }
                }
                data.groups[index].push(runtime::StrategyOption {
                    characters: row.characters.clone(),
                });
                if group == Group::Position && id > 0 {
                    data.positions[id - 1] =
                        row.lane.context("fixed position choice needs a lane")? as u8;
                } else {
                    ensure!(
                        row.lane.is_none(),
                        "only fixed position choices have a lane"
                    );
                }
            }
        }
        for key in self.default_positions.keys() {
            owners.get(key)?;
        }
        data.default_positions = owners
            .iter()
            .map(|(key, _)| {
                (
                    key.clone(),
                    *self
                        .default_positions
                        .get(key)
                        .unwrap_or(&self.default_position) as u8,
                )
            })
            .collect();
        for (index, preset) in self.presets.iter().enumerate() {
            let mut defaults = [0; 3];
            for (group, name) in preset.default.choices().into_iter().enumerate() {
                defaults[group] = *ids[group]
                    .get(name)
                    .with_context(|| format!("unknown strategy default {name}"))?;
            }
            data.presets[index] = owners
                .iter()
                .map(|(key, _)| (key.clone(), defaults))
                .collect();
            for (character, overrides) in &preset.characters {
                let orders = data.presets[index]
                    .get_mut(character)
                    .context("strategy preset owner is missing")?;
                for (group, name) in overrides.choices().into_iter().enumerate() {
                    if let Some(name) = name {
                        orders[group] = *ids[group]
                            .get(name)
                            .with_context(|| format!("unknown strategy choice {name}"))?;
                    }
                }
            }
        }
        data.validate_rules()?;
        Ok(data)
    }

    pub fn captions(&self, diagnostics: &Diagnostics) -> Result<runtime::StrategyText> {
        let mut groups: [Vec<Option<runtime::ItemText>>; 3] = std::array::from_fn(|_| Vec::new());
        let mut labels = Vec::new();
        for group in Group::ALL {
            let choices = self.groups.get(&group).context("missing strategy group")?;
            labels.push(choices.name.clone());
            for row in &choices.options {
                let caption = (|| -> Result<_> {
                    let caption: Caption = serde_json::from_value(row.text.clone())?;
                    ensure!(
                        (1..=2).contains(&caption.description.len()),
                        "strategy description needs one or two lines"
                    );
                    Ok(runtime::ItemText {
                        name: caption.name,
                        description: caption.description[0].clone(),
                        details: caption.description.get(1).cloned().unwrap_or_default(),
                    })
                })();
                groups[group.index()].push(diagnostics.attempt("Strategy option", caption)?);
            }
        }
        let names: Vec<_> = self.presets.iter().map(|p| p.name.clone()).collect();
        // Admit keyboard cells and action captions independently, as before.
        let keyboard = diagnostics.attempt(
            "Strategy keyboard",
            (|| -> Result<String> {
                let rows: [String; 9] =
                    serde_json::from_value(self.keyboard.get("rows").cloned().unwrap_or_default())?;
                ensure!(
                    rows.iter().all(|row| row.len() == 10 && row.is_ascii()),
                    "strategy keyboard needs nine rows of ten ASCII cells"
                );
                Ok(rows.concat())
            })(),
        )?;
        let keys = diagnostics.attempt(
            "Strategy keyboard labels",
            (|| -> Result<_> {
                let actions: Actions = serde_json::from_value(
                    self.keyboard.get("actions").cloned().unwrap_or_default(),
                )?;
                let modes = match self.keyboard.get("mode_labels") {
                    Some(value) => serde_json::from_value(value.clone())?,
                    None => blank_modes(),
                };
                let [a, b, c] = modes;
                Ok([
                    a,
                    b,
                    c,
                    actions.move_right,
                    actions.move_left,
                    actions.delete,
                    actions.confirm,
                    actions.cancel,
                    actions.initial,
                ])
            })(),
        )?;
        Ok(runtime::StrategyText {
            groups,
            keyboard,
            keys,
            presets: diagnostics.attempt(
                "Strategy presets",
                serde_json::from_value(Value::Array(names)).map_err(Into::into),
            )?,
            labels: diagnostics.attempt(
                "Strategy group labels",
                serde_json::from_value(Value::Array(labels)).map_err(Into::into),
            )?,
        })
    }
}
