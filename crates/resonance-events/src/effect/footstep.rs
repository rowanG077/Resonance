//! Ground contact effects selected by the supporting surface.
use super::{
    BILLBOARD_LIMIT, BillboardEffect, Blend, Fade, GLOW_SPRITE, RefractionImage, RefractionPulse,
    RotationOrder, STATION_GLOW_SPRITE, SpriteOrientation,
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
        let mut room = BILLBOARD_LIMIT.saturating_sub(
            self.billboards.values().filter(|p| p.alive(born)).count()
                + self.refractions.values().filter(|p| p.alive(born)).count(),
        );
        let print = (attributes >> 15) & 3;
        if print != 0 && room > 0 {
            let lifetime = 301;
            let mut mark = BillboardEffect {
                recipe: STATION_GLOW_SPRITE,
                orientation: SpriteOrientation::World,
                rotation,
                rotation_order: RotationOrder::Yxz,
                position,
                size: [30., 50.],
                rgba: [17, 17, 48, 31],
                born,
                lifetime,
                fade: Fade::tail(lifetime),
                ..Default::default()
            };
            if print != 2 {
                mark.blend = Some(Blend::Alpha);
                mark.uv = Some([0., 0., 0.25, 0.25]);
                mark.rgba = if print == 1 {
                    [1, 1, 1, 31]
                } else {
                    [27, 15, 15, 111]
                };
            }
            self.emit_billboard(mark)?;
            room -= 1;
        }
        let dust = (attributes >> 13) & 3;
        if dust != 0 && room > 0 {
            let sandy = dust == 1;
            let size = 50. + (self.random() & 15) as f32;
            let (rgba, lifetime, fade) = if sandy {
                ([60, 48, 34, 63], 61, -17. / 16.)
            } else {
                ([60, 60, 60, 95], 121, -12. / 16.)
            };
            self.emit_billboard(BillboardEffect {
                recipe: GLOW_SPRITE,
                uv: Some([0., 0.25, 0.25, 0.5]),
                position,
                velocity: [0., 0., 0.1],
                angular_velocity: [0., 0., if self.effect_tick & 1 == 0 { -3. } else { 3. }],
                size: [size; 2],
                size_delta: 1.,
                rgba,
                born,
                lifetime,
                fade: Fade::Linear(fade),
                ..Default::default()
            })?;
            room -= 1;
        }
        let water = (attributes >> 17) & 3;
        if water == 2 {
            let droplets = room.min(17);
            room -= droplets;
            for _ in 0..droplets {
                let rise = (self.random() & 3) as f32 + 7.;
                let velocity = [
                    (self.random() & 7) as f32 - 3.,
                    (self.random() & 7) as f32 - 3.,
                    rise,
                ];
                self.emit_billboard(BillboardEffect {
                    recipe: GLOW_SPRITE,
                    uv: Some([0., 192. / 256., 16. / 256., 208. / 256.]),
                    position,
                    size: [8.; 2],
                    velocity,
                    gravity: -0.98,
                    rgba: [50, 50, 63, 255],
                    born,
                    lifetime: 21,
                    fade: Fade::tail(21),
                    ..Default::default()
                })?;
            }
        }
        if matches!(water, 1 | 2) && room > 0 {
            self.emit_refraction(RefractionPulse {
                draw_order: 0,
                operation: None,
                owner: None,
                image: RefractionImage::Ripple,
                palette: 0,
                tint: [None; 3],
                orientation: SpriteOrientation::World,
                rotation: [0.; 3],
                rotation_order: RotationOrder::default(),
                angular_velocity: [0.; 3],
                position,
                velocity: [0.; 3],
                speed: 0.,
                normalize_velocity: false,
                born,
                lifetime: 121,
                size: 20.,
                growth: 1.6,
                alpha: 224.,
                fade: Fade::tail(121),
            })?;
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
