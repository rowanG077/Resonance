//! Model particles share field assets, but have separate instances and draw state.
use super::{
    draw_order::{DrawOrder, Layer},
    field_audit::{Applied, Request},
    field_effects::effect_rotation,
    field_view::{Art, State},
    materials::TitleSurface,
};
use crate::native::MeshMaterial3d;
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
    captured: bool,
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
    for (&handle, particle) in &state.get().events.world.model_particles {
        let Some(parts) = art.models.get(&particle.resource) else {
            continue;
        };
        for (index, part) in parts.iter().enumerate() {
            if retained.contains(&(handle, index)) {
                continue;
            }
            let materials: Vec<_> = part
                .surfaces()
                .map(|mut surface| {
                    material(&mut surface, particle.blend);
                    surfaces.add(surface)
                })
                .collect();
            let (root, model) =
                part.spawn(&mut commands, (Transform::default(), Visibility::Hidden));
            let scene_roots = orientable_roots(&model, &mut commands);
            for (_, child, slot) in model.draws() {
                let spec = &part.spec.materials[slot];
                if spec.image == resonance_content::SceneImage::Capture {
                    commands.entity(child).insert((
                        super::field_capture::Part {
                            request: Request::ModelParticle(handle, index),
                            particle: handle,
                            vertex_color: spec.vertex_color,
                        },
                        crate::native::SceneSample::default(),
                    ));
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
                captured: part
                    .spec
                    .materials
                    .iter()
                    .any(|m| m.image == resonance_content::SceneImage::Capture),
                materials,
            });
        }
    }
}

pub(super) fn retire(world: &mut World) {
    let roots: Vec<_> = world
        .query_filtered::<Entity, With<Part>>()
        .iter(world)
        .collect();
    for root in roots {
        world.despawn(root);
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
) {
    if !art.ready {
        return;
    }
    let world = &state.get().events.world;
    let camera = world
        .field_camera
        .as_ref()
        .map_or(Quat::IDENTITY, |camera| {
            prediction
                .as_ref()
                .map_or_else(
                    || super::field_view::camera_transform(camera),
                    |p| p.camera_transform(camera),
                )
                .rotation
        });
    for (entity, part, mut transform, mut visibility) in &mut roots {
        let Some(particle) = world
            .model_particles
            .get(&part.handle)
            .filter(|p| p.resource == part.resource)
        else {
            commands.entity(entity).despawn();
            continue;
        };
        *visibility = if world.tick >= particle.born {
            Visibility::Inherited
        } else {
            Visibility::Hidden
        };
        let request = Request::ModelParticle(part.handle, part.index);
        orient_model_roots(
            &part.scene_roots,
            effect_rotation(particle.orientation, [0.; 3], Default::default(), camera),
            &mut nodes,
        );
        transform.translation = Vec3::from_array(particle.position);
        transform.scale = Vec3::from_array(particle.scale);
        transform.rotation = effect_rotation(
            SpriteOrientation::World,
            particle.rotation,
            Default::default(),
            camera,
        );
        let brightness = world.brightness();
        let mut tint = Vec4::new(
            brightness,
            brightness,
            brightness,
            f32::from(particle.rgba[3]) / 255.,
        );
        let mut ambient_color = Vec4::from_array(particle.rgba.map(f32::from));
        if let Some((n, w, a)) = prediction.as_ref().and_then(|p| {
            let w = &p.field()?.events.world;
            let n = w.model_particles.get(&part.handle)?;
            (n.born == particle.born && n.resource == particle.resource).then_some((n, w, p.alpha))
        }) {
            transform.translation = transform.translation.lerp(Vec3::from_array(n.position), a);
            transform.scale = transform.scale.lerp(Vec3::from_array(n.scale), a);
            transform.rotation = transform.rotation.slerp(
                effect_rotation(
                    SpriteOrientation::World,
                    n.rotation,
                    Default::default(),
                    camera,
                ),
                a,
            );
            tint = tint.lerp(
                Vec3::splat(w.brightness()).extend(f32::from(n.rgba[3]) / 255.),
                a,
            );
            ambient_color = ambient_color.lerp(Vec4::from_array(n.rgba.map(f32::from)), a);
        }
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
        if !part.captured {
            applied.ack(request);
        } else {
            applied.loading(request);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use bevy::{ecs::system::RunSystemOnce, transform::helper::TransformHelper};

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
            let scene = world.spawn(Transform::IDENTITY).id();
            let model = world
                .spawn((
                    ChildOf(scene),
                    bevy::gltf::GltfExtras { value: "{}".into() },
                    Transform::from_xyz(100., 0., 0.).with_scale(Vec3::splat(3.)),
                ))
                .id();
            let child = world
                .spawn((
                    ChildOf(model),
                    bevy::gltf::GltfExtras { value: "{}".into() },
                    Transform::from_xyz(4., 0., 0.),
                ))
                .id();
            let model = crate::model_asset::Instance::skeleton(&world, scene).unwrap();
            let particle = world
                .spawn(Transform::from_xyz(10., 20., 30.).with_scale(Vec3::new(0.5, 0.5, 2.)))
                .id();
            let roots = world
                .run_system_once(move |mut commands: Commands| {
                    commands.entity(scene).insert(ChildOf(particle));
                    orientable_roots(&model, &mut commands)
                })
                .unwrap();
            world
                .run_system_once(move |mut nodes: Query<&mut Transform, Without<Part>>| {
                    orient_model_roots(&roots, rotation, &mut nodes);
                })
                .unwrap();
            world
                .run_system_once(move |transforms: TransformHelper| {
                    let transform = transforms.compute_global_transform(child).unwrap();
                    assert!(
                        transform
                            .transform_point(Vec3::X * 2.)
                            .abs_diff_eq(expected, 0.0001)
                    );
                })
                .unwrap();
        }
    }
}
