//! Authored ordering for ordinary transparent scene meshes.
use bevy::prelude::*;

/// Native drawing phases. Asset material order is local to its scene or instance.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub(super) enum Layer {
    Background,
    Scene(u32),
    FieldOverlay(u32),
    Shadows,
    Actor(usize, ActorLayer),
    Foreground,
    Effects,
    ModelEffects(u32),
    CameraSideScenery,
    EffectOverlay,
    Overlay,
}

/// Keep the actor passes selected by the script. Within each pass the
/// shells need the shaded bodies behind them, and read-only translucent
/// effects must blend over both without losing their depth test.
#[derive(Clone, Copy)]
pub(super) enum ActorPhase {
    Body,
    Outline,
    Translucent,
}

impl ActorPhase {
    pub(super) fn for_material(part: &resonance_content::ScenePart, index: usize) -> Self {
        let material = &part.materials[index];
        if part.outline_color_for(material).is_some() {
            Self::Outline
        } else if !material.depth_write && crate::materials::scene_blend(material, false).is_some()
        {
            Self::Translucent
        } else {
            Self::Body
        }
    }
}

impl Layer {
    pub(super) fn field_actor(pass: i8, phase: ActorPhase) -> Self {
        use resonance_content::field::{DrawStage, MODEL_DRAW_SPAN};
        let phase = phase as u32;
        match pass {
            -4 => Self::Scene(DrawStage::TranslucentScenery.offset() + 2 * MODEL_DRAW_SPAN + phase),
            -3 => Self::ModelEffects(MODEL_DRAW_SPAN + phase),
            -2 => Self::ModelEffects(2 * MODEL_DRAW_SPAN + phase),
            -1 => Self::Scene(DrawStage::LateActors.offset() + phase),
            0..=2 => Self::Scene(DrawStage::Actors.offset() + 3 * (2 - pass) as u32 + phase),
            _ => Self::Scene(DrawStage::Actors.offset() + 3 + phase),
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub(super) enum ActorLayer {
    Behind,
    BackWeapon(u8, bool),
    Body,
    FrontWeapon(u8, bool),
    Front,
}

/// Layer, instance order, then material order within that instance.
#[derive(Component, Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub(super) struct DrawOrder(pub Layer, pub usize, pub u32);

impl DrawOrder {
    pub(super) fn field_model(layer: Layer, instance: usize, material: u32) -> Self {
        use resonance_content::field::MODEL_DRAW_SPAN;
        // Scenery and save points encode a scene-wide pass in the material order.
        let pass = material / MODEL_DRAW_SPAN * MODEL_DRAW_SPAN;
        let layer = match layer {
            Layer::Scene(0) => Layer::Scene(pass),
            Layer::FieldOverlay(0) => Layer::FieldOverlay(pass),
            _ => return Self(layer, instance, material),
        };
        Self(layer, instance, material % MODEL_DRAW_SPAN)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn field_actors_draw_bodies_then_outlines_then_translucent_effects_in_each_pass() {
        use resonance_content::field::{DrawStage, MODEL_DRAW_SPAN};
        let mut previous = None;
        for pass in [2, 1, 0, -1, -4, -3, -2] {
            let layer = Layer::field_actor(pass, ActorPhase::Body);
            let outline = Layer::field_actor(pass, ActorPhase::Outline);
            let first_body = DrawOrder::field_model(layer, 0, 15);
            let first_outline = DrawOrder::field_model(outline, 0, MODEL_DRAW_SPAN);
            let second_body = DrawOrder::field_model(layer, 1, 0);
            let second_outline = DrawOrder::field_model(outline, 1, MODEL_DRAW_SPAN);
            assert!(previous.is_none_or(|last| last < first_body));
            assert!(first_body < second_body && second_body < first_outline);
            assert!(first_outline < second_outline);
            let effect =
                DrawOrder::field_model(Layer::field_actor(pass, ActorPhase::Translucent), 0, 0);
            assert!(second_outline < effect);
            previous = Some(effect);
        }
        // Static scenery keeps its separate foreground pass.
        assert!(
            DrawOrder::field_model(Layer::Scene(0), 3, DrawStage::Foreground.offset() + 7)
                == DrawOrder(Layer::Scene(DrawStage::Foreground.offset()), 3, 7)
        );
    }
}
