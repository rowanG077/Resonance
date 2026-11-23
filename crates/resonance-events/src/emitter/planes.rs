use super::{normalized, particle};
use crate::effect::{BillboardController, Blend, Fade, SpriteOrientation};
use resonance_content::effect::sprite::{
    CYLINDER_RAY_SPRITE, LIGHT_SHEET_SPRITE, STATION_GLOW_SPRITE,
};

parameters! {
    Cylinder {
        0 => palette: u16 => PALETTE_INDEX,
    }
    state {
        textures: [(u32, u8); 2],
    }
}
impl Cylinder {
    pub fn emit(&self, visit: super::Visit<'_>, phase: &mut u8) {
        let super::Visit { src, rng, out } = visit;
        let textured = |index, lifetime, size, alpha, growth| {
            let mut p = src.particle(self.palette, lifetime);
            p.texture = Some(self.textures[index]);
            p.uv = Some([0., 0., 254. / 256., 254. / 256.]);
            p.blend = Some(Blend::Additive);
            p.size = [size; 2];
            p.rgba[3] = alpha;
            p.size_delta = growth;
            p.angular_velocity[2] = 1.;
            p
        };
        if *phase == 0 {
            if src.clock.is_multiple_of(10) {
                for (index, size, growth) in [(0, 400., 15.), (1, 250., 5.)] {
                    let mut p = textured(index, 16, size, 150, growth);
                    p.orientation = SpriteOrientation::World;
                    out.push(p);
                }
            }
            if src.clock.is_multiple_of(5) {
                let angle = (crate::world::random(rng) % 360) as f32;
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
        } else if *phase == 1 {
            let mut p = textured(1, 61, 250., 5, 0.);
            p.position[2] += 150.;
            p.fade = Fade::Linear(10.);
            out.push(p);
            let mut glow = src.glow(self.palette, 61, 150., 50, 1. / 16.);
            glow.recipe = STATION_GLOW_SPRITE;
            glow.position[2] += 150.;
            glow.size_delta = 5.;
            out.push(glow);
            *phase = 2;
        }
    }
}

parameters! {
    Sheet {
        0 => palette: u16 => PALETTE_INDEX,
        1 => offset: f32,
        2 => lifetime: u32 => duration,
        [3, 4] => size: [f32; 2],
        5 => alpha: u8 => ALPHA,
        6 => fade: f32,
        7 => growth: f32,
        8 => rate: u32 => COUNT,
    }
    state {
        burst: bool,
    }
}
impl Sheet {
    pub fn emit(&self, visit: super::Visit<'_>, phase: &mut u8) {
        let super::Visit { src, rng: _, out } = visit;
        let count = if self.burst {
            if *phase != 0 {
                return;
            }
            *phase = 1;
            self.rate
        } else {
            u32::from(src.clock.is_multiple_of(self.rate.max(1)))
        };
        let direction = normalized([src.camera[0], src.camera[1], 0.]);
        let position = std::array::from_fn(|i| src.center[i] - direction[i] * self.offset);
        for _ in 0..count {
            let mut p = particle(position, src.born, self.palette, self.lifetime);
            p.recipe = LIGHT_SHEET_SPRITE;
            p.size = self.size;
            p.rgba[3] = self.alpha;
            if self.fade != 0. {
                p.fade = Fade::Linear(self.fade);
            }
            p.controller = Some(BillboardController::Stretch([
                self.growth,
                self.growth * 4.,
            ]));
            out.push(p);
        }
    }
}
