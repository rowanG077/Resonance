//! Prepare combined techniques as ordinary actor actions with scene-owned placement.
use crate::battle::encounter::resources::Resources;
use crate::battle::{ActionDefinition, ActionDefinitions, ActionExecution, EffectResource};
use anyhow::{Context, Result};
use resonance_battle::{
    ActorId, AttackEvent, ModelDefinition, Sound, UnisonCombination, WeaponDefinition,
};
use resonance_content::battle_scene::Scene;
use resonance_content::{arte, battle_scene, battle_unison, characters};
use resonance_events::party::Member;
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

/// Resolve the owner's repertoire before applying ingredient aliases.
fn ingredients<'a>(
    catalogue: &'a battle_unison::Catalogue,
    artes: &arte::Catalogue,
    owner: &Member,
) -> Result<BTreeSet<&'a arte::document::Key>> {
    let mut keys = BTreeSet::new();
    let guard = owner.special_guard();
    for key in artes.learned_by(&owner.character)? {
        if guard != Some(key)
            && let Some((ingredient, _)) =
                catalogue.eligible_ingredient(key, artes.entries().get(key)?)
        {
            keys.insert(ingredient);
        }
    }
    Ok(keys)
}

/// Capture latent combinations through the same ingredient aliases used by the host.
pub(crate) fn scene_keys<'a>(
    unison: &battle_unison::Catalogue,
    artes: &arte::Catalogue,
    owners: impl IntoIterator<Item = &'a Member>,
) -> Result<BTreeSet<battle_scene::document::Key>> {
    let mut available = BTreeSet::new();
    for owner in owners {
        if unison.members.contains_key(&owner.character) {
            available.extend(ingredients(unison, artes, owner)?);
        }
    }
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
    artes: &arte::Catalogue,
    owner: &Member,
) -> Result<BTreeSet<resonance_content::action::Key>> {
    let mut result = BTreeSet::new();
    if !catalogue.members.contains_key(&owner.character) {
        return Ok(result);
    }
    let ingredients = ingredients(catalogue, artes, owner)?;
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
                recipe
                    .get(usize::from(role.participant))
                    .is_some_and(|key| ingredients.contains(key))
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
