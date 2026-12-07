//! Shared battle setup, from minimal poses to the installed field-to-battle handoff.
use super::{Entry, Package, loading, new_game};
use crate::test_support::await_preparation;
use anyhow::Result;
use bevy::math::Mat4;
use resonance_battle::{ActorId, ModelFrame, ModelMaterial, ResourceId, WeaponFrame, WeaponSlot};
use resonance_content::{library::Library, session::SessionData};
use resonance_events::{
    battle::{Request, Setup},
    party::Party,
};

#[track_caller]
pub(crate) fn actor_id(index: usize) -> ActorId {
    ActorId::from_index(index).expect("fixture actor outside handle range")
}

pub(crate) fn model(actor: ActorId) -> ModelFrame {
    ModelFrame {
        actor,
        visible: true,
        depth_write: true,
        tint: [64, 64, 64, 255],
        material: ModelMaterial::Normal,
        texture_layers: [0; 4],
        texture_tick: 0,
        light: None,
        shadow: None,
        resource: ResourceId(1),
        clip: 0,
        frame: 0.,
        blend_weight: 1.,
        root_translation: [0.; 3],
        world: Mat4::IDENTITY.to_cols_array_2d(),
        particle_world: Mat4::IDENTITY.to_cols_array_2d(),
        sole_points: None,
        sole_lift: 0.,
        grounded_host: None,
        bones: Default::default(),
    }
}

pub(crate) fn weapon(owner: ActorId) -> WeaponFrame {
    WeaponFrame {
        normal_draw_override: None,
        attachment: None,
        texture: None,
        owner,
        slot: Some(WeaponSlot(0)),
        visible: true,
        tint: [0; 4],
        material: ModelMaterial::Normal,
        resource: ResourceId(2),
        clip: None,
        frame: 0.,
        world: [[0.; 4]; 4],
        bones: Default::default(),
        links: vec![],
    }
}

pub(crate) fn roster<const N: usize>(
    sides: [resonance_battle::Side; N],
) -> Result<resonance_battle::Battle> {
    crate::test_support::prepare_battle(
        sides.map(|side| crate::test_support::actor(side, 100, 20)),
    )?
    .finish()
}

pub(super) fn party(library: &Library, data: &SessionData, members: &[u32]) -> Result<Party> {
    let mut party = Party::new(data, Default::default())?;
    party.formation = members
        .iter()
        .map(|&id| library.native_key(id))
        .collect::<Result<_>>()?;
    party.field_leader = party.formation.first().cloned();
    Ok(party)
}

pub(super) fn request(session: &mut new_game::Session, setup: Setup) -> Result<Request> {
    let world = &mut session.events.world;
    world.request_battle(setup).map_err(anyhow::Error::msg)?;
    Ok(world
        .battle_request
        .take()
        .expect("world published no request"))
}
pub(super) fn prepare(
    session: &new_game::Session,
    request: &Request,
    resident: &loading::Resident,
) -> Result<Package> {
    let entry = Entry::capture(session, request, resident)?;
    await_preparation(&loading::BattlePending::battle(entry, resident)?)
}

/// Query the ordered simulation cues without copying or re-sorting the frame.
macro_rules! emitted {
    ($frame:expr, $event:pat $(if $guard:expr)? => $value:expr) => {
        $frame.cues.iter().filter_map(|cue| match cue {
            $event $(if $guard)? => Some($value),
            _ => None,
        })
    };
    ($frame:expr, $event:pat $(if $guard:expr)?) => {
        $frame.cues.iter().any(|cue| matches!(cue, $event $(if $guard)?))
    };
}

pub(super) use emitted;
