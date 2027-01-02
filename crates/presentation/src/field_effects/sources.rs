//! Local emitters in field space. Use the same model pose, camera and fading
//! sprites as the visible frame, including a partially predicted tick.
use super::{ActorPart, BillboardEffect, Blend, GameWorld, Layer, Quad};
use crate::{
    field_view::{prediction::continuous_actor, save_point_for_actor},
    lighting::Lights,
};
use bevy::{
    camera::primitives::{Frustum, Sphere},
    prelude::*,
};
use resonance_content::effect::sprite::{
    ELECTRIC_ARC_SPRITE, ELECTRIC_SPARK_SPRITE, FLAME_PLUME_SPRITE, FLAME_SPRITE, GLOW_SPRITE,
    LIGHTNING_BOLT_SPRITE, ORB_SPRITE, WORLD_GLOW_SPRITE,
};

const FIRE: Vec3 = Vec3::new(1., 0.4, 0.11);

pub(crate) struct Collector {
    frustum: Option<Frustum>,
    brightness: f32,
    pub(super) result: Lights,
}

impl Collector {
    pub(super) fn new(camera: Transform, projection: Option<&Projection>, brightness: f32) -> Self {
        Self {
            frustum: projection.map(|p| p.compute_frustum(&camera.into())),
            brightness,
            result: Lights::default(),
        }
    }

    fn push(&mut self, position: Vec3, radius: f32, color: Vec3, intensity: f32) {
        // Test the whole reach of the light so a fire just outside the picture
        // still lights the visible wall. Distant rooms shouldn't fill the budget.
        let sphere = Sphere {
            center: position.into(),
            radius,
        };
        if self
            .frustum
            .as_ref()
            .is_none_or(|f| f.intersects_sphere(&sphere, true))
        {
            self.result.push(position, radius, color, intensity);
        }
    }

    pub(super) fn model(
        &mut self,
        world: &GameWorld,
        future: Option<(&GameWorld, f32)>,
        part: &ActorPart,
        origin: impl FnOnce() -> Option<Vec3>,
    ) {
        let Some(actor) = world.field_model_actor(part.actor) else {
            return;
        };
        let point = save_point_for_actor(world, part.actor).map(|(_, p)| p);
        if (point.is_none() && !actor.ring_station) || !part.current(actor) {
            return;
        }
        let pose = actor.field_model_pose();
        let Some(origin) = origin() else { return };
        let future = future.and_then(|(next, alpha)| {
            let target = next.field_model_actor(part.actor)?;
            continuous_actor(actor, target).then_some((next, target.field_model_pose(), alpha))
        });
        if let Some(point) = point {
            // The second pass and sealed variant share the circle's model.
            if !point.is_open(&world.event_flags) {
                return;
            }
            let mut glow = point.glow_scale;
            if let Some((next, _, alpha)) = future
                && let Some((_, target)) = save_point_for_actor(next, point.actor)
                && target.is_open(&next.event_flags)
            {
                glow += (target.glow_scale - glow) * alpha;
            }
            let glow = glow.clamp(0., 1.);
            self.push(
                origin + Vec3::Z * (30. + 35. * glow),
                220. + 90. * glow,
                Vec3::new(0.19, 0.53, 1.),
                self.brightness * f32::from(pose.opacity) / 255. * (0.50 + 0.58 * glow),
            );
        } else {
            // Match the floating halo in step_ring_stations. The station model
            // normally runs at opacity 64, with a much brighter additive core.
            let height =
                |w: &GameWorld| 150. + 10. * ((w.effect_tick % 360) as f32).to_radians().sin();
            let mut z = height(world);
            let mut tint = Vec3::from_array(pose.tint.map(f32::from));
            if let Some((next, target, alpha)) = future {
                z += (height(next) - z) * alpha;
                tint = tint.lerp(Vec3::from_array(target.tint.map(f32::from)), alpha);
            }
            self.push(
                origin + Vec3::Z * z,
                285.,
                Vec3::new(0.63, 0.83, 1.) * (tint / 64.).min(Vec3::ONE),
                self.brightness * (f32::from(pose.opacity) / 64.).min(1.) * 0.78,
            );
        }
    }

    /// A gated ambient fire can stop emitting while the last flames still
    /// fade. Anchor the light at its hearth and follow the strongest live layer.
    pub(crate) fn fire(&mut self, position: [f32; 3], size: f32, quads: &[(Layer, usize, Quad)]) {
        let strength = quads
            .iter()
            .filter(|(_, _, q)| q.visible())
            .map(|(_, _, q)| q.color[3] * (q.extents.x.abs() * 2. / size.max(1.)).min(1.))
            .fold(0., f32::max);
        self.push(
            Vec3::from_array(position) + Vec3::Z * (size * 0.55),
            (size * 5.).clamp(150., 320.),
            FIRE,
            self.brightness * strength * 0.92,
        );
    }

    pub(super) fn sprite(&mut self, effect: &BillboardEffect, tick: u32, quad: &Quad) {
        let diameter = (2. * quad.extents.x * (quad.extents.y + quad.extents.z))
            .abs()
            .sqrt();
        let rgb = Vec3::from_slice(&quad.color);
        let peak = rgb.max_element();
        if diameter < 12. || peak <= 0. {
            return;
        }
        // RGB includes the interpolated field fade and up to fourfold tint
        // overdrive. Saturated channels should still dim with the field.
        let energy = quad.color[3] * peak.min(self.brightness);
        let mut color = rgb / peak;
        let center =
            quad.center + quad.rotation * Vec3::Y * ((quad.extents.y - quad.extents.z) * 0.5);
        let gain = match effect.recipe {
            // Fire uses two cropped layers. Flame uses an actor-owned,
            // shrinking layer with a scripted tint. Both rise at constant
            // speed. Recover their common origin for one steady torch light.
            GLOW_SPRITE
                if effect.operation.is_none()
                    && effect.blend == Some(Blend::Additive)
                    && effect.velocity[2] > 0.
                    && (effect.uv.is_some()
                        || effect.owner.is_some() && effect.size_delta < 0.) =>
            {
                let age = tick.saturating_sub(effect.born) as f32;
                let hearth =
                    Vec3::from_array(effect.position) - Vec3::from_array(effect.velocity) * age;
                self.push(
                    hearth + Vec3::Z * 22.,
                    235.,
                    if effect.uv.is_some() { FIRE } else { color },
                    energy * (diameter / 48.).min(1.) * 0.92,
                );
                return;
            }
            // Traveling fireballs explicitly add their glow. Dust, rain and
            // smoke share the sprite without requesting additive blending.
            GLOW_SPRITE if effect.operation.is_some() || effect.blend == Some(Blend::Additive) => {
                if color.x > 0.9 && color.z < 0.2 {
                    color = FIRE;
                }
                0.9
            }
            FLAME_SPRITE | FLAME_PLUME_SPRITE => {
                color = color.lerp(FIRE, 0.65);
                0.95
            }
            ELECTRIC_ARC_SPRITE | ELECTRIC_SPARK_SPRITE | LIGHTNING_BOLT_SPRITE => {
                color = color.lerp(Vec3::new(0.46, 0.68, 1.), 0.35);
                1.1
            }
            WORLD_GLOW_SPRITE | ORB_SPRITE => 0.52,
            _ => return,
        };
        let radius = (105. + 2.1 * diameter).min(340.);
        self.push(
            center,
            radius,
            color,
            gain * energy * (diameter / 44.).min(1.),
        );
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use resonance_events::{Actor, SavePoint, effect::fire_sprites};

    #[test]
    fn only_the_open_circle_emits_even_when_an_actor_shares_its_model() {
        let mut world = GameWorld::default();
        for id in [1, 2] {
            world.insert_actor(id, Actor::new(7, [0.; 3]));
        }
        world.save_points.push(SavePoint {
            actor: 1,
            position: [0.; 3],
            resource: 7,
            born: 0,
            active: false,
            unlock_flag: Some(12),
            glow_scale: 0.08,
        });
        let count = |world: &GameWorld| {
            let mut lights = Collector::new(Transform::IDENTITY, None, 1.);
            for id in [1, 2] {
                let part = ActorPart::new(id, &world.actors[&id], 0, 0);
                lights.model(world, None, &part, || Some(Vec3::X * (id as f32 * 500.)));
            }
            lights.result.len()
        };
        assert_eq!(count(&world), 0);
        world.event_flags.insert(12);
        assert_eq!(count(&world), 1);
        world.actors.get_mut(&1).unwrap().opacity = 0;
        assert_eq!(count(&world), 0);
    }

    #[test]
    fn hearths_and_fireballs_light_the_field_while_smoke_stays_dark() {
        let mut lights = Collector::new(Transform::IDENTITY, None, 1.);
        let mut rng = 1;
        for (smoke, age, expected) in [(true, 0, 0), (false, 0, 1), (false, 44, 1)] {
            for mut sprite in fire_sprites([0.; 3], 0, 64., smoke, &mut rng) {
                if age >= sprite.lifetime {
                    continue;
                }
                for _ in 0..age {
                    sprite.step();
                }
                let quad = Quad::white(
                    Vec3::from_array(sprite.position),
                    sprite.size,
                    sprite.anchor,
                );
                if quad.visible() {
                    lights.sprite(&sprite, age, &quad);
                }
            }
            assert_eq!(lights.result.len(), expected);
        }

        // A fireball leaves stationary glows along its path, even after its
        // emitter retires. Only the explicit additive glow lights this point.
        let mut glow = BillboardEffect::default();
        glow.recipe = GLOW_SPRITE;
        let quad = Quad::white(Vec3::X * 500., [100.; 2], glow.anchor);
        lights.sprite(&glow, 0, &quad);
        assert_eq!(lights.result.len(), 1);
        glow.blend = Some(Blend::Additive);
        lights.sprite(&glow, 0, &quad);
        assert_eq!(lights.result.len(), 2);
    }
}
