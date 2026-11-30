//! Prepare combined techniques as ordinary actor actions with scene-owned placement.
use crate::battle::encounter::resources::Resources;
use crate::battle::party::Character;
use crate::battle::{ActionDefinition, ActionDefinitions, ActionExecution, EffectResource};
use anyhow::{Context, Result};
use resonance_battle::{
    ActorId, AttackEvent, EffectAppearance, ModelDefinition, Sound, UnisonCombination,
    WeaponDefinition,
};
use resonance_content::battle_scene::Scene;
use resonance_content::{battle_scene, battle_unison, characters};
use std::{collections::BTreeSet, sync::Arc};

mod action;
mod family;
mod host;
pub(crate) use host::{HostMember, prepare_host};

pub(crate) struct Participant<'a> {
    pub actor: ActorId,
    pub character: Character,
    pub owner: &'a characters::Key,
    pub model: &'a ModelDefinition,
    pub null_motions: &'a BTreeSet<u16>,
    pub temporary_weapons: Vec<Arc<WeaponDefinition>>,
}

/// Match source arte keys through the declared Unison ingredient identity.
fn ingredient<'a>(
    catalogue: &'a battle_unison::Catalogue,
    library: &resonance_content::library::Library,
    key: &resonance_content::arte::document::Key,
) -> Result<Option<&'a resonance_content::battle_rules::unison::Placement>> {
    let entries = library.catalogue::<resonance_content::arte::document::Entry>()?;
    let base = entries
        .get(key)?
        .menu
        .elemental_base
        .as_ref()
        .unwrap_or(key);
    Ok(catalogue.placements.get(base))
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
        .map(|placement| &placement.matches)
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
        .filter(|row| row.native.is_none() && scenes.contains_key(&row.scene))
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
                ingredients.iter().flatten().any(|placement| {
                    recipe.get(usize::from(role.participant)) == Some(&placement.matches)
                })
            }) {
                result.insert(role.action.clone());
            }
        }
    }
    Ok(result)
}
