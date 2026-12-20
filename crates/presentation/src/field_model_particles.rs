//! Model particles share field assets, but have separate instances and draw state.
use super::{
    draw_order::{DrawOrder, Layer},
    field_audit::{Applied, Request},
    field_effects::effect_rotation,
    field_view::{Art, State},
    materials::{SurfaceKey, TitleSurface},
};
use crate::{
    model_asset::{Batch, Data},
    native::SceneSample,
};
use bevy::prelude::*;
use resonance_events::effect::SpriteOrientation;
use std::collections::BTreeSet;

#[derive(Component)]
pub(super) struct Part {
    handle: i32,
    resource: u32,
    index: usize,
    poses: Vec<ParticlePose>,
    /// A capture slot without a bound draw still owes a readiness acknowledgement.
    captures: bool,
}

pub(super) fn spawn(
    state: State,
    art: Res<Art>,
    mut commands: Commands,
    roots: Query<&Part>,
    mut surfaces: ResMut<Assets<TitleSurface>>,
) {
    if !art.ready {
        return;
    }
    let retained: BTreeSet<_> = roots.iter().map(|part| (part.handle, part.index)).collect();
    for (&handle, particle) in &state.events.world.effects.model_particles {
        let Some(parts) = art.models.get(&particle.resource) else {
            continue;
        };
        for (index, part) in parts.iter().enumerate() {
            if retained.contains(&(handle, index)) {
                continue;
            }
            let slots = part.field_materials(&mut surfaces, |surface, _| {
                SurfaceKey::from(&*surface)
                    .field(Some(particle.blend), false, true)
                    .apply(surface)
            });
            let data = &part.resolved().layout;
            let mut batch = Batch::sampled(data.clone(), slots);
            let captures = part
                .spec
                .materials
                .iter()
                .any(|m| m.image == resonance_content::SceneImage::Capture);
            for (slot, spec) in batch.slots.iter_mut().zip(&part.spec.materials) {
                if let Some(sample) = SceneSample::model(spec) {
                    slot.sample = Some(Box::new(sample));
                } else {
                    slot.order =
                        DrawOrder(Layer::ModelEffects(spec.draw_order), handle as usize, 0);
                }
            }
            commands.spawn((
                Visibility::Hidden,
                batch,
                Part {
                    handle,
                    resource: particle.resource,
                    index,
                    poses: data
                        .render
                        .iter()
                        .map(|&index| ParticlePose::bind(data, index))
                        .collect(),
                    captures,
                },
            ));
        }
    }
}

/// The scene root rotates beneath a particle's world-axis stretch. Reset the
/// authored origin, preserving the local transforms of its multipart children.
struct ParticlePose {
    root: Transform,
    local: GlobalTransform,
}

impl ParticlePose {
    fn bind(data: &Data, mut index: usize) -> Self {
        let mut local = GlobalTransform::IDENTITY;
        loop {
            let node = &data.nodes[index];
            let pose = if node.particle_origin {
                Transform::IDENTITY
            } else {
                node.transform
            };
            let Some(parent) = node.parent else {
                return Self { root: pose, local };
            };
            local = GlobalTransform::from(pose) * local;
            index = parent;
        }
    }
    fn sample(&self, pose: Transform, rotation: Quat) -> GlobalTransform {
        GlobalTransform::from(pose)
            * GlobalTransform::from(Transform {
                rotation,
                ..self.root
            })
            * self.local
    }
}

#[allow(clippy::too_many_arguments)] // Shared assets and independent scene instances.
pub(super) fn sync(
    prediction: Option<Res<crate::field_view::Prediction>>,
    state: State,
    art: Res<Art>,
    mut commands: Commands,
    mut roots: Query<(Entity, &Part, &mut Batch, &mut Visibility)>,
    mut surfaces: ResMut<Assets<TitleSurface>>,
    mut applied: ResMut<Applied>,
    assets: Res<Assets<Mesh>>,
    ready: Res<super::field_refraction::Ready>,
    views: Query<&Msaa, With<super::FieldCamera>>,
) {
    if !art.ready {
        return;
    }
    let world = &state.events.world;
    let camera = crate::field_view::prediction::view(world, prediction.as_deref()).rotation;
    let future = prediction
        .as_deref()
        .and_then(crate::field_view::Prediction::future);
    let capture_ready = ready.get()
        && views
            .single()
            .is_ok_and(|msaa| art.gpu == Some(msaa.samples()));
    let sample = |p: &resonance_events::model_particle::ModelParticle, brightness| {
        let transform = Transform {
            translation: Vec3::from_array(p.position),
            scale: Vec3::from_array(p.scale),
            rotation: effect_rotation(
                SpriteOrientation::World,
                p.rotation,
                Default::default(),
                camera,
            ),
        };
        let ambient = Vec4::from_array(p.rgba.map(f32::from));
        (
            transform,
            Vec3::splat(brightness).extend(ambient.w / 255.),
            ambient,
            Vec4::from_array(p.rgba.map(|v| f32::from(v) / 255.)) * Vec4::new(4., 4., 4., 1.),
        )
    };
    for (entity, part, mut batch, mut visibility) in &mut roots {
        let Some(particle) = world
            .effects
            .model_particles
            .get(&part.handle)
            .filter(|p| p.resource == part.resource)
        else {
            commands.entity(entity).despawn();
            continue;
        };
        *visibility = crate::field_view::visibility(world.tick >= particle.born);
        let request = Request::ModelParticle(part.handle, part.index);
        let rotation = effect_rotation(particle.orientation, [0.; 3], Default::default(), camera);
        let (mut pose, mut tint, mut ambient_color, mut capture) =
            sample(particle, world.brightness());
        if let Some((next, alpha)) = future
            && let Some(n) = next.effects.model_particles.get(&part.handle)
            && (n.born, n.resource) == (particle.born, particle.resource)
        {
            let (to, color, ambient, screen) = sample(n, next.brightness());
            pose = crate::sparse_animation::affine::interpolate(pose, to, alpha);
            tint = tint.lerp(color, alpha);
            ambient_color = ambient_color.lerp(ambient, alpha);
            capture = capture.lerp(screen, alpha);
        }
        let batch = &mut *batch;
        let matrices = &mut batch.transforms;
        for (&index, binding) in batch.data.render.iter().zip(&part.poses) {
            matrices[index] = binding.sample(pose, rotation);
        }
        for slot in &batch.slots {
            let mut material = surfaces
                .get_mut(&slot.material)
                .expect("retained model particle material");
            crate::materials::update_surface!(
                material,
                tint: tint,
                ambient_color: ambient_color,
                blend: Some(particle.blend),
            );
        }
        // Screen-sampling geometry bypasses ordinary surface bindings. Publish
        // the same particle endpoints and wait for a resident draw and camera.
        let mut visible = !part.captures;
        if part.captures {
            for draw in &batch.data.draws {
                if let Some(sample) = batch.slots[draw.slot.0].sample.as_mut()
                    && assets.contains(&draw.mesh)
                {
                    sample.tint = capture;
                    visible |= capture_ready;
                }
            }
        }
        applied.record([request], visible);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn particle_placement_preserves_layout_and_stretches_on_world_axes() {
        for (rotation, expected) in [
            (Quat::IDENTITY, Vec3::new(13., 20., 30.)),
            (
                Quat::from_rotation_y(std::f32::consts::FRAC_PI_2),
                Vec3::new(10., 20., 18.),
            ),
        ] {
            let model = crate::model_asset::Instance::skeleton(serde_json::json!([
                {"children":[1],"extras":{},"translation":[100,0,0],"scale":[3,3,3]},
                {"name":"emitter","extras":{},"translation":[4,0,0]}
            ]))
            .unwrap();
            let index = model.joint("emitter").unwrap().slot();
            let particle = Transform::from_xyz(10., 20., 30.).with_scale(Vec3::new(0.5, 0.5, 2.));
            let transform = ParticlePose::bind(&model.data, index).sample(particle, rotation);
            assert!(
                transform
                    .transform_point(Vec3::X * 2.)
                    .abs_diff_eq(expected, 0.0001)
            );
        }
    }
}
