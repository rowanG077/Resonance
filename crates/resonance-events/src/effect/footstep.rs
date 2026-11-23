//! Ground contact effects selected by the supporting surface.
use super::{
    Blend, Fade, GLOW_SPRITE, RefractionPulse, RotationOrder, STATION_GLOW_SPRITE,
    SpriteOrientation, emission::sprite,
};
use crate::GameWorld;

impl GameWorld {
    pub(crate) fn emit_footstep(
        &mut self,
        attributes: u32,
        position: [f32; 3],
        rotation: [f32; 3],
    ) -> Result<(), String> {
        let born = self.tick;
        // Cosmetic contacts use the remaining slots in draw order, including partial splashes.
        let mut slots = self.effect_slots(|_| born);
        let print = (attributes >> 15) & 3;
        if print != 0 && slots.available() > 0 {
            let rgba = match print {
                1 => [1, 1, 1, 31],
                2 => [17, 17, 48, 31],
                _ => [27, 15, 15, 111],
            };
            let mut mark = sprite(STATION_GLOW_SPRITE, 30., 301);
            mark.position = position;
            mark.size[1] = 50.;
            mark.orientation = SpriteOrientation::World;
            mark.rotation = rotation;
            mark.rotation_order = RotationOrder::Yxz;
            mark.rgba = rgba;
            if print != 2 {
                mark.blend = Some(Blend::Alpha);
                mark.uv = Some([0., 0., 0.25, 0.25]);
            }
            slots.emit(self, mark)?;
        }
        let dust = (attributes >> 13) & 3;
        if dust != 0 && slots.available() > 0 {
            let sandy = dust == 1;
            let size = 50. + (self.random() & 15) as f32;
            let (rgba, lifetime, fade) = if sandy {
                ([60, 48, 34, 63], 61, -17. / 16.)
            } else {
                ([60, 60, 60, 95], 121, -12. / 16.)
            };
            let mut cloud = sprite(GLOW_SPRITE, size, lifetime);
            cloud.position = position;
            cloud.uv = Some([0., 0.25, 0.25, 0.5]);
            cloud.velocity[2] = 0.1;
            cloud.angular_velocity[2] = if self.effect_tick & 1 == 0 { -3. } else { 3. };
            cloud.size_delta = 1.;
            cloud.rgba = rgba;
            cloud.fade = Fade::Linear(fade);
            slots.emit(self, cloud)?;
        }
        let water = (attributes >> 17) & 3;
        if water == 2 {
            let droplets = slots.available().min(17);
            let mut drop = sprite(GLOW_SPRITE, 8., 21);
            drop.position = position;
            drop.uv = Some([0., 192. / 256., 16. / 256., 208. / 256.]);
            drop.gravity = -0.98;
            drop.rgba = [50, 50, 63, 255];
            for _ in 0..droplets {
                let rise = (self.random() & 3) as f32 + 7.;
                drop.velocity = [
                    (self.random() & 7) as f32 - 3.,
                    (self.random() & 7) as f32 - 3.,
                    rise,
                ];
                slots.emit(self, drop.clone())?;
            }
        }
        if matches!(water, 1 | 2) && slots.available() > 0 {
            let mut ripple = RefractionPulse::ripple(position, born, 121);
            ripple.size = 20.;
            ripple.growth = 1.6;
            ripple.alpha = 224.;
            self.emit_refraction_in(ripple, &mut slots)?;
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn footstep_materials_combine_independently() {
        let sand = [1, 1, 1, 31];
        let dust = [60, 48, 34, 63];
        let snow = [60, 60, 60, 95];
        let ice = [17, 17, 48, 31];
        let droplet = [50, 50, 63, 255];
        for (material, colors, ripples) in [
            (0, vec![], 0),
            (1, vec![dust], 0),
            (4, vec![sand], 0),
            (5, vec![sand, dust], 0),
            (6, vec![sand, snow], 0),
            (8, vec![ice], 0),
            (10, vec![ice, snow], 0),
            (16, vec![], 1),
            (32, vec![droplet; 17], 1),
            (34, [vec![snow], vec![droplet; 17]].concat(), 1),
        ] {
            let mut world = GameWorld::default();
            world
                .emit_footstep(material << 13, [1., 2., 3.], [0.; 3])
                .unwrap();
            assert_eq!(
                world
                    .billboards
                    .values()
                    .map(|p| p.rgba)
                    .collect::<Vec<_>>(),
                colors
            );
            assert_eq!(world.refractions.len(), ripples);
        }
    }
}
