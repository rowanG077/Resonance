use super::{ParticleRandom, normalized, particle};
use crate::effect::{BillboardController, Blend, Fade, SpriteOrientation};
use resonance_content::effect::sprite::{
    CYLINDER_RAY_SPRITE, LIGHT_SHEET_SPRITE, STATION_GLOW_SPRITE,
};

impl super::Emitter {
    pub(super) fn cylinder(&mut self, visit: super::Visit<'_, '_>) {
        let palette = self.args[0] as u16;
        let super::Visit { src, rng, out } = visit;
        let textured = |index, lifetime, size, alpha, growth| {
            let mut p = src.particle(palette, lifetime);
            p.texture = self.assets.textures[index];
            p.uv = Some([0., 0., 254. / 256., 254. / 256.]);
            p.blend = Some(Blend::Additive);
            p.size = [size; 2];
            p.rgba[3] = alpha;
            p.size_delta = growth;
            p.angular_velocity[2] = 1.;
            p
        };
        if self.phase == 0 {
            if src.clock.is_multiple_of(10) {
                for (index, size, growth) in [(0, 400., 15.), (1, 250., 5.)] {
                    let mut p = textured(index, 16, size, 150, growth);
                    p.orientation = SpriteOrientation::World;
                    out.push(p);
                }
            }
            if src.clock.is_multiple_of(5) {
                let angle = rng.sample(360);
                let (sin, cos) = angle.to_radians().sin_cos();
                let mut p = src.particle(94, 17);
                p.recipe = CYLINDER_RAY_SPRITE;
                p.orientation = SpriteOrientation::World;
                p.position[0] -= sin * 125.;
                p.position[1] += cos * 125.;
                p.size = [40., 80.];
                p.rgba[3] = 125;
                p.fade = Fade::Linear(0.);
                p.rotation[2] = angle;
                p.anchor = resonance_content::effect::VerticalAnchor::Bottom;
                p.angular_velocity[0] = 5.;
                p.controller = Some(BillboardController::Stretch([0., 8.]));
                out.push(p);
            }
        } else if self.phase == 1 {
            let mut p = textured(1, 61, 250., 5, 0.);
            p.position[2] += 150.;
            p.fade = Fade::Linear(10.);
            out.push(p);
            let mut glow = src.glow(palette, 61, 150., 50, 1. / 16.);
            glow.recipe = STATION_GLOW_SPRITE;
            glow.position[2] += 150.;
            glow.size_delta = 5.;
            out.push(glow);
            self.phase = 2;
        }
    }

    pub(super) fn sheet(&mut self, visit: super::Visit<'_, '_>) {
        let [palette, _, duration, _, _, alpha, _, _, rate, ..] = self.words();
        let [_, offset, _, width, height, _, fade, growth, ..] = self.floats();
        let super::Visit { src, rng: _, out } = visit;
        let count = if self.recipe == super::EmitterRecipe::BurstSheet {
            if self.phase != 0 {
                return;
            }
            self.phase = 1;
            rate
        } else {
            u32::from(src.clock.is_multiple_of(rate.max(1)))
        };
        let direction = normalized([src.camera[0], src.camera[1], 0.]);
        let position = std::array::from_fn(|i| src.center[i] - direction[i] * offset);
        for _ in 0..count {
            let mut p = particle(position, palette as u16, duration + 1);
            p.recipe = LIGHT_SHEET_SPRITE;
            p.size = [width, height];
            p.rgba[3] = alpha as u8;
            if fade != 0. {
                p.fade = Fade::Linear(fade);
            }
            p.controller = Some(BillboardController::Stretch([growth, growth * 4.]));
            out.push(p);
        }
    }
}
