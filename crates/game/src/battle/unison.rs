//! Prepare combined techniques as ordinary actor actions with recipe-owned placement.
use crate::battle::encounter::resources::Resources;
use crate::battle::{ActionDefinition, ActionDefinitions, EffectResource};
use anyhow::{Context, Result};
use resonance_battle::{
    ActorId, AttackEvent, ModelDefinition, Sound, UnisonCombination, WeaponDefinition,
};
use resonance_content::action::{Definition, Key as ActionName};
use resonance_content::battle_scene::{Scene, document::Key as SceneKey};
use resonance_content::battle_unison::{Combination, RoleSource};
use resonance_content::{arte, battle_unison, characters, sound};
use resonance_events::party::Member;
use std::{
    collections::{BTreeMap, BTreeSet},
    sync::Arc,
};

mod action;
mod authored;
mod host;
pub(crate) use host::{HostMember, prepare_host};

/// A form reuses the scene's placement, hit windows and effects. The
/// performance is supplied by the form because the original rig is absent.
pub(crate) type FormTracks = BTreeMap<SceneKey, FormTrack>;

pub(crate) struct FormTrack {
    pub role: u8,
    pub phase: u8,
    pub events: Vec<(u16, resonance_content::battle_normal::Event)>,
    pub release_bone: Option<String>,
}

type Role = battle_unison::Role<sound::Key>;

type Repertoire = BTreeMap<u16, (arte::document::Key, battle_unison::Placement)>;

/// Keep formation slots stable when nonparticipants or missing models are skipped.
#[derive(Default)]
pub(crate) struct Plan {
    pub(crate) scenes: BTreeSet<SceneKey>,
    members: BTreeMap<usize, Repertoire>,
    combinations: Vec<Vec<Pair>>,
}

#[derive(Clone, Debug, PartialEq)]
enum Source {
    Action(ActionName),
    Phase(u8),
}

#[derive(Clone)]
struct Performer {
    slot: usize,
    source: Source,
    /// Some(false) uses the single weapon, Some(true) equips it in both hands.
    weapon: Option<bool>,
}

type Pair = [Performer; 2];

/// Keep the full repertoire for mid-battle learning, subject to form and guard
/// restrictions on the actual arte, before resolving any ingredient alias.
fn ingredients(
    catalogue: &battle_unison::Catalogue,
    artes: &arte::Catalogue,
    actions: &resonance_content::resources::Catalogue<Definition>,
    owner: &Member,
) -> Result<Repertoire> {
    let mut keys = BTreeMap::new();
    let guard = owner.special_guard();
    let repertoire = match owner.battle_form() {
        Some(form) => form.unison_artes.as_slice(),
        None => artes.learned_by(&owner.character)?,
    };
    for key in repertoire {
        let entry = artes.entries().get(key)?;
        if guard != Some(key)
            && let Some((ingredient, placement)) =
                catalogue.eligible_ingredient(key, entry, &actions.get(&entry.action)?.execution)
        {
            let handle = u16::try_from(artes.entries().resolve(key)?)?;
            keys.insert(handle, (ingredient.clone(), placement.clone()));
        }
    }
    Ok(keys)
}

fn source(
    role: &Role,
    index: usize,
    owner: &characters::Key,
    scene: &SceneKey,
    form: Option<&FormTracks>,
) -> Option<Source> {
    match &role.source {
        RoleSource::Action(key) => Some(Source::Action(key.clone())),
        RoleSource::Phases(phases) => {
            let Some(form) = form else {
                return phases.get(owner).copied().map(Source::Phase);
            };
            // A form needs a performance even when either role can supply its phase.
            let track = form.get(scene)?;
            role.form_phase
                .or_else(|| (usize::from(track.role) == index).then_some(track.phase))
                .map(Source::Phase)
        }
    }
}

fn pairs<'a>(
    combination: &Combination,
    owners: impl Iterator<Item = (usize, &'a characters::Key, Option<&'a FormTracks>)>,
    owns: impl Fn(usize, &arte::document::Key) -> bool,
) -> Vec<Pair> {
    let mut candidates = [Vec::new(), Vec::new()];
    for (slot, owner, form) in owners {
        for (index, role) in combination.execution.roles.iter().enumerate() {
            let Some(source) = source(role, index, owner, &combination.scene, form) else {
                continue;
            };
            candidates[index].push(Performer {
                slot,
                source,
                weapon: role
                    .temporary_weapons
                    .as_ref()
                    .map(|weapon| form.is_none() && weapon.duplicate),
            });
        }
    }
    let mut pairs = Vec::new();
    for first in &candidates[0] {
        for second in &candidates[1] {
            if first.slot != second.slot
                && combination
                    .recipes
                    .iter()
                    .any(|[a, b]| owns(first.slot, a) && owns(second.slot, b))
            {
                pairs.push([first.clone(), second.clone()]);
            }
        }
    }
    pairs
}

/// Bind local motions only to actors that could perform the role.
pub(crate) fn select<'a>(
    unison: &battle_unison::Catalogue,
    artes: &arte::Catalogue,
    library: &resonance_content::library::Library,
    owners: impl Iterator<
        Item = (
            &'a Member,
            Option<&'a FormTracks>,
            &'a mut BTreeSet<ActionName>,
        ),
    >,
) -> Result<Plan> {
    let definitions = library.catalogue::<Definition>()?;
    let mut owners: Vec<_> = owners.collect();
    let mut plan = Plan::default();
    for (slot, (member, _, actions)) in owners.iter_mut().enumerate() {
        if let Some(settings) = unison.members.get(&member.character) {
            actions.insert(settings.opener.clone());
            let keys = ingredients(unison, artes, definitions, member)?;
            plan.members.insert(slot, keys);
        }
    }
    for row in &unison.combinations {
        let party = plan.slots().map(|slot| {
            let (member, form, _) = &owners[slot];
            (slot, &member.character, *form)
        });
        let performers = pairs(row, party, |slot, key| {
            plan.members[&slot]
                .values()
                .any(|(candidate, _)| candidate == key)
        });
        if !performers.is_empty() {
            plan.scenes.insert(row.scene.clone());
            for actor in performers.iter().flatten() {
                if let Source::Action(key) = &actor.source {
                    let (_, _, actions) = &mut owners[actor.slot];
                    actions.insert(key.clone());
                }
            }
        }
        plan.combinations.push(performers);
    }
    Ok(plan)
}

impl Plan {
    pub(crate) fn slots(&self) -> impl Iterator<Item = usize> + '_ {
        self.members.keys().copied()
    }

    /// A shared scene does not make the other recipes using it eligible.
    pub(crate) fn weapon_requests<'a>(
        &self,
        combinations: &'a [Combination],
        has_model: impl Fn(usize) -> bool,
    ) -> BTreeMap<&'a SceneKey, BTreeSet<(usize, bool)>> {
        let mut requests = BTreeMap::new();
        for (row, pairs) in combinations.iter().zip(&self.combinations) {
            let ready = pairs
                .iter()
                .filter(|pair| pair.iter().all(|actor| has_model(actor.slot)));
            for actor in ready.flatten() {
                if let Some(duplicate) = actor.weapon {
                    requests
                        .entry(&row.scene)
                        .or_insert_with(BTreeSet::new)
                        .insert((actor.slot, duplicate));
                }
            }
        }
        requests
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn mixed_roles_need_a_distinct_pair_for_one_recipe() -> Result<()> {
        let row: Combination = serde_json::from_value(json!({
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
        let owners = [(0, &first, None), (1, &second, None)];
        // The second actor knows both ingredients, but cannot fill both roles.
        // The first actor only knows the first ingredient of the other recipe.
        let owns = |slot, key: &arte::document::Key| {
            if slot == 0 {
                key == &row.recipes[1][0]
            } else {
                row.recipes[0].contains(key)
            }
        };
        assert!(pairs(&row, owners.into_iter(), owns).is_empty());
        let matched = pairs(&row, owners.into_iter(), |_, _| true);
        let [[first, second]] = matched.as_slice() else {
            panic!("expected exactly one eligible pair")
        };
        assert_eq!([first.slot, second.slot], [0, 1]);
        assert_eq!(second.source, Source::Phase(2));
        let action = ActionName::new("battle/artes/strike")?;
        assert_eq!(first.source, Source::Action(action));
        Ok(())
    }

    #[test]
    fn shared_scene_requests_weapons_only_for_matched_performers() -> Result<()> {
        let row: Combination = serde_json::from_value(json!({
            "name":"Pow Blade", "scene":"battle/scenes/pow-blade", "duration":60,
            "recipes":[["battle/artes/blade","battle/artes/hammer"]],
            "execution":{"roles":[
                {"source":{"phases":{"characters/swordsman":0,"characters/mage":1}},
                 "visible":true, "temporary_weapons":{"duplicate":true,
                    "release_bones":["kk00","kk01"],"release_effect":5,"release_sound":{"cue":1}}},
                {"source":{"phases":{"characters/partner":2}},"visible":true}
            ]}
        }))?;
        let mut disabled = row.clone();
        disabled.recipes.clear();
        // This disabled role would ask for a different rig on the same actor.
        disabled.execution.roles[0]
            .temporary_weapons
            .as_mut()
            .unwrap()
            .duplicate = false;
        let mut unmatched = disabled.clone();
        unmatched.recipes = vec![[
            arte::document::Key::new("battle/artes/spear")?,
            row.recipes[0][1].clone(),
        ]];
        let rows = [row, disabled, unmatched];
        let swordsman = characters::Key::new("characters/swordsman")?;
        let partner = characters::Key::new("characters/partner")?;
        let mage = characters::Key::new("characters/mage")?;
        let owners = [(0, &swordsman, None), (2, &partner, None), (3, &mage, None)];
        let owns = |slot, key: &arte::document::Key| {
            matches!(
                (slot, key.as_str()),
                (0, "battle/artes/blade") | (2, "battle/artes/hammer")
            )
        };
        let plan = Plan {
            combinations: rows
                .iter()
                .map(|row| pairs(row, owners.into_iter(), owns))
                .collect(),
            ..Default::default()
        };
        assert_eq!(
            plan.weapon_requests(&rows, |_| true),
            BTreeMap::from([(&rows[0].scene, BTreeSet::from([(0, true)]))])
        );
        assert!(plan.weapon_requests(&rows, |slot| slot != 2).is_empty());
        Ok(())
    }

    #[test]
    fn owner_phases_and_interchangeable_form_lanes_are_independent() -> Result<()> {
        let owner = characters::Key::new("characters/new-owner")?;
        let mut role: Role = serde_json::from_str(
            r#"{"source":{"phases":{"characters/new-owner":3}},"visible":true}"#,
        )?;
        let scene = SceneKey::new("battle/scenes/cross")?;
        let track = FormTrack {
            role: 1,
            phase: 5,
            events: Vec::new(),
            release_bone: None,
        };
        let form = FormTracks::from([(scene.clone(), track)]);
        let variant = |role: &Role, index, form| source(role, index, &owner, &scene, form);
        assert_eq!(variant(&role, 0, None), Some(Source::Phase(3)));
        assert_eq!(variant(&role, 0, Some(&form)), None);
        assert_eq!(variant(&role, 1, Some(&form)), Some(Source::Phase(5)));
        role.form_phase = Some(2);
        assert_eq!(variant(&role, 0, Some(&form)), Some(Source::Phase(2)));
        assert_eq!(variant(&role, 0, None), Some(Source::Phase(3)));
        assert_eq!(variant(&role, 0, Some(&FormTracks::new())), None);
        Ok(())
    }
}
