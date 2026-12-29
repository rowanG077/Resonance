//! A scripted viewport is one transparent 3D pass and a quad at the command's
//! position in the menu. Actor clocks and material instances belong to this
//! viewport. Only immutable model data is shared with the battle renderer.
use crate::{
    battle_audio::Preview,
    battle_view::menu_actor::{Actor, Renderer},
    field_view::{Failures, Prediction},
    gpu_prepare::{Report, Shared},
    loading::Task,
    model_preview::material::{Composite, Transition},
    native::{MeshMaterial2d, Offscreen},
};
use anyhow::{Context as ContextExt, Result, ensure};
use bevy::{
    camera::{
        RenderTarget, ScalingMode,
        visibility::{NoFrustumCulling, RenderLayers},
    },
    image::ImageSampler,
    prelude::*,
    render::{render_resource::TextureFormat, sync_world::MainEntity},
};
use resonance_content::characters;
use resonance_events::party::Party;
use resonance_game::{
    battle::encounter::{
        Common,
        preview::{ARTE_HEIGHT, Appearance, Prepared, Story},
    },
    menu::{Menu, script},
};
use std::{
    collections::{BTreeMap, HashSet},
    sync::{Arc, atomic::Ordering},
};

const LAYER: usize = 34;
const MAX_LOADS: usize = 2;

pub(super) fn install(app: &mut App) {
    let draws = Shared::new(app.world());
    app.insert_resource(Viewer { draws, ..default() })
        .add_systems(Update, layout.after(crate::field_view::FieldPreparation))
        .add_systems(
            PostUpdate,
            // Battle poses already contain world matrices. Install them after
            // transform propagation, in time for inherited visibility and extraction.
            publish
                .after(crate::battle::PublishBattle)
                .after(bevy::transform::TransformSystems::Propagate)
                .before(bevy::asset::AssetEventSystems)
                .before(bevy::camera::visibility::VisibilitySystems::VisibilityPropagate)
                .run_if(active),
        );
}

#[derive(Resource, Default)]
pub(crate) struct Viewer {
    viewport: Option<Viewport>,
    common: Option<Arc<Common>>,
    actors: BTreeMap<characters::Key, Member>,
    draws: Shared,
    error: Option<String>,
}

struct Member {
    appearance: Appearance,
    arte: Option<script::Performance>,
    state: State,
}

enum State {
    Queued,
    Loading(Task<(Prepared, Preview)>),
    Present(Box<Actor>),
    Failed(String),
}

impl Member {
    fn retire(&mut self, renderer: &mut Renderer) {
        if let State::Present(actor) = std::mem::replace(&mut self.state, State::Queued) {
            actor.release(renderer);
        }
    }

    fn prepare(
        &mut self,
        common: &Arc<Common>,
        renderer: &mut Renderer,
        loading: &mut usize,
    ) -> Result<()> {
        match &self.state {
            State::Queued if *loading < MAX_LOADS => {
                let appearance = self.appearance.clone();
                let arte = self.arte.clone();
                let shared = common.clone();
                let cache = renderer
                    .resident
                    .as_ref()
                    .context("missing preview cache")?
                    .cache
                    .clone();
                self.state = State::Loading(Task::spawn(
                    format!("menu actor {}", appearance.who),
                    move |stop| {
                        let cancelled = || stop.load(Ordering::Relaxed);
                        let Some(action) = arte else {
                            return Ok((
                                Prepared::load(&shared, &appearance, &cancelled)?,
                                Preview::default(),
                            ));
                        };
                        let prepared = Prepared::load_arte(
                            &shared,
                            &appearance,
                            &action.key,
                            action.opponent.as_ref(),
                            &cancelled,
                        )?;
                        let audio = Preview::prepare(
                            &shared,
                            &prepared.audio,
                            &mut cache.lock().unwrap().audio,
                            &cancelled,
                        )?;
                        Ok((prepared, audio))
                    },
                )?);
                *loading += 1;
            }
            State::Loading(task) => {
                if let Some(result) = task.poll()? {
                    *loading -= 1;
                    let (prepared, audio) = result?;
                    self.state =
                        State::Present(Box::new(Actor::load(prepared, audio, renderer, LAYER)?));
                }
            }
            _ => {}
        }
        Ok(())
    }
}

// The battle editor borrows a transaction draft while the field menu
// has its own checkpoint. Both submit the same scene display list.
struct Visit<'a> {
    menu: &'a Menu,
    party: &'a Party,
    story: Option<Story<'a>>,
    tick: u32,
}
fn visit<'a>(
    session: Option<&'a crate::new_game::Session>,
    battle: Option<&'a crate::battle::Owner>,
) -> Option<Visit<'a>> {
    if let Some(owner) = battle {
        let (menu, party, tick) = owner.menu_editor()?;
        return Some(Visit {
            menu,
            party,
            story: session.map(|s| Story::Live(s.events())),
            tick,
        });
    }
    let menu = session?.menu()?;
    let progress = menu.checkpoint.as_ref()?.progress();
    Some(Visit {
        menu,
        party: &progress.party,
        story: Some(Story::Checkpoint(progress)),
        tick: menu.tick,
    })
}

struct Viewport {
    camera: Entity,
    quad: Entity,
    composite: Handle<Composite>,
    size: Vec2,
    pixels: UVec2,
}

impl Viewport {
    fn target(pixels: UVec2) -> Image {
        let mut target =
            Image::new_target_texture(pixels.x, pixels.y, TextureFormat::Bgra8Unorm, None);
        target.sampler = ImageSampler::linear();
        target
    }

    fn projection(size: Vec2) -> Projection {
        Projection::Orthographic(OrthographicProjection {
            near: 1.,
            far: 20_000.,
            scaling_mode: ScalingMode::Fixed {
                width: size.x,
                height: size.y,
            },
            ..OrthographicProjection::default_3d()
        })
    }

    fn create(
        size: Vec2,
        pixels: UVec2,
        commands: &mut Commands,
        images: &mut Assets<Image>,
        meshes: &mut Assets<Mesh>,
        composites: &mut Assets<Composite>,
    ) -> Self {
        let image = images.add(Self::target(pixels));
        let camera = commands
            .spawn((
                Camera3d::default(),
                Msaa::Off,
                Camera {
                    order: -11,
                    clear_color: ClearColorConfig::Custom(Color::NONE),
                    ..default()
                },
                Offscreen,
                RenderLayers::layer(LAYER),
                RenderTarget::Image(image.clone().into()),
                Self::projection(size),
                Transform::from_xyz(0., 0., 10_000.),
            ))
            .id();
        let composite = composites.add(Composite {
            image,
            opacity: 1.,
            ..default()
        });
        let quad = commands
            .spawn((
                Mesh2d(meshes.add(Rectangle::new(1., 1.))),
                MeshMaterial2d(composite.clone()),
                NoFrustumCulling,
            ))
            .id();
        Self {
            camera,
            quad,
            composite,
            size,
            pixels,
        }
    }

    fn present(
        &self,
        transition: Transition,
        had_frame: bool,
        composites: &mut Assets<Composite>,
        images: &mut Assets<Image>,
        commands: &mut Commands,
    ) {
        let composite = composites.get(&self.composite).unwrap();
        // Freeze the last rendered image before resizing or clearing its target.
        // This history belongs only to the viewport, even over a paused battle.
        if transition != composite.transition {
            let mut composite = composites.get_mut(&self.composite).unwrap();
            if transition.dissolve == 0 {
                composite.previous = None;
            } else if composite.transition.dissolve == 0 && had_frame {
                let next = images.add(Self::target(self.pixels));
                composite.previous = Some(std::mem::replace(&mut composite.image, next.clone()));
                commands
                    .entity(self.camera)
                    .insert(RenderTarget::Image(next.into()));
            }
            composite.transition = transition;
        }
        // Mutably borrowing an unchanged image would replace the GPU texture.
        let target = &composites.get(&self.composite).unwrap().image;
        if images.get(target).unwrap().size() != self.pixels {
            images
                .get_mut(target)
                .unwrap()
                .resize(bevy::render::render_resource::Extent3d {
                    width: self.pixels.x,
                    height: self.pixels.y,
                    depth_or_array_layers: 1,
                });
        }
    }
}

fn placement(rect: [f32; 4], offset: Vec2, depth: f32) -> Transform {
    let [x, y, w, h] = rect;
    let [left, top, width, height] =
        crate::choice_cursor::overlay_rect([x + offset.x, y + offset.y, w, h]);
    Transform::from_xyz(left + width * 0.5 - 320., 240. - top - height * 0.5, depth)
        .with_scale(Vec3::new(width, height, 1.))
}

#[allow(clippy::too_many_arguments)]
fn layout(
    mut commands: Commands,
    mut viewer: ResMut<Viewer>,
    live: Option<Res<crate::new_game::Session>>,
    battle: Option<Res<crate::battle::Owner>>,
    prediction: Res<Prediction>,
    display: Res<crate::display::Display>,
    mut images: ResMut<Assets<Image>>,
    mut meshes: ResMut<Assets<Mesh>>,
    mut composites: ResMut<Assets<Composite>>,
) {
    let menu = visit(live.as_deref(), battle.as_deref()).map(|view| view.menu);
    let Some((menu, current)) = menu.and_then(|m| Some((m, m.script_frame()?.viewport()?))) else {
        if let Some(surface) = viewer.viewport.take() {
            commands.entity(surface.camera).try_despawn();
            commands.entity(surface.quad).try_despawn();
            *viewer.draws.0.lock().unwrap() = Report::default();
            viewer.error = None;
        }
        return;
    };
    let mut offset = Vec2::from_array(current.offset);
    let mut opacity = 1.;
    if current.panel {
        let mut fade = f32::from(menu.foreground_fade());
        if battle.is_none()
            && let Some(next) = prediction.menu()
            && next.script_instance() == menu.script_instance()
            && let Some(predicted) = next
                .script_frame()
                .and_then(script::Frame::viewport)
                .filter(|s| s.panel && s.scene.name == current.scene.name)
        {
            offset = offset.lerp(Vec2::from_array(predicted.offset), prediction.alpha);
            fade += (f32::from(next.foreground_fade()) - fade) * prediction.alpha;
        }
        opacity -= fade / 255.;
    }
    let (depth, layer) = if battle.is_some() {
        (
            crate::field_ui::battle_script_scene_depth(current.panel, current.command),
            crate::battle_view::LAYER,
        )
    } else {
        (
            crate::field_ui::script_scene_depth(current.panel, current.command),
            0,
        )
    };
    let transform = placement(current.scene.rect, offset, depth);
    let size = transform.scale.truncate();
    let resolution = display.0;
    let pixels = (size / resolution.ui_size()
        * Vec2::new(resolution.width as f32, resolution.height as f32))
    .round()
    .max(Vec2::ONE)
    .as_uvec2();
    let surface = viewer.viewport.get_or_insert_with(|| {
        Viewport::create(
            size,
            pixels,
            &mut commands,
            &mut images,
            &mut meshes,
            &mut composites,
        )
    });
    surface.pixels = pixels;
    if composites.get(&surface.composite).unwrap().opacity != opacity {
        composites.get_mut(&surface.composite).unwrap().opacity = opacity;
    }
    if surface.size != size {
        commands
            .entity(surface.camera)
            .insert(Viewport::projection(size));
        surface.size = size;
    }
    commands
        .entity(surface.quad)
        .insert_if_neq(transform)
        .insert_if_neq(RenderLayers::layer(layer));
}

// Match the overlay's two coordinate grids. Model units are uniform, retaining
// the authored differences in height. Tilting about the feet keeps the floor
// line in place and makes a positive depth step towards the viewer visible.
fn actor_matrix(size: Vec2, count: usize, actor: &script::Actor, front_yaw: f32) -> Mat4 {
    let [x, y, z] = actor.position;
    let [_, y, _, _] = crate::choice_cursor::overlay_rect([0., y, 0., 0.]);
    // Include the target and the space above the cast in the shot.
    let span = match &actor.pose {
        script::Pose::Arte { .. } => Vec2::new(440., ARTE_HEIGHT),
        _ => Vec2::new(100., 220.),
    };
    let scale = (size.y / span.y).min(size.x / count.max(1) as f32 / span.x);
    Mat4::from_translation(Vec3::new(x - size.x * 0.5, size.y * 0.5 - y, 0.))
        * Mat4::from_rotation_x(7_f32.to_radians())
        * Mat4::from_translation(Vec3::Z * z)
        * Mat4::from_rotation_y(actor.yaw.unwrap_or(front_yaw).to_radians())
        * Mat4::from_scale(Vec3::splat(scale))
}

fn active(viewer: Res<Viewer>) -> bool {
    viewer.viewport.is_some() || !viewer.actors.is_empty()
}

impl Viewer {
    /// Only a prepared performance can report its length. A fast selection
    /// change can leave the preceding model resident until the next publish.
    pub(crate) fn period(&self, actor: &script::Actor) -> Option<u32> {
        let script::Pose::Arte { performance, .. } = &actor.pose else {
            return None;
        };
        let member = self.actors.get(&actor.who)?;
        let State::Present(model) = &member.state else {
            return None;
        };
        model
            .period()
            .filter(|_| member.arte.as_ref() == Some(performance))
    }

    fn clear(&mut self, renderer: &mut Renderer) {
        for member in self.actors.values_mut() {
            member.retire(renderer);
        }
        self.actors.clear();
        self.common = None;
    }

    fn draw(
        &mut self,
        view: &Visit<'_>,
        scene: &script::Scene,
        renderer: &mut Renderer,
        composites: &mut Assets<Composite>,
        failures: &mut Failures,
    ) -> Result<()> {
        let common = renderer
            .resident
            .as_ref()
            .and_then(|r| r.common.get())
            .and_then(|startup| startup.battle.clone())
            .context("menu viewport requires prepared party assets")?;
        if self
            .common
            .as_ref()
            .is_none_or(|old| !Arc::ptr_eq(old, &common))
        {
            self.clear(renderer);
            self.common = Some(common.clone());
        }
        let library = common.files.library().context("missing model library")?;
        let surface = self.viewport.as_ref().context("missing menu viewport")?;
        let mut expected = HashSet::<MainEntity>::from([surface.quad.into()]);
        let mut transition = Transition::default();
        let mut loaded = true;
        let mut actors = Vec::with_capacity(scene.members.len() + scene.preload.len());
        let mut invalid = None;
        let visible = scene
            .members
            .iter()
            .map(|member| (&member.who, Some(member)));
        let hidden = scene
            .preload
            .iter()
            .filter(|who| !scene.members.iter().any(|m| &m.who == *who))
            .map(|who| (who, None));
        for (who, request) in visible.chain(hidden) {
            let arte = match request.map(|a| &a.pose) {
                Some(script::Pose::Arte { performance, .. }) => Some(performance),
                _ => None,
            };
            match Appearance::from_party(library, view.party, who, view.story) {
                Ok(appearance) => actors.push((request, appearance, arte)),
                Err(error) => {
                    invalid = Some(error.context(format!("menu actor {who}")));
                    loaded = false;
                }
            }
        }
        self.actors.retain(|_, member| {
            let retained = actors
                .iter()
                .any(|(_, a, arte)| a == &member.appearance && *arte == member.arte.as_ref());
            if !retained {
                member.retire(renderer);
            }
            retained
        });
        let mut loading = self
            .actors
            .values()
            .filter(|m| matches!(&m.state, State::Loading(_)))
            .count();
        // Prioritize visible models. Offscreen preparation never takes up a
        // column or a draw-order slot and never blocks a visible frame.
        let depth = |a: Option<&script::Actor>| a.map_or(f32::INFINITY, |a| a.position[2]);
        actors.sort_by(|(a, ..), (b, ..)| depth(*a).total_cmp(&depth(*b)));
        for (order, (request, appearance, arte)) in actors.into_iter().enumerate() {
            let member = self
                .actors
                .entry(appearance.who.clone())
                .or_insert_with(|| Member {
                    appearance,
                    arte: arte.cloned(),
                    state: State::Queued,
                });
            let result = member
                .prepare(&common, renderer, &mut loading)
                .and_then(|()| {
                    let State::Present(actor) = &mut member.state else {
                        return Ok(false);
                    };
                    let placement = request.map(|a| {
                        let matrix =
                            actor_matrix(surface.size, scene.members.len(), a, actor.front_yaw);
                        (&a.pose, matrix, surface.size)
                    });
                    if arte.is_some()
                        && let Some(mixer) = &renderer.mixer
                    {
                        actor.audio.start(mixer, &view.party.settings.preferences)?;
                    }
                    let ready =
                        actor.draw(renderer, placement, view.tick, order, &mut transition)?;
                    if ready {
                        expected.extend(actor.visible_draws().map(MainEntity::from));
                    }
                    Ok(ready)
                });
            match result {
                Ok(ready) => loaded &= ready || request.is_none(),
                Err(error) => {
                    let message = format!("{}: {error:#}", member.appearance.who);
                    member.retire(renderer);
                    member.state = State::Failed(message.clone());
                    failures.skip("menu actor", anyhow::anyhow!(message));
                    loaded = false;
                }
            }
        }
        let mut draws = self.draws.0.lock().unwrap();
        surface.present(
            transition,
            draws.armed,
            composites,
            &mut renderer.assets.images,
            &mut renderer.commands,
        );
        if loaded != draws.armed || expected != draws.expected {
            *draws = Report {
                armed: loaded,
                expected,
                ..default()
            };
        }
        if let Some(message) = &draws.error {
            anyhow::bail!("menu scene draw failed: {message}");
        }
        invalid.map_or(Ok(()), Err)
    }
}

fn publish(
    live: Option<Res<crate::new_game::Session>>,
    battle: Option<Res<crate::battle::Owner>>,
    mut viewer: ResMut<Viewer>,
    mut renderer: Renderer,
    mut composites: ResMut<Assets<Composite>>,
    mut failures: Failures,
) {
    let view = visit(live.as_deref(), battle.as_deref());
    let selection = view
        .as_ref()
        .and_then(|v| v.menu.script_frame()?.viewport());
    if let Some(surface) = &viewer.viewport {
        renderer
            .commands
            .entity(surface.quad)
            .insert_if_neq(if selection.is_some() {
                Visibility::Inherited
            } else {
                Visibility::Hidden
            });
    }
    let Some(view) = view else {
        viewer.clear(&mut renderer);
        return;
    };
    let Some(selection) = selection.filter(|_| viewer.viewport.is_some()) else {
        // Keep loaded models while visiting a child page. A changed loadout
        // is resolved against the menu checkpoint when the viewport returns.
        for member in viewer.actors.values_mut() {
            if let State::Present(actor) = &mut member.state {
                actor.hide(&mut renderer);
            }
        }
        return;
    };
    match viewer.draw(
        &view,
        selection.scene,
        &mut renderer,
        &mut composites,
        &mut failures,
    ) {
        Ok(()) => viewer.error = None,
        Err(error) => {
            let message = format!("{error:#}");
            if viewer.error.as_ref() != Some(&message) {
                failures.skip("menu viewport", error);
                viewer.error = Some(message);
            }
        }
    }
}

/// Captures wait for every submitted mesh, including weapons, and its composite.
/// Interactive navigation remains available during asynchronous preparation.
pub(super) fn ready(world: &World) -> Result<bool> {
    let Some(viewer) = world
        .get_resource::<Viewer>()
        .filter(|v| v.viewport.is_some())
    else {
        return Ok(true);
    };
    if let Some(message) = &viewer.error {
        anyhow::bail!("menu viewport: {message}");
    }
    for member in viewer.actors.values() {
        if let State::Failed(message) = &member.state {
            anyhow::bail!("menu actor: {message}");
        }
    }
    let draws = viewer.draws.0.lock().unwrap();
    ensure!(draws.error.is_none(), "menu viewport: {:?}", draws.error);
    Ok(draws.armed && draws.completed.load(Ordering::Acquire))
}

pub(super) fn diagnostic(world: &World) -> Option<serde_json::Value> {
    let viewer = world.get_resource::<Viewer>()?;
    let surface = viewer.viewport.as_ref()?;
    let view = visit(world.get_resource(), world.get_resource())?;
    let scene = view.menu.script_frame()?.viewport()?.scene;
    let draws = viewer.draws.0.lock().unwrap();
    Some(serde_json::json!({
        "name": scene.name, "rect": scene.rect, "size": surface.size.to_array(),
        "tick": view.tick, "expected": draws.expected.len(), "seen": draws.seen,
        "submitted": draws.submitted, "completed": draws.completed.load(Ordering::Acquire),
        "error": viewer.error.as_ref().or(draws.error.as_ref()),
        "actors": scene.members.iter().map(|request| {
            let member = viewer.actors.get(&request.who);
            let actor = member.and_then(|m| match &m.state {
                State::Present(actor) => Some(actor),
                _ => None,
            });
            serde_json::json!({
                "character": request.who, "position": request.position,
                "pose": request.pose, "yaw": request.yaw.or_else(|| actor.map(|a| a.front_yaw)),
                "costume": member.map(|m| &m.appearance.costume),
                "weapon": member.map(|m| &m.appearance.weapon),
                "shield": member.map(|m| &m.appearance.shield),
                "draws": actor.map(|a| a.visible_draws().count()),
            })
        }).collect::<Vec<_>>(),
    }))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn viewport_follows_the_sliding_panel_and_preserves_depth_order() {
        let rect = [23., 92., 590., 186.];
        let depth = crate::field_ui::script_scene_depth(true, 4);
        let transform = placement(rect, Vec2::new(-83.25, 0.), depth);
        let top_left = transform.transform_point(Vec3::new(-0.5, 0.5, 0.));
        let bottom_right = transform.transform_point(Vec3::new(0.5, -0.5, 0.));
        let overlay = crate::choice_cursor::overlay_rect([23., 92., 613., 278.]);
        assert!((top_left.x - (overlay[0] - 83.25 - 320.)).abs() < 0.001);
        assert!((top_left.y - (240. - overlay[1])).abs() < 0.001);
        assert!((bottom_right.x - (overlay[2] - 83.25 - 320.)).abs() < 0.001);
        assert!((bottom_right.y - (240. - overlay[3])).abs() < 0.001);
        assert!(top_left.z > crate::field_ui::script_scene_depth(true, 3));
        assert!(top_left.z < crate::field_ui::script_scene_depth(true, 5));
        assert_eq!(transform.scale, placement(rect, Vec2::ZERO, depth).scale);
    }

    #[test]
    fn viewport_anchors_feet_and_scales_the_whole_formation_together() -> Result<()> {
        let mut actor = script::Actor {
            who: characters::Key::new("characters/test")?,
            position: [295., 172., 0.],
            yaw: Some(0.),
            pose: script::Pose::Idle,
        };
        let size = placement([23., 92., 590., 186.], Vec2::ZERO, 0.)
            .scale
            .truncate();
        let base = actor_matrix(size, 3, &actor, 90.);
        let feet = base.transform_point3(Vec3::ZERO);
        assert!(feet.x.abs() < 0.001);
        assert!((feet.y - (93. - 172.) * (480. / 448.)).abs() < 0.001);
        let full = actor_matrix(size, 8, &actor, 90.);
        assert_eq!(feet, full.transform_point3(Vec3::ZERO));
        assert!(full.y_axis.length() < base.y_axis.length());
        assert!((full.y_axis.length() - full.x_axis.length()).abs() < 0.001);
        actor.position[2] = 24.;
        actor.yaw = None;
        let selected = actor_matrix(size, 3, &actor, 90.);
        let stepped = selected.transform_point3(Vec3::ZERO);
        assert!(stepped.y < feet.y && stepped.z > feet.z);
        assert!(selected.transform_vector3(Vec3::Z).x > 0.);
        Ok(())
    }

    #[test]
    fn dissolve_keeps_the_outgoing_image_through_a_resize_and_releases_it_before_flash() {
        let mut world = World::new();
        let mut images = Assets::<Image>::default();
        let mut composites = Assets::<Composite>::default();
        let before = images.add(Viewport::target(UVec2::splat(8)));
        let viewport = Viewport {
            camera: world.spawn_empty().id(),
            quad: Entity::PLACEHOLDER,
            composite: composites.add(Composite {
                image: before.clone(),
                opacity: 1.,
                ..default()
            }),
            size: Vec2::ONE,
            pixels: UVec2::splat(16),
        };
        let mut live = None;
        for (dissolve, flash) in [(255, 0), (245, 0), (245, 0), (0, 0), (0, 255), (0, 0)] {
            viewport.present(
                Transition {
                    dissolve,
                    flash,
                    shade: 0.5,
                },
                true,
                &mut composites,
                &mut images,
                &mut world.commands(),
            );
            world.flush();
            let composite = composites.get(&viewport.composite).unwrap();
            let RenderTarget::Image(target) = world.get::<RenderTarget>(viewport.camera).unwrap()
            else {
                panic!("expected preview camera target");
            };
            assert_ne!(target.handle, before);
            assert_eq!(target.handle, composite.image);
            assert_eq!(*live.get_or_insert(target.handle.id()), target.handle.id());
            assert_eq!(
                composite.previous.as_ref(),
                (dissolve > 0).then_some(&before)
            );
            assert_eq!(
                composite.params(),
                [1., f32::from(dissolve) / 255., f32::from(flash) / 255., 0.5]
            );
        }
        assert_eq!(images.get(&before).unwrap().size(), UVec2::splat(8));
    }

    #[test]
    fn capture_waits_for_an_armed_submission_and_reports_failures() -> Result<()> {
        let mut world = World::new();
        assert!(ready(&world)?);
        world.insert_resource(Viewer {
            viewport: Some(Viewport {
                camera: Entity::PLACEHOLDER,
                quad: Entity::PLACEHOLDER,
                composite: default(),
                size: Vec2::ONE,
                pixels: UVec2::ONE,
            }),
            ..default()
        });
        let draws = world.resource::<Viewer>().draws.clone();
        assert!(!ready(&world)?);
        draws.0.lock().unwrap().armed = true;
        assert!(!ready(&world)?);
        draws
            .0
            .lock()
            .unwrap()
            .completed
            .store(true, Ordering::Release);
        assert!(ready(&world)?);
        draws.0.lock().unwrap().error = Some("failed draw".into());
        assert!(ready(&world).is_err());
        Ok(())
    }
}
