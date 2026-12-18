//! Named EX skills declare capabilities independently of native numeric selectors.
use crate::{diagnostics::Diagnostics, menu_data as runtime};
use anyhow::{Context, Result, ensure};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::collections::{BTreeMap, BTreeSet};

pub const PATH: &str = "game/ex-skills.jsonc";
pub type Key = crate::resources::Key<Skill>;

impl crate::characters::CharacterBound for Skill {
    const BINDINGS: &'static str = "bindings/compound-ex-skills.jsonc";
}
impl crate::resources::Resource for Skill {
    const FAMILY: &'static str = "ex-skill";
    const ROOT: &'static str = "ex-skills";
    const ENTRY: &'static str = "skill.jsonc";
}
#[derive(Debug, Clone, Serialize, Deserialize, symphonia_script::AssetSchema)]
#[serde(deny_unknown_fields)]
pub struct Skill {
    #[serde(default)]
    pub text: Value,
    #[serde(default, skip_serializing_if = "BTreeSet::is_empty")]
    pub effects: BTreeSet<runtime::ExEffect>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub stat_bonuses: Vec<runtime::ExStatBonus>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub save_point_tp_cost: Option<u8>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub tendency: Option<runtime::ExTendency>,
    #[serde(default = "constant", skip_serializing_if = "is_constant")]
    pub activation: runtime::ExActivation,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub combinations: Vec<Combination>,
}

impl Skill {
    pub(crate) fn recipe_for(&self, owner: &crate::characters::Key) -> Option<&Combination> {
        let mut recipes = self
            .combinations
            .iter()
            .filter(|recipe| recipe.characters.contains(owner));
        let recipe = recipes.next()?;
        recipes.next().is_none().then_some(recipe)
    }
}

fn constant() -> runtime::ExActivation {
    runtime::ExActivation::Constant
}
fn is_constant(value: &runtime::ExActivation) -> bool {
    *value == constant()
}

#[derive(Debug, Clone, Serialize, Deserialize, symphonia_script::AssetSchema)]
#[serde(deny_unknown_fields)]
pub struct Combination {
    pub characters: BTreeSet<crate::characters::Key>,
    pub requires: Vec<Key>,
}
#[derive(Debug, Clone, Serialize, Deserialize, symphonia_script::AssetSchema)]
#[serde(deny_unknown_fields)]
pub struct Character {
    pub levels: BTreeMap<u8, [Key; 4]>,
    /// Compound skills in menu order.
    pub compounds: Vec<Key>,
}
#[derive(Debug, Clone, Serialize, Deserialize, symphonia_script::AssetSchema)]
#[serde(deny_unknown_fields)]
pub struct Configuration {
    pub gem_items: [crate::items::Key; 5],
    #[serde(default)]
    pub labels: Value,
    #[serde(default)]
    pub activation_labels: Value,
}

pub fn prepare(
    files: &crate::prepared::Files,
    items: &runtime::MenuItems,
) -> Result<runtime::ExSkillData> {
    let configuration = files.document::<Configuration>(PATH)?;
    let skills = files.catalogue::<Skill>()?;
    let mut data = runtime::ExSkillData {
        skills: skills
            .iter()
            .map(|(key, skill)| {
                (
                    key.clone(),
                    runtime::ExSkill {
                        effects: skill.effects.clone(),
                        stat_bonuses: skill.stat_bonuses.clone(),
                        save_point_tp_cost: skill.save_point_tp_cost,
                        tendency: skill.tendency,
                        activation: skill.activation,
                    },
                )
            })
            .collect(),
        characters: BTreeMap::new(),
        gem_items: configuration.gem_items.to_vec(),
        foraging: files
            .document::<runtime::FieldForaging>(crate::foraging::PATH)?
            .clone(),
    };
    for (owner, entry) in files.catalogue::<crate::characters::Entry>()?.iter() {
        let Some(character) = &entry.ex else {
            continue;
        };
        let levels = (1..=4)
            .map(|level| {
                character
                    .levels
                    .get(&level)
                    .cloned()
                    .with_context(|| format!("missing gem level {level} for {owner}"))
            })
            .collect::<Result<Vec<_>>>()?
            .try_into()
            .unwrap();
        let compounds = character
            .compounds
            .iter()
            .map(|key| {
                let recipe = skills
                    .get(key)?
                    .recipe_for(owner)
                    .with_context(|| format!("compound {key} requires one recipe for {owner}"))?;
                Ok((
                    key.clone(),
                    runtime::CompoundExSkill {
                        required: recipe.requires.clone(),
                    },
                ))
            })
            .collect::<Result<indexmap::IndexMap<_, _>>>()?;
        ensure!(
            compounds.len() == character.compounds.len(),
            "duplicate compound EX skill for {owner}"
        );
        data.characters.insert(
            owner.clone(),
            runtime::CharacterExSkills { levels, compounds },
        );
    }
    data.validate_rules(items)?;
    Ok(data)
}

pub fn captions(
    files: &crate::prepared::Files,
    diagnostics: &Diagnostics,
) -> Result<Option<runtime::ExSkillText>> {
    let configuration = files.document::<Configuration>(PATH)?;
    diagnostics.attempt(
        "EX skill captions",
        (|| {
            Ok(runtime::ExSkillText {
                skills: files
                    .catalogue::<Skill>()?
                    .iter()
                    .map(|(key, skill)| {
                        Ok((key.clone(), serde_json::from_value(skill.text.clone())?))
                    })
                    .collect::<Result<_>>()?,
                labels: serde_json::from_value(configuration.labels.clone())?,
                activation_labels: serde_json::from_value(configuration.activation_labels.clone())?,
            })
        })(),
    )
}

#[cfg(test)]
mod tests;
