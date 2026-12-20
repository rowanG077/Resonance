//! Stacked discs release upward one at a time, or expand together.
use super::inherit;
use crate::effect::{BillboardController, Fade, SpriteOrientation};
use crate::prelude::*;

const STACKED: u8 = 0;
const RELEASING: u8 = 1;
pub(super) const DONE: u8 = 2;

impl super::Emitter {
    pub(super) fn column(&mut self, visit: super::Visit<'_, '_>, actor: &Actor) {
        let expands = self.recipe == super::EmitterRecipe::ExpandingColumn;
        let [palette, _, layers, alpha, ..] = self.args;
        let [_, size, _, _, _, spacing, _, growth, ..] = self.floats();
        let super::Visit { src, rng: _, out } = visit;
        const ACCELERATION: f32 = 1.15;

        if self.phase == DONE {
            return;
        }
        let releasing = self.phase == RELEASING;
        let remaining = if expands || self.phase == STACKED {
            layers
        } else {
            layers.saturating_sub(src.age as i32)
        };
        let count = remaining + i32::from(releasing && !expands);
        for layer in 0..count.max(0) {
            let releasing = releasing && (expands || layer == remaining);
            let lifetime = if releasing {
                if expands {
                    self.args[6] as u32 + 1
                } else {
                    301
                }
            } else if self.assets.single_tick_column_stacks {
                1
            } else {
                2
            };
            let mut p = src.particle(palette as u16, lifetime.max(1));
            p.recipe = crate::effect::WORLD_GLOW_SPRITE;
            p.orientation = SpriteOrientation::World;
            p.position[2] += layer as f32 * spacing;
            p.size = [size; 2];
            p.rgba[3] = (alpha * if releasing && !expands { 3 } else { 1 }).clamp(0, 255) as u8;
            if releasing {
                if expands {
                    p.size_delta = growth;
                } else {
                    p.position[2] += ACCELERATION;
                    p.velocity[2] = ACCELERATION;
                    p.controller = Some(BillboardController::Accelerate {
                        multiplier: ACCELERATION,
                        delta: [0.; 3],
                    });
                }
            } else {
                p.fade = Fade::Linear(0.);
            }
            inherit(&mut p, actor);
            out.push(p);
        }
        if releasing && (expands || remaining <= 0) {
            self.phase = DONE;
        }
    }
}
