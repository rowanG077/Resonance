//! Team recipes use ordinary character, arte, action and scene identities.
use crate::{action, arte, battle_unison::Host, characters, resources::NativeBindings, sound};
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
#[derive(Debug, Clone, Copy, Serialize, Deserialize, symphonia_script::AssetSchema)]
#[serde(deny_unknown_fields)]
pub struct NativeFamily {
    pub scene: u16,
    pub recipe: u8,
}
#[derive(Debug, Clone, Serialize, Deserialize, symphonia_script::AssetSchema)]
#[serde(deny_unknown_fields)]
pub struct Combination {
    pub name: String,
    pub scene: crate::battle_scene::document::Key,
    pub recipes: Vec<Vec<arte::document::Key>>,
    pub participants: u8,
    pub duration: u16,
    #[serde(default, skip_serializing_if = "crate::defaults::is_default")]
    pub camera_pitch: f32,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub native: Option<NativeFamily>,
    /// Participant tracks and callbacks. Omit to use the scene's named actions.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub execution: Option<crate::battle_unison::Execution>,
}
impl Unison {
    /// Elemental variants inherit their base arte's placement and recipe identity.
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
        for row in &self.combinations {
            ensure!(
                !row.name.is_empty()
                    && names.insert(&row.name)
                    && (2..=4).contains(&row.participants)
                    && row.duration > 0
                    && row.camera_pitch.is_finite()
                    && row
                        .recipes
                        .iter()
                        .all(|recipe| recipe.len() == usize::from(row.participants)),
                "invalid Unison recipe {}",
                row.name
            );
            if let Some(native) = row.native {
                ensure!(
                    native.scene != 0 && native.recipe != 0,
                    "invalid native Unison provenance"
                );
            }
            if let Some(execution) = &row.execution {
                ensure!(
                    row.participants == 2,
                    "Unison participant tracks require two participants"
                );
                execution.validate()?;
            }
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
        for row in &self.combinations {
            let scene = library
                .catalogue::<crate::battle_scene::document::Definition>()?
                .get(&row.scene)?;
            if let Some(native) = row.native {
                let bindings = library
                    .document::<NativeBindings<crate::battle_scene::document::Definition>>(
                        crate::battle_scene::document::TECHNIQUES,
                    )?;
                ensure!(
                    bindings.target(native.scene.into())? == &row.scene,
                    "native Unison scene provenance differs for {}",
                    row.name
                );
            }
            if let Some(execution) = &row.execution {
                for role in &execution.roles {
                    ensure!(
                        role.phases
                            .values()
                            .chain(&role.form_phase)
                            .all(|phase| scene.actions.contains_key(phase)),
                        "Unison recipe {} references an absent scene phase",
                        row.name
                    );
                    ensure!(
                        role.temporary_weapons.is_none() || scene.weapon.is_some(),
                        "Unison recipe {} requires a scene weapon",
                        row.name
                    );
                }
            } else {
                let performance = scene.unison.as_ref().with_context(|| {
                    format!("Unison scene {} has no ordinary choreography", row.scene)
                })?;
                ensure!(
                    performance
                        .roles
                        .iter()
                        .flatten()
                        .all(|role| role.participant < row.participants)
                        && performance
                            .voices
                            .iter()
                            .all(|voice| voice.speaker < row.participants
                                && voice.participants.iter().all(|id| *id < row.participants)),
                    "Unison recipe {} references an absent participant",
                    row.name
                );
            }
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests;
