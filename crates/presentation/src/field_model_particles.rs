//! Model particles share field assets, but have separate instances and draw state.
use super::{
    draw_order::{DrawOrder, Layer},
    field_audit::{Applied, Request},
    field_effects::effect_rotation,
    field_view::{Art, State},
    materials::TitleSurface,
};
use crate::native::{MeshMaterial3d, SceneSample};
use bevy::prelude::*;
use resonance_events::effect::{Blend, SpriteOrientation};
use std::collections::BTreeSet;

pub(super) fn material(surface: &mut TitleSurface, blend: Blend) {
    surface.blend = Some(blend);
    surface.cull = resonance_content::CullFace::None;
    surface.depth_write = false;
    surface.clamp_color = true;
    surface.vertex_alpha = true;
}

#[derive(Component)]
pub(super) struct Part {
    handle: i32,
    resource: u32,
    index: usize,
    scene_roots: Vec<Entity>,
    /// A capture slot without a bound draw still owes a readiness acknowledgement.
    captures: Option<Vec<Entity>>,
    materials: Vec<Handle<TitleSurface>>,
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
            let materials = part.field_materials(&mut surfaces, |surface, _| {
                material(surface, particle.blend)
            });
            let (root, model) =
                part.spawn(&mut commands, (Transform::default(), Visibility::Hidden));
            let scene_roots = orientable_roots(&model, &mut commands);
            let mut captures = part
                .spec
                .materials
                .iter()
                .any(|m| m.image == resonance_content::SceneImage::Capture)
                .then(Vec::new);
            for (_, child, slot) in model.draws() {
                let spec = &part.spec.materials[slot];
                if spec.image == resonance_content::SceneImage::Capture {
                    captures.as_mut().unwrap().push(child);
                    commands.entity(child).insert(SceneSample {
                        vertex_color: spec.vertex_color,
                        ..default()
                    });
                } else {
                    commands.entity(child).insert((
                        MeshMaterial3d(materials[slot].clone()),
                        DrawOrder(Layer::ModelEffects(spec.draw_order), handle as usize, 0),
                    ));
                }
            }
            commands.entity(root).insert(Part {
                handle,
                resource: particle.resource,
                index,
                scene_roots,
                captures,
                materials,
            });
        }
    }
}

/// Reset the authored origin once. Rotating the scene beneath the particle
/// keeps its stretch on world axes and preserves multipart child transforms.
fn orientable_roots(model: &crate::model_asset::Instance, commands: &mut Commands) -> Vec<Entity> {
    let mut roots = Vec::new();
    for (node, &entity) in model.data.nodes.iter().zip(&model.nodes) {
        if node.particle_origin {
            commands.entity(entity).insert(Transform::IDENTITY);
        }
        if node.parent.is_none() {
            roots.push(entity);
        }
    }
    roots
}

fn orient_model_roots(
    roots: &[Entity],
    rotation: Quat,
    nodes: &mut Query<&mut Transform, Without<Part>>,
) {
    for &root in roots {
        if let Ok(mut transform) = nodes.get_mut(root) {
            transform.rotation = rotation;
        }
    }
}

#[allow(clippy::too_many_arguments)] // Shared assets and independent scene instances.
pub(super) fn sync(
    prediction: Option<Res<crate::field_view::Prediction>>,
    state: State,
    art: Res<Art>,
    mut commands: Commands,
    mut roots: Query<(Entity, &Part, &mut Transform, &mut Visibility)>,
    mut nodes: Query<&mut Transform, Without<Part>>,
    mut surfaces: ResMut<Assets<TitleSurface>>,
    mut applied: ResMut<Applied>,
    assets: Res<Assets<Mesh>>,
    mut samples: Query<(&Mesh3d, &mut SceneSample)>,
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
    for (entity, part, mut transform, mut visibility) in &mut roots {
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
        orient_model_roots(
            &part.scene_roots,
            effect_rotation(particle.orientation, [0.; 3], Default::default(), camera),
            &mut nodes,
        );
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
        *transform = pose;
        for handle in &part.materials {
            let mut material = surfaces
                .get_mut(handle)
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
        let mut visible = part.captures.is_none();
        if let Some(draws) = &part.captures {
            for &entity in draws {
                if let Ok((mesh, mut sample)) = samples.get_mut(entity)
                    && assets.contains(&mesh.0)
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
    use crate::test_support::TestApp;
    use bevy::transform::helper::TransformHelper;

    #[test]
    fn particle_placement_preserves_layout_and_stretches_on_world_axes() {
        for (rotation, expected) in [
            (Quat::IDENTITY, Vec3::new(13., 20., 30.)),
            (
                Quat::from_rotation_y(std::f32::consts::FRAC_PI_2),
                Vec3::new(10., 20., 18.),
            ),
        ] {
            let mut world = World::new();
            let scene = world.spawn_node(Transform::IDENTITY);
            let model = world.spawn_node((
                ChildOf(scene),
                bevy::gltf::GltfExtras { value: "{}".into() },
                Transform::from_xyz(100., 0., 0.).with_scale(Vec3::splat(3.)),
            ));
            let child = world.spawn_node((
                ChildOf(model),
                bevy::gltf::GltfExtras { value: "{}".into() },
                Transform::from_xyz(4., 0., 0.),
            ));
            let model = crate::model_asset::Instance::skeleton(&world, scene).unwrap();
            let particle = world
                .spawn_node(Transform::from_xyz(10., 20., 30.).with_scale(Vec3::new(0.5, 0.5, 2.)));
            let roots = world.run_once(move |mut commands: Commands| {
                commands.entity(scene).insert(ChildOf(particle));
                orientable_roots(&model, &mut commands)
            });
            world.run_once(move |mut nodes: Query<&mut Transform, Without<Part>>| {
                orient_model_roots(&roots, rotation, &mut nodes);
            });
            world.run_once(move |transforms: TransformHelper| {
                let transform = transforms.compute_global_transform(child).unwrap();
                assert!(
                    transform
                        .transform_point(Vec3::X * 2.)
                        .abs_diff_eq(expected, 0.0001)
                );
            });
        }
    }
}
