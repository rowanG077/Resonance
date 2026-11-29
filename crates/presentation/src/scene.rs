use super::{Events, draw_order::DrawOrder, materials::TitleSurface, model_asset::Part};
use anyhow::Result;
use bevy::prelude::*;
use resonance_content::field::{
    FieldTextureAnimation, MODEL_DRAW_SPAN, SCENERY_RESOURCE_BASE, scenery_actor,
};
use resonance_content::{ANIMATION_HZ, TextureBinding, TextureWrap};
use std::sync::Arc;

pub(crate) mod residency;

/// Both observers render real scenes headlessly. Each chooses its own backend,
/// frame pacing and pipeline synchronization before installing scene systems.
pub(super) fn capture_app(
    app: &mut App,
    root: &std::path::Path,
    files: &Arc<resonance_content::prepared::Files>,
    resolution: crate::Resolution,
    plugins: bevy::app::PluginGroupBuilder,
    step: std::time::Duration,
) {
    crate::loading::install(app, files.library());
    *app.world()
        .resource::<crate::loading::Resident>()
        .files
        .write()
        .unwrap() = Some(files.clone());
    app.add_plugins(
        plugins
            .set(AssetPlugin {
                file_path: root.to_string_lossy().into_owned(),
                ..default()
            })
            .set(WindowPlugin {
                primary_window: None,
                exit_condition: bevy::window::ExitCondition::DontExit,
                ..default()
            })
            .disable::<bevy::winit::WinitPlugin>()
            .disable::<bevy::gilrs::GilrsPlugin>(),
    )
    .add_plugins(bevy::app::ScheduleRunnerPlugin::run_loop(step))
    .add_plugins((
        crate::materials::install_surface_material,
        crate::materials::install_output_materials,
    ))
    .init_resource::<SampledImages>()
    .insert_resource(crate::display::Display(resolution));
}

#[derive(Component)]
pub(super) struct AnimatedPart {
    index: usize,
    clip: super::sparse_animation::Clip<(bevy::ecs::change_detection::Tick, Option<u64>)>,
}

/// Every title scene instance, including static parts sharing the same GLB.
#[derive(Component)]
pub(super) struct PartRoot;

/// Keep the title scene for a return to the menu, but take its meshes and
/// skins out of per-frame rendering and bounds queries during gameplay.
#[derive(Resource)]
struct SuspendedTitle(residency::Dormant<TitleSurface>);

pub(super) fn suspend_title(world: &mut World) {
    if world.contains_resource::<SuspendedTitle>() {
        return;
    }
    let roots = world
        .query_filtered::<Entity, With<PartRoot>>()
        .iter(world)
        .collect::<Vec<_>>();
    let dormant = residency::Dormant::suspend(world, roots.into_iter());
    world.insert_resource(SuspendedTitle(dormant));
}

pub(super) fn resume_title(world: &mut World) {
    world.insert_resource(super::TitleActive);
    if let Some(title) = world.remove_resource::<SuspendedTitle>() {
        title.0.resume(world);
    }
}

struct TitlePart {
    art: Part,
    root: Entity,
    resource: u32,
    texture_actor: i32,
    order: u32,
    materials: Vec<Handle<TitleSurface>>,
    bound: bool,
}

#[derive(Resource, Default)]
pub(super) struct FieldAssets {
    parts: Vec<TitlePart>,
    pub ready: bool,
    texture_animations: Vec<FieldTextureAnimation>,
}

impl FieldAssets {
    pub fn load<'a>(
        &mut self,
        scene: &'a resonance_content::field::FieldAssets,
        events: &resonance_events::EventRuntime,
        server: &AssetServer,
        commands: &mut Commands,
    ) {
        self.texture_animations
            .clone_from(&scene.texture_animations);
        let mut actors: Vec<_> = scene
            .actors
            .iter()
            .flat_map(|model| {
                let actor = events
                    .world
                    .actors
                    .iter()
                    .find(|(_, actor)| actor.model_resource() == Some(model.resource))
                    .map_or(i32::MAX, |(&id, _)| id);
                model
                    .parts
                    .iter()
                    .map(move |part| (model.resource, actor, part))
            })
            .collect();
        actors.sort_by_key(|(_, actor, _)| *actor);
        let scenery = |part: &'a resonance_content::ScenePart| {
            (
                SCENERY_RESOURCE_BASE + u32::from(part.resource),
                scenery_actor(part.resource),
                part,
            )
        };
        let parts = scene
            .parts
            .iter()
            .filter(|part| part.resource != 2)
            .map(scenery)
            .chain(actors)
            .chain(
                scene
                    .parts
                    .iter()
                    .filter(|part| part.resource == 2)
                    .map(scenery),
            );
        let loads = super::loading::LoadTasks::default();
        for (order, (resource, texture_actor, part)) in parts.enumerate() {
            let root = commands
                .spawn((
                    PartRoot,
                    Transform::from_translation(Vec3::from_array(part.translation)),
                ))
                .id();
            self.parts.push(TitlePart {
                art: Part::load(part.clone(), server, &loads),
                root,
                resource,
                texture_actor,
                order: order as u32 * MODEL_DRAW_SPAN,
                materials: Vec::new(),
                bound: false,
            });
        }
    }
}

pub(super) fn animate_field(
    events: Option<Res<Events>>,
    field: Res<FieldAssets>,
    prediction: Option<Res<crate::field_view::Prediction>>,
    mut roots: Query<(Entity, &mut AnimatedPart)>,
    mut transforms: Query<&mut Transform>,
    mut affine: ResMut<super::sparse_animation::affine::Locals>,
    mut visibility: Query<&mut Visibility>,
) {
    let Some(events) = events else { return };
    for (root, mut animation) in &mut roots {
        let part = &field.parts[animation.index];
        let spec = &part.art.spec;
        let mut visibility = visibility.get_mut(root).unwrap();
        let (clip, elapsed) = if spec.autoplay {
            (0, events.0.tick() as f32 / ANIMATION_HZ)
        } else {
            let Some(actor) = events.0.world.actor_for_resource(part.resource) else {
                *visibility = Visibility::Hidden;
                continue;
            };
            *visibility = if actor.visible {
                Visibility::Inherited
            } else {
                Visibility::Hidden
            };
            transforms.get_mut(root).unwrap().translation = Vec3::from_array(actor.position);
            let Some(animation) = &actor.animation else {
                continue;
            };
            let clip = spec
                .clips
                .iter()
                .position(|c| c.resource_slot == animation.slot)
                .expect("validated event animation slot");
            let sampled = animation.sample(
                events.0.tick(),
                1,
                spec.clips[clip].duration_seconds * ANIMATION_HZ,
            ) / ANIMATION_HZ;
            (clip, sampled)
        };
        let duration = spec.clips[clip].duration_seconds;
        let time_at = |elapsed: f32| {
            if spec.autoplay && elapsed > duration {
                let phase = elapsed % duration;
                if phase == 0. { duration } else { phase }
            } else {
                elapsed.min(duration)
            }
        };
        let future = prediction
            .as_ref()
            .and_then(|p| p.title().map(|(_, e)| (e, p.alpha)))
            .and_then(|(next, alpha)| {
                let elapsed = if spec.autoplay {
                    next.tick() as f32 / ANIMATION_HZ
                } else {
                    let current = events.0.world.actor_for_resource(part.resource)?;
                    let actor = next.world.actor_for_resource(part.resource)?;
                    if current.instance != actor.instance || current.visible != actor.visible {
                        return None;
                    }
                    let mut transform = transforms.get_mut(root).ok()?;
                    transform.translation = Vec3::from_array(current.position)
                        .lerp(Vec3::from_array(actor.position), alpha);
                    let a = current.animation.as_ref()?;
                    let b = actor.animation.as_ref()?;
                    if (a.source, a.resource, a.slot, a.start_tick)
                        != (b.source, b.resource, b.slot, b.start_tick)
                    {
                        return None;
                    }
                    b.sample(next.tick(), 1, duration * ANIMATION_HZ) / ANIMATION_HZ
                };
                Some((time_at(elapsed), alpha))
            });
        let time = time_at(elapsed);
        let key = (
            events.last_changed(),
            future.map(|_| prediction.as_ref().unwrap().counts()[0]),
        );
        let motion = part.art.motions[clip].as_ref();
        let (target, alpha) = future.unwrap_or((time, 0.));
        animation
            .clip
            .sample(key, || [(motion, time), (motion, target)])
            .expect("validated title animation must evaluate");
        animation.clip.apply(alpha, &mut transforms, &mut affine);
    }
}

mod sampled;
#[cfg(test)]
#[path = "scene/sampled_tests.rs"]
mod sampled_tests;
pub(super) use sampled::install as install_sampled_images;
pub(super) use sampled::{SampledImages, sampled_image};

#[allow(clippy::too_many_arguments)]
pub(super) fn prepare_field(
    mut field: ResMut<FieldAssets>,
    mut commands: Commands,
    mut surfaces: ResMut<Assets<TitleSurface>>,
    mut assets: super::model_asset::ModelAssets,
    mut exit: crate::diagnostics::Fatal,
) {
    if field.ready {
        return;
    }
    let result = (|| -> Result<bool> {
        let mut ready = true;
        for (index, part) in field.parts.iter_mut().enumerate() {
            if part.bound {
                continue;
            }
            if !part.art.resolve(&mut assets)? {
                ready = false;
                continue;
            }
            // The title retains its own lighting, tint and culling defaults.
            part.materials = part.art.materials(|_, _, surface| {
                surfaces.add(TitleSurface {
                    color: surface.color,
                    sampling: surface.sampling,
                    multiply: surface.multiply,
                    vertex_color: surface.vertex_color,
                    alpha_cutoff: surface.alpha_cutoff,
                    blend: surface.blend,
                    depth_write: surface.depth_write,
                    ..default()
                })
            });
            let instance = part.art.instantiate(&mut commands, part.root);
            if !part.art.spec.clips.is_empty() {
                commands.entity(part.root).insert(AnimatedPart {
                    index,
                    clip: instance.binding(part.art.spec.bone_names.len())?.clip(),
                });
            }
            instance.bind_materials(&mut commands, &part.materials, |mut draw, _, slot| {
                let order = part.order + part.art.spec.materials[slot].draw_order % MODEL_DRAW_SPAN;
                draw.insert(DrawOrder(crate::draw_order::Layer::Scene(order), 0, 0));
            });
            part.bound = true;
        }
        Ok(ready)
    })();
    match result {
        Ok(ready) => field.ready = ready,
        Err(error) => exit.fail("title field preparation", error),
    }
}

/// Resolve each authored track once per part. Several texture stages and
/// materials can share a track, and multiple tracks can add to one stage.
#[derive(Default)]
pub(super) struct TextureTracks(Vec<(i32, [f32; 2])>);

impl TextureTracks {
    pub fn sample(
        &mut self,
        animations: &[FieldTextureAnimation],
        actor: i32,
        world: &resonance_events::GameWorld,
        future: Option<(&resonance_events::GameWorld, f32)>,
    ) {
        self.0.clear();
        for (index, animation) in animations.iter().enumerate() {
            if animation.actor.resolve(&world.texture_bindings) != actor {
                continue;
            }
            let Some(current) = world.texture_animation_states.get(index) else {
                continue;
            };
            let texture = animation.texture.resolve(&world.texture_bindings);
            let next = future.and_then(|(world, alpha)| {
                Some((world.texture_animation_states.get(index)?, alpha))
            });
            self.0
                .push((texture, current.render_offset(&animation.motion, next)));
        }
    }

    pub fn offset(&self, binding: &TextureBinding, mut uv: [f32; 2]) -> [f32; 2] {
        for &(texture, offset) in &self.0 {
            if binding.texture as i32 == texture {
                uv[0] += offset[0];
                uv[1] += offset[1];
            }
        }
        binding.scaled(uv)
    }
}

pub(super) fn update_materials(
    events: Option<Res<Events>>,
    prediction: Option<Res<crate::field_view::Prediction>>,
    field: Res<FieldAssets>,
    mut surfaces: ResMut<Assets<TitleSurface>>,
    mut tracks: Local<TextureTracks>,
) {
    let Some(events) = events else { return };
    let world = &events.0.world;
    let future = prediction
        .as_ref()
        .and_then(|p| Some((&p.title()?.1.world, p.alpha)));
    for part in &field.parts {
        tracks.sample(&field.texture_animations, part.texture_actor, world, future);
        let depth_write = world
            .actor_for_resource(part.resource)
            .is_none_or(|actor| actor.depth_write);
        for (handle, spec) in part.materials.iter().zip(&part.art.spec.materials) {
            let Some(mut surface) = surfaces.get_mut(handle) else {
                continue;
            };
            let [a, b] = [&spec.color, &spec.multiply].map(|binding| {
                binding
                    .as_ref()
                    .map_or([0.; 2], |b| tracks.offset(b, [0.; 2]))
            });
            crate::materials::update_surface!(
                surface,
                depth_write: spec.depth_write && depth_write,
                uv_offsets: Vec4::new(a[0], a[1], b[0], b[1]),
            );
        }
    }
}

#[cfg(test)]
#[path = "scene/animation_tests.rs"]
mod animation_tests;
