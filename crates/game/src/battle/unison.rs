//! Prepare combined techniques as ordinary actor actions with recipe-owned placement.
use crate::battle::encounter::resources::Resources;
use crate::battle::{ActionDefinition, ActionDefinitions, ActionExecution, EffectResource};
use anyhow::{Context, Result};
use resonance_battle::{
    ActorId, AttackEvent, ModelDefinition, Sound, UnisonCombination, WeaponDefinition,
};
use resonance_content::battle_scene::Scene;
use resonance_content::battle_unison::{Combination, RoleSource};
use resonance_content::{arte, battle_scene, battle_unison, characters, sound};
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

type Role = battle_unison::Role<sound::Key>;

/// A form needs its own performance even when either role can supply its phase.
pub(crate) fn phase<'a>(
    role: &Role,
    index: usize,
    owner: &characters::Key,
    scene: &battle_scene::document::Key,
    form: Option<&'a FormTracks>,
) -> Option<(u8, Option<&'a FormTrack>)> {
    let RoleSource::Phases(phases) = &role.source else {
        return None;
    };
    if let Some(form) = form {
        let track = form.get(scene)?;
        let phase = role
            .form_phase
            .or_else(|| (usize::from(track.role) == index).then_some(track.phase))?;
        Some((phase, Some(track)))
    } else {
        Some((*phases.get(owner)?, None))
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

#[derive(Clone, Copy)]
enum Source<'a> {
    Action(&'a resonance_content::action::Key),
    Phase(u8, Option<&'a FormTrack>),
}

/// Capture uses arte keys and the host uses prepared handles. Both require two
/// different performers matching the same ordered pair of ingredients.
fn pairs<'a, K>(
    combination: &'a Combination,
    recipes: &[[K; 2]],
    owners: impl Iterator<Item = (&'a characters::Key, Option<&'a FormTracks>)>,
    owns: impl Fn(usize, &K) -> bool,
) -> Vec<[(usize, Source<'a>); 2]> {
    let mut candidates = [Vec::new(), Vec::new()];
    for (slot, (owner, form)) in owners.enumerate() {
        for (index, role) in combination.execution.roles.iter().enumerate() {
            let source = match &role.source {
                RoleSource::Action(key) => Source::Action(key),
                RoleSource::Phases(_) => {
                    let Some((variant, track)) =
                        phase(role, index, owner, &combination.scene, form)
                    else {
                        continue;
                    };
                    Source::Phase(variant, track)
                }
            };
            candidates[index].push((slot, source));
        }
    }
    let mut pairs = Vec::new();
    for &first in &candidates[0] {
        for &second in &candidates[1] {
            if first.0 != second.0
                && recipes
                    .iter()
                    .any(|[a, b]| owns(first.0, a) && owns(second.0, b))
            {
                pairs.push([first, second]);
            }
        }
    }
    pairs
}

/// Bind local motions only to actors that could perform the role.
pub(crate) fn select<'a>(
    unison: &battle_unison::Catalogue,
    artes: &arte::Catalogue,
    owners: impl Iterator<
        Item = (
            &'a Member,
            Option<&'a FormTracks>,
            &'a mut BTreeSet<resonance_content::action::Key>,
        ),
    >,
) -> Result<BTreeSet<battle_scene::document::Key>> {
    let mut party = Vec::new();
    for (member, form, actions) in owners {
        if let Some(settings) = unison.members.get(&member.character) {
            actions.insert(settings.opener.clone());
            party.push((
                &member.character,
                form,
                ingredients(unison, artes, member)?,
                actions,
            ));
        }
    }
    let mut scenes = BTreeSet::new();
    for combination in &unison.combinations {
        let performers = pairs(
            combination,
            &combination.recipes,
            party.iter().map(|(owner, form, _, _)| (*owner, *form)),
            |slot, key| party[slot].2.contains(key),
        );
        for pair in performers {
            scenes.insert(combination.scene.clone());
            for (slot, source) in pair {
                if let Source::Action(key) = source {
                    party[slot].3.insert(key.clone());
                }
            }
        }
    }
    Ok(scenes)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn mixed_roles_need_a_distinct_pair_for_one_recipe() -> Result<()> {
        let row: Combination = serde_json::from_value(serde_json::json!({
            "name":"Duet", "scene":"battle/scenes/duet", "duration":60,
            "recipes":[["battle/artes/first","battle/artes/second"],
                       ["battle/artes/third","battle/artes/fourth"]],
            "execution":{"roles":[
                {"source":{"action":"battle/artes/strike"},"visible":true},
                {"source":{"phases":{"characters/second":2}},"visible":false}
            ]}
        }))?;
        let first = characters::Key::new("characters/first")?;
        let second = characters::Key::new("characters/second")?;
        let owners = [(&first, None), (&second, None)];
        // The second actor knows both ingredients, but cannot fill both roles.
        // The first actor only knows the first ingredient of the other recipe.
        let owns = |slot, key: &arte::document::Key| {
            if slot == 0 {
                key == &row.recipes[1][0]
            } else {
                row.recipes[0].contains(key)
            }
        };
        assert!(pairs(&row, &row.recipes, owners.into_iter(), owns).is_empty());
        let matched = pairs(&row, &row.recipes, owners.into_iter(), |_, _| true);
        let [[(0, Source::Action(action)), (1, Source::Phase(2, None))]] = matched.as_slice()
        else {
            panic!("expected exactly one eligible pair")
        };
        assert_eq!(action.as_str(), "battle/artes/strike");
        Ok(())
    }

    #[test]
    fn owner_phases_and_interchangeable_form_lanes_are_independent() -> Result<()> {
        let owner = characters::Key::new("characters/new-owner")?;
        let mut role: Role = serde_json::from_str(
            r#"{"source":{"phases":{"characters/new-owner":3}},"visible":true}"#,
        )?;
        let scene = battle_scene::document::Key::new("battle/scenes/cross")?;
        let track = FormTrack {
            role: 1,
            phase: 5,
            events: Vec::new(),
            release_bone: None,
        };
        let form = FormTracks::from([(scene.clone(), track)]);
        let variant = |role: &Role, index, form| {
            phase(role, index, &owner, &scene, form).map(|(phase, _)| phase)
        };
        assert_eq!(variant(&role, 0, None), Some(3));
        assert_eq!(variant(&role, 0, Some(&form)), None);
        assert_eq!(variant(&role, 1, Some(&form)), Some(5));
        role.form_phase = Some(2);
        assert_eq!(variant(&role, 0, Some(&form)), Some(2));
        assert_eq!(variant(&role, 0, None), Some(3));
        assert_eq!(variant(&role, 0, Some(&FormTracks::new())), None);
        Ok(())
    }
}
