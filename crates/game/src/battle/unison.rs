//! Prepare combined techniques as ordinary actor actions with scene-owned placement.
use crate::battle::encounter::resources::Resources;
use crate::battle::{ActionDefinition, ActionDefinitions, ActionExecution, EffectResource};
use anyhow::{Context, Result};
use resonance_battle::{
    ActorId, AttackEvent, ModelDefinition, Sound, UnisonCombination, WeaponDefinition,
};
use resonance_content::battle_scene::Scene;
use resonance_content::{
    arte::document::Key as ArteKey, battle_rules::unison::Placement, battle_scene, battle_unison,
    characters,
};
use std::{collections::BTreeSet, sync::Arc};

mod action;
mod authored;
mod host;
pub(crate) use host::{HostMember, prepare_host};

/// A form reuses the scene's placement, hit windows and effects. The
/// performance is supplied by the form because the original rig is absent.
pub(crate) type FormTracks = std::collections::BTreeMap<battle_scene::document::Key, FormTrack>;

pub(crate) struct FormTrack {
    pub role: u8,
    pub phase: u8,
    pub events: Vec<(u16, resonance_content::battle_normal::Event)>,
    pub release_bone: Option<String>,
}

pub(crate) struct Participant<'a> {
    pub track: Option<&'a FormTrack>,
    pub actor: ActorId,
    pub owner: &'a characters::Key,
    pub model: &'a ModelDefinition,
    pub null_motions: &'a BTreeSet<u16>,
    pub temporary_weapons: [&'a [Arc<WeaponDefinition>]; 2],
}

/// Form tracks supply their own role and phase unless this lane is interchangeable.
pub(crate) fn phase(
    role: &battle_unison::Role,
    index: usize,
    owner: &characters::Key,
    track: Option<&FormTrack>,
) -> Option<u8> {
    match track {
        Some(track) => role
            .form_phase
            .or_else(|| (usize::from(track.role) == index).then_some(track.phase)),
        None => role.phases.get(owner).copied(),
    }
}

/// Match source arte keys through the declared Unison ingredient identity.
fn ingredient<'a>(
    catalogue: &'a battle_unison::Catalogue,
    library: &resonance_content::library::Library,
    key: &ArteKey,
) -> Result<Option<(&'a ArteKey, &'a Placement)>> {
    let entries = library.catalogue::<resonance_content::arte::document::Entry>()?;
    Ok(catalogue.eligible_ingredient(key, entries.get(key)?))
}

/// Capture latent combinations through the same ingredient aliases used by the host.
pub(crate) fn scene_keys<'a>(
    unison: &battle_unison::Catalogue,
    library: &resonance_content::library::Library,
    artes: &resonance_content::arte::Catalogue,
    owners: impl IntoIterator<Item = &'a characters::Key>,
) -> Result<BTreeSet<battle_scene::document::Key>> {
    let learned = owners
        .into_iter()
        .filter(|owner| unison.members.contains_key(*owner))
        .map(|owner| artes.learned_by(owner))
        .collect::<Result<Vec<_>>>()?;
    let ingredients = learned
        .into_iter()
        .flatten()
        .map(|key| ingredient(unison, library, key))
        .collect::<Result<Vec<_>>>()?;
    let available: BTreeSet<_> = ingredients
        .into_iter()
        .flatten()
        .map(|(key, _)| key)
        .collect();
    Ok(unison
        .combinations
        .iter()
        .filter(|row| {
            row.recipes
                .iter()
                .any(|recipe| recipe.iter().all(|key| available.contains(key)))
        })
        .map(|row| row.scene.clone())
        .collect())
}

pub(crate) fn scene_actions(
    catalogue: &battle_unison::Catalogue,
    scenes: &std::collections::BTreeMap<
        battle_scene::document::Key,
        crate::battle::encounter::EncounterScene<
            Option<Arc<resonance_content::battle_effect::SourceBank>>,
        >,
    >,
    library: &resonance_content::library::Library,
    owner: &characters::Key,
    learned: &[resonance_content::arte::document::Key],
) -> Result<BTreeSet<resonance_content::action::Key>> {
    let mut result = BTreeSet::new();
    if !catalogue.members.contains_key(owner) {
        return Ok(result);
    }
    let ingredients = learned
        .iter()
        .map(|key| ingredient(catalogue, library, key))
        .collect::<Result<Vec<_>>>()?;
    for combination in catalogue
        .combinations
        .iter()
        .filter(|row| row.execution.is_none() && scenes.contains_key(&row.scene))
    {
        let scene = &scenes
            .get(&combination.scene)
            .context("uncaptured Unison scene")?
            .choreography;
        for role in scene
            .unison
            .as_ref()
            .context("missing Unison choreography")?
            .roles
            .iter()
            .flatten()
        {
            if combination.recipes.iter().any(|recipe| {
                ingredients
                    .iter()
                    .flatten()
                    .any(|&(key, _)| recipe.get(usize::from(role.participant)) == Some(key))
            }) {
                result.insert(role.action.clone());
            }
        }
    }
    Ok(result)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn owner_phases_and_interchangeable_form_lanes_are_independent() -> Result<()> {
        let owner = characters::Key::new("characters/new-owner")?;
        let mut role: battle_unison::Role =
            serde_json::from_str(r#"{"phases":{"characters/new-owner":3},"visible":true}"#)?;
        let track = FormTrack {
            role: 1,
            phase: 5,
            events: Vec::new(),
            release_bone: None,
        };
        assert_eq!(phase(&role, 0, &owner, None), Some(3));
        assert_eq!(phase(&role, 0, &owner, Some(&track)), None);
        assert_eq!(phase(&role, 1, &owner, Some(&track)), Some(5));
        role.form_phase = Some(2);
        assert_eq!(phase(&role, 0, &owner, Some(&track)), Some(2));
        assert_eq!(phase(&role, 0, &owner, None), Some(3));
        Ok(())
    }
}
