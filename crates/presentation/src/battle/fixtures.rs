//! Minimal published frames for appearance, attachment and interpolation checks.
use bevy::math::Mat4;
use resonance_battle::{ActorId, ModelFrame, ModelMaterial, ResourceId, WeaponFrame, WeaponSlot};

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
