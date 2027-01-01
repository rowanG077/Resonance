//! Lightweight actors, poses and cue observations shared by simulation and view tests.
use anyhow::Result;
use glam::Mat4;
use resonance_battle::{
    Actor, ActorId, ModelFrame, ModelMaterial, PreparedBattle, ResourceId, Side, WeaponFrame,
    WeaponSlot,
};
use resonance_content::animation::pose::Palette;
use std::sync::Arc;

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
    prepare_battle(sides.map(|side| actor(side, 100, 20)))?.finish()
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

pub(crate) use emitted;

pub(crate) fn actor(side: Side, hp: i32, tp: u16) -> Actor {
    Actor::new(
        side,
        Default::default(),
        resonance_battle::EquipmentAttributes {
            normal_combo_limit: 3,
            ..resonance_battle::EquipmentAttributes::new(hp, tp, Default::default())
        },
    )
}

pub(crate) fn prepare_battle(
    actors: impl IntoIterator<Item = Actor>,
) -> anyhow::Result<PreparedBattle> {
    PreparedBattle::from_actors(actors, 1)
}

/// A single requestable party arte against a stationary enemy.
pub(crate) fn prepare_attack(
    owner: Actor,
    attack: resonance_battle::PreparedAttack,
) -> anyhow::Result<PreparedBattle> {
    use resonance_battle::{ActionDefinition, ActorId, TechniqueId};
    let mut battle = prepare_battle([owner, actor(Side::Enemy, 100, 20)])?;
    battle.bind_technique(
        ActorId::from_index(0)?,
        TechniqueId(1),
        ActionDefinition::attack(attack, 0),
    )?;
    Ok(battle)
}

pub(crate) fn bones<const N: usize>(transforms: [Mat4; N]) -> Arc<Palette> {
    Arc::new(Palette::independent(
        transforms.map(|m| m.to_cols_array_2d()).into(),
    ))
}
