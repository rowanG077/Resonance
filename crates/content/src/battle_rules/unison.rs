//! Team recipes use ordinary character, arte, action and scene identities.
use crate::{
    action, arte,
    battle_unison::{Execution, Host, RoleSource},
    characters,
    resources::NativeBindings,
    sound,
};
use anyhow::{Context, Result, ensure};
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet};

pub const MATCHING: &str = "bindings/unison-artes.jsonc";
pub type NativeMatching = NativeBindings<arte::document::Entry>;

#[derive(Debug, Clone, Serialize, Deserialize, symphonia_script::AssetSchema)]
#[serde(deny_unknown_fields)]
pub struct Unison {
    pub host: Host,
    pub members: BTreeMap<characters::Key, Member>,
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub placements: BTreeMap<arte::document::Key, Placement>,
    pub combinations: Vec<Combination>,
}
#[derive(Debug, Clone, Serialize, Deserialize, symphonia_script::AssetSchema)]
#[serde(deny_unknown_fields)]
pub struct Member {
    pub opener: action::Key,
    /// The team-attack owner can wait longer than the shared action track.
    pub contact_ticks: u16,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub voice: Option<sound::Key>,
}
#[derive(Debug, Clone, Serialize, Deserialize, symphonia_script::AssetSchema)]
#[serde(deny_unknown_fields)]
pub struct Placement {
    /// Only aliases need to name a different recipe ingredient.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub matches: Option<arte::document::Key>,
    #[serde(default, skip_serializing_if = "crate::defaults::is_default")]
    pub altitude: u32,
    pub distance: u16,
    pub duration: u16,
}
#[derive(Debug, Clone, Serialize, Deserialize, symphonia_script::AssetSchema)]
#[serde(deny_unknown_fields)]
pub struct Combination {
    pub name: String,
    pub scene: crate::battle_scene::document::Key,
    pub recipes: Vec<[arte::document::Key; 2]>,
    pub duration: u16,
    #[serde(default, skip_serializing_if = "crate::defaults::is_default")]
    pub camera_pitch: f32,
    pub execution: Execution<sound::Key>,
}
impl Unison {
    /// An elemental variant inherits its base placement and ingredient only when it has no placement.
    pub fn eligible_ingredient(
        &self,
        key: &arte::document::Key,
        entry: &arte::document::Entry,
    ) -> Option<(&arte::document::Key, &Placement)> {
        let capabilities = &entry.rules.capabilities;
        if capabilities.summon
            || !capabilities.offensive
            || capabilities.target != arte::TechniqueTarget::Enemy
        {
            return None;
        }
        self.ingredient(key)
            .or_else(|| self.ingredient(entry.menu.elemental_base.as_ref()?))
    }

    /// Resolve the recipe identity while keeping this arte's own placement.
    pub fn ingredient(
        &self,
        base: &arte::document::Key,
    ) -> Option<(&arte::document::Key, &Placement)> {
        let (key, placement) = self.placements.get_key_value(base)?;
        Some((placement.matches.as_ref().unwrap_or(key), placement))
    }

    pub fn validate(&self) -> Result<()> {
        self.host.validate()?;
        ensure!(
            self.combinations.len() <= u8::MAX as usize,
            "too many Unison recipes"
        );
        for (owner, member) in &self.members {
            ensure!(
                member.contact_ticks > 0,
                "Unison opener for {owner} has no contact interval"
            );
        }
        let mut names = BTreeSet::new();
        for (index, row) in self.combinations.iter().enumerate() {
            ensure!(
                !row.name.is_empty()
                    && names.insert(&row.name)
                    && row.duration > 0
                    && row.camera_pitch.is_finite(),
                "invalid Unison recipe {}",
                row.name
            );
            row.execution
                .validate_at(&format!(r#"$["combinations"][{index}]["execution"]"#))?;
        }
        Ok(())
    }
    pub(crate) fn validate_links(
        &self,
        _path: &str,
        library: &crate::library::Library,
    ) -> Result<()> {
        for (owner, member) in &self.members {
            let action = library
                .catalogue::<action::Definition>()?
                .get(&member.opener)?;
            ensure!(
                matches!(
                    action.execution,
                    action::Execution::Martial(_)
                        | action::Execution::Normal { .. }
                        | action::Execution::Opener { .. }
                ),
                "Unison member {owner} requires an opener, normal or martial action"
            );
        }
        for (index, row) in self.combinations.iter().enumerate() {
            let scene = library
                .catalogue::<crate::battle_scene::document::Definition>()?
                .get(&row.scene)?;
            for (role_index, role) in row.execution.roles.iter().enumerate() {
                let path =
                    format!(r#"$["combinations"][{index}]["execution"]["roles"][{role_index}]"#);
                let phases = match &role.source {
                    RoleSource::Action(key) => {
                        let action = library.catalogue::<action::Definition>()?.get(key)?;
                        crate::resources::property(
                            format!(r#"{path}["source"]["action"]"#),
                            matches!(action.execution, action::Execution::Martial(_))
                                .then_some(())
                                .with_context(|| format!("Unison recipe {} requires a martial action for role {role_index}", row.name)),
                        )?;
                        continue;
                    }
                    RoleSource::Phases(phases) => phases,
                };
                let check = |field: &str, phase| {
                    crate::resources::property(
                        format!("{path}{field}"),
                        scene
                            .unison_phase(phase)
                            .with_context(|| format!("Unison scene {} phase {phase}", row.scene)),
                    )
                };
                for (owner, &phase) in phases {
                    check(&format!(r#"["source"]["phases"]["{owner}"]"#), phase)?;
                }
                if let Some(phase) = role.form_phase {
                    check(r#"["form_phase"]"#, phase)?;
                }
                ensure!(
                    role.temporary_weapons.is_none() || scene.weapon.is_some(),
                    "Unison recipe {} requires a scene weapon",
                    row.name
                );
            }
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests;
