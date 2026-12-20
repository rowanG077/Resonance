//! Named EX skills declare capabilities independently of native numeric selectors.
use crate::menu_data as runtime;
use crate::prelude::*;
use serde_json::Value;

pub const PATH: &str = "game/ex-skills.jsonc";
resource_paths!(Skill as Key; "ex-skill", "ex-skills", "skill.jsonc");

impl crate::characters::CharacterBound for Skill {
    const BINDINGS: &'static str = "bindings/compound-ex-skills.jsonc";
}
#[symphonia_script::asset(sparse, strict, defaults)]
pub struct Skill {
    #[serde(default)]
    #[asset_schema(as = "Value")]
    pub text: crate::menu::Caption<runtime::ExCaption>,
    pub effects: BTreeSet<runtime::ExEffect>,
    pub stat_bonuses: Vec<runtime::ExStatBonus>,
    pub save_point_tp_cost: Option<u8>,
    pub tendency: Option<runtime::ExTendency>,
    #[initial(runtime::ExActivation::Constant)]
    pub activation: runtime::ExActivation,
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

#[symphonia_script::asset(strict)]
pub struct Combination {
    pub characters: BTreeSet<crate::characters::Key>,
    pub requires: Vec<Key>,
}
#[symphonia_script::asset(strict)]
pub struct Character {
    pub levels: BTreeMap<u8, [Key; 4]>,
    /// Compound skills in menu order.
    pub compounds: Vec<Key>,
}
#[symphonia_script::asset(strict)]
pub struct Configuration {
    pub gem_items: [crate::items::Key; 5],
    #[serde(default)]
    pub labels: Value,
    #[serde(default)]
    pub activation_labels: Value,
}

pub fn prepare(library: &Library, items: &runtime::MenuItems) -> Result<runtime::ExSkillData> {
    let configuration = library.document::<Configuration>(PATH)?;
    let skills = library.catalogue::<Skill>()?;
    let mut data = runtime::ExSkillData {
        skills: skills.clone(),
        characters: BTreeMap::new(),
        gem_items: configuration.gem_items.to_vec(),
        foraging: library
            .document::<runtime::FieldForaging>(crate::foraging::PATH)?
            .clone(),
    };
    for (owner, entry) in library.catalogue::<crate::characters::Entry>()?.iter() {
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
        (compounds.len() == character.compounds.len())
            .require_with(|| format!("duplicate compound EX skill for {owner}"))?;
        data.characters.insert(
            owner.clone(),
            runtime::CharacterExSkills { levels, compounds },
        );
    }
    data.validate_rules(items)?;
    Ok(data)
}

pub fn captions(
    library: &Library,
    diagnostics: &Diagnostics,
) -> Result<Option<runtime::ExSkillText>> {
    let configuration = library.document::<Configuration>(PATH)?;
    diagnostics.attempt(
        "EX skill captions",
        (|| {
            if let Some((_, raw)) = library.catalogue::<Skill>()?.unavailable().next() {
                serde_json::from_value::<runtime::ExCaption>(raw.clone())?;
            }
            Ok(runtime::ExSkillText {
                labels: serde_json::from_value(configuration.labels.clone())?,
                activation_labels: serde_json::from_value(configuration.activation_labels.clone())?,
            })
        })(),
    )
}

#[cfg(test)]
mod tests;
