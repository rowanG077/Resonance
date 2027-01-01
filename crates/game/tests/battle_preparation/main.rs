use anyhow::{Context, Result, bail};
use common::{
    battle::{
        self as source, Source as ColdEncounter, capture_fixture, enter_battle, formation_index,
        namespace, opening_setup, request, step_and_animate,
    },
    field_menu as menu_fixture,
};
use resonance_battle::{ActionKey, Actor, ActorId, Battle, BattleInput, ResourceId, Side};
use resonance_content::{
    arte::document as arte, menu_data::MenuData, prepared::Files, session::SessionData,
};
use resonance_events::{
    battle::{DefeatPolicy, Setup as EncounterSetup},
    party::Party,
};
use resonance_game::battle::encounter::{
    Assets, PrepareOptions, Prepared, RenderEffect, RenderModel,
};
use resonance_game::battle::{self, EffectBanks};
use std::sync::Arc;
#[macro_use]
#[path = "../common/mod.rs"]
mod common;

mod all_party_encounter;
mod arte_mod;
mod companion_normals;
mod death;
mod encounter;
mod enemy_attack;
mod entry;
mod escape;
mod ex29;
mod fire_ball;
mod lethal_rescue;
mod martial;
mod model;
mod normal_attack;
mod party;
mod pattern_spell;
#[cfg(feature = "test-support")]
mod physics;
mod player_control;
mod poison;
mod profile;
mod projectile_source;
mod recoil;
mod victory;
mod victory_selection;
mod voice;

fn enemy_actor(prepared: &Prepared, key: &resonance_content::monster::Key) -> Option<ActorId> {
    prepared
        .results
        .enemies
        .iter()
        .find(|enemy| enemy.reward.monster == *key)
        .map(|enemy| enemy.actor)
}

/// Hold the assigned arte for one update, then follow that action through
/// recovery. Preserve cue order so same-frame contacts see the new handle.
fn trace_arte(
    battle: &mut Battle,
    owner: ActorId,
    assignment: resonance_battle::TechniqueId,
    expected: ActionKey,
    ticks: u32,
    mut step: impl FnMut(&mut Battle, BattleInput) -> Result<resonance_battle::BattleFrame>,
    mut inspect: impl FnMut(Option<resonance_battle::ActionId>, u32, resonance_battle::Cue),
) -> Result<()> {
    use resonance_battle::{ControlInput, Cue};
    let mut handle = None;
    let mut interrupted = false;
    for tick in 0..ticks {
        let mut input = ControlInput::neutral(owner);
        input.assigned_arte = (tick == 0).then_some(assignment);
        input.technique.held = tick == 0;
        let age = handle.and_then(|id| battle.action_age(id)).unwrap_or(0);
        let mut completed = false;
        for cue in step(battle, input.into())?.cues {
            match cue {
                Cue::Started { actor, action, .. } if actor == owner => {
                    assert_eq!(battle.action_definition(action), Some(expected));
                    handle = Some(action);
                }
                Cue::Completed { action } if Some(action) == handle => completed = true,
                Cue::Interrupted { action } if Some(action) == handle => interrupted = true,
                cue => inspect(handle, age, cue),
            }
        }
        if completed {
            return Ok(());
        }
    }
    bail!(
        "arte {assignment} never completed in {ticks} updates: owner={owner:?}, started={handle:?}, interrupted={interrupted}, activity={:?}, phase={:?}",
        battle.activity(owner),
        battle.phase()
    )
}

fn stored_spell_art(effects: &[RenderEffect], palette: u8) -> Result<&RenderEffect> {
    use resonance_content::battle_effect::document::COMMON;
    let effect = effects
        .iter()
        .find(|row| row.source.document.as_deref() == Some(COMMON))
        .context("missing prepared common effect bank")?;

    let mut tinted = false;
    for event in effect.source.program(50)? {
        if let resonance_content::battle_effect::EffectOperation::Spawn {
            particle, birth, ..
        } = &event.operation
        {
            let member = u16::from(*particle);
            assert!(
                effect.members.contains_key(&member),
                "missing stored-spell particle {member}"
            );
            let particle = effect.source.particle(usize::from(member))?;
            if particle.element_tint || birth.element_tint {
                tinted = true;
                assert!(
                    effect.members[&member]
                        .palettes
                        .contains(&[palette, particle.state.palettes[1]]),
                    "stored-spell particle {member} lacks elemental palette {palette}"
                );
            }
        }
    }
    assert!(tinted, "stored-spell program has no elemental particle");
    Ok(effect)
}

fn render_model(prepared: &Prepared, resource: ResourceId) -> Result<&RenderModel> {
    prepared
        .models
        .iter()
        .find(|model| model.resource == resource)
        .with_context(|| format!("missing render model {resource:?}"))
}

fn native_key<T: resonance_content::resources::Resource>(
    files: &Files,
    id: u32,
) -> Result<resonance_content::resources::Key<T>> {
    namespace(files)?.native_key::<T>(id)
}

fn owned_key<T: resonance_content::characters::CharacterBound>(
    files: &Files,
    owner: &resonance_content::characters::Key,
    id: u32,
) -> Result<resonance_content::resources::Key<T>> {
    owner
        .bindings::<T>(namespace(files)?)?
        .context("fixture owner binding missing")?
        .target(id)
        .cloned()
}

fn native_arte(files: &Files, id: u16) -> Result<arte::Key> {
    native_key(files, u32::from(id))
}

fn native_artes(files: &Files, ids: &[u16]) -> Result<Vec<arte::Key>> {
    ids.iter().map(|&id| native_arte(files, id)).collect()
}

fn technique_id(files: &Files, original: u16) -> Result<resonance_battle::TechniqueId> {
    common::battle::technique(namespace(files)?, &native_arte(files, original)?)
}

fn compound_recipe<'a>(
    menus: &'a MenuData,
    owner: &resonance_content::characters::Key,
    effect: resonance_content::menu_data::ExEffect,
) -> Result<(
    &'a resonance_content::ex_skills::Key,
    &'a resonance_content::menu_data::CompoundExSkill,
)> {
    let skills = &menus.ex_skills;
    skills.characters[owner]
        .compounds
        .iter()
        .find(|(key, _)| skills.skills[*key].effects.contains(&effect))
        .with_context(|| format!("missing {effect:?} recipe for {owner}"))
}

/// Zero is the native physical-slot absence code, never a catalogue handle.
fn native_slots<T: resonance_content::resources::Resource, const N: usize>(
    files: &Files,
    originals: [u32; N],
) -> Result<[Option<resonance_content::resources::Key<T>>; N]> {
    originals
        .into_iter()
        .map(|id| (id != 0).then(|| native_key(files, id)).transpose())
        .collect::<Result<Vec<_>>>()?
        .try_into()
        .map_err(|_| anyhow::anyhow!("invalid fixture slot count"))
}

fn opening_options(files: &Files, random_seed: u64) -> Result<PrepareOptions> {
    source::fixture_options(namespace(files)?, random_seed)
}

// Query the actual activated model, including action and victory bindings.
fn model_for(core: &Battle, slot: usize) -> Result<&Arc<resonance_battle::ModelDefinition>> {
    core.models()
        .and_then(|models| models.definition(ActorId::from_index(slot).ok()?))
        .with_context(|| format!("missing prepared model in slot {slot}"))
}
fn stage(actors: impl IntoIterator<Item = Actor>) -> Result<resonance_battle::PreparedBattle> {
    resonance_battle::PreparedBattle::from_actors(actors, 1)
}

fn actor() -> Actor {
    Actor {
        hp: 10,
        tp: 40,
        ..Actor::new(
            Side::Party,
            Default::default(),
            resonance_battle::EquipmentAttributes {
                normal_combo_limit: 3,
                ..resonance_battle::EquipmentAttributes::new(
                    100,
                    40,
                    resonance_battle::CombatStats::default(),
                )
            },
        )
    }
}

fn files() -> Files {
    let effects: resonance_content::battle_effect::document::Definition =
        resonance_content::battle_effect::document::Definition {
            document: None,
            art: None,
            programs: vec![Vec::new(); 29],
            actors: Vec::new(),
            template_names: Vec::new(),
        };
    let (_root, library) = menu_fixture::library_with(|root| {
        use resonance_content::{battle_recoil,battle_effect::document::COMMON,battle_projectile};
        menu_fixture::publish(root,serde_json::json!({
            (battle_recoil::PATH): recoil::source(),
            (COMMON): effects,
            (battle_projectile::PATH): {
                "records": [{
                    "lifetime": 20, "clamp_ground": true, "active": null,
                    "ground_effect": {"bank": 0, "member": 0},
                    "birth_effect": {"bank": 1, "member": 28},
                    "trail_effect": {"bank": 1, "member": 0},
                    "trail_interval": null, "shadow": null, "unsupported_reason": null,
                    "velocity": [0., 0., 0.], "acceleration": [0., 0., 0.],
                    "spawn_offset": [0., 0., 0.],
                    "motion": {"velocity_jitter": [0., 0., 0.], "speed": null,
                               "steering": null, "response": null},
                    "contact": {"bypass_guard": true, "recoil_direction": "away_from_owner", "repeat_limit": 0,
                        "shape": {"kind": "cylinder"}, "radius": 10., "height": 20.,
                        "growth": [0., 0.], "offset": [0., 0., 0.],
                        "survives_contact": true, "clashes": false}
                }]
            }
        }))
    })
    .unwrap();
    let mut snapshot = library.snapshot();
    snapshot
        .read(
            resonance_content::battle_effect::document::COMMON,
            resonance_content::preparation::JSON_LIMIT,
        )
        .unwrap();
    Files::from_snapshot(snapshot)
        .unwrap()
        .with_diagnostics(resonance_content::diagnostics::Diagnostics::new(true))
}

fn fixture_banks(files: &Files) -> Result<EffectBanks> {
    let source =
        battle::effect_program::load(files, resonance_content::battle_effect::document::COMMON)?;
    let mut effects = EffectBanks::default();
    for id in [37, 9] {
        effects.bind(ResourceId(id), source.clone())?;
    }
    Ok(effects)
}

fn fixture_hit() -> resonance_battle::HitRule {
    use resonance_battle::{HitElement, HitRule, Power};
    HitRule {
        element: HitElement::Neutral,
        power: Power::Fixed(5),
        ..Default::default()
    }
}

fn effects(
    frame: &resonance_battle::BattleFrame,
) -> impl Iterator<Item = &resonance_battle::EffectRequest> {
    frame.cues.iter().filter_map(|cue| match cue {
        resonance_battle::Cue::Effect(request)
        | resonance_battle::Cue::InitializedEffect(request) => Some(request),
        _ => None,
    })
}
