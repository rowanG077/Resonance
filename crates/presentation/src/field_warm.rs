//! Prepare the renderer's own pipelines before a field is visible.
use super::{field_view::Art, gpu_prepare as gpu, loading::Resident, materials::TitleSurface};
use crate::native::{MeshMaterial2d, MeshMaterial3d};
use bevy::{ecs::system::SystemParam, prelude::*};
use std::{
    collections::HashMap,
    sync::{Arc, Mutex, atomic::Ordering},
    time::Instant,
};

/// Submission identity belongs to the main world. Only the draw report crosses
/// the render boundary, so a change of map or model revision can retire it in place.
#[derive(Resource, Default)]
pub(super) struct Shared {
    map: Option<resonance_content::field::document::Key>,
    stage: Option<Preparation>,
    draws: Arc<Mutex<gpu::Report>>,
}
struct Preparation {
    started: Instant,
    // Prefetch has no live artwork. A final submission belongs to one revision,
    // even when a new field package replaces a previous visit to the same map.
    revision: Option<Arc<()>>,
    samples: u32,
}
#[derive(SystemParam)]
struct Gpu<'w, 's> {
    images: Res<'w, Assets<Image>>,
    surfaces: Res<'w, Assets<TitleSurface>>,
    cameras: Query<'w, 's, &'static Msaa, With<super::FieldCamera>>,
}
impl Shared {
    /// Extend early uploads in place only before the final revision. Retain the
    /// original sample count to invalidate the batch on a mid-load display change.
    fn start(
        &mut self,
        map: &resonance_content::field::document::Key,
        revision: Option<Arc<()>>,
        samples: u32,
    ) -> gpu::Report {
        let staged = self
            .stage
            .as_ref()
            .filter(|p| p.revision.is_none() && self.map.as_ref() == Some(map));
        let report = staged.map_or_else(default, |_| {
            std::mem::take(&mut *self.draws.lock().unwrap())
        });
        self.stage = Some(Preparation {
            started: Instant::now(),
            revision,
            samples: staged.map_or(samples, |p| p.samples),
        });
        self.map = Some(map.clone());
        report
    }

    fn matches(&self, art: &Art) -> bool {
        self.stage
            .as_ref()
            .and_then(|p| p.revision.as_ref())
            .is_some_and(|revision| Arc::ptr_eq(revision, &art.model_revision))
    }
}

pub(super) fn install(app: &mut App) {
    let shared = Shared {
        draws: gpu::track(app.world(), rendered),
        ..default()
    };
    let resident = app.world().resource::<Resident>().clone_without_library();
    app.insert_resource(shared)
        .add_systems(
            Update,
            (retire, prefetch, begin, complete, guard)
                .chain()
                .after(super::field_view::FieldPreparation)
                // A saved world owns the readiness flag while the previous
                // field is still installed. That field must not reactivate it.
                .run_if(not(resource_exists::<crate::overworld::warm::Candidate>))
                .run_if(super::battle::field_running),
        )
        .add_systems(
            Last,
            capture_frame
                .after(crate::native::Compile)
                .run_if(not(resource_exists::<crate::overworld::warm::Candidate>))
                .run_if(super::battle::field_running),
        );
    app.sub_app_mut(bevy::render::RenderApp)
        .insert_resource(resident);
}

/// Capture scripts can create any loaded model after settling. Prepare those
/// layouts before advancing time.
pub(super) fn install_capture(app: &mut App) {
    let shared = Shared {
        draws: gpu::track(app.world(), gpu::draws),
        ..default()
    };
    app.insert_resource(shared).add_systems(
        Update,
        prepare_capture.after(super::field_view::FieldPreparation),
    );
}

fn prepare_capture(
    art: Option<ResMut<Art>>,
    effects: Option<Res<super::field_effects::Artwork>>,
    server: Res<AssetServer>,
    mut shared: ResMut<Shared>,
    gpu: Gpu,
    mut exit: crate::diagnostics::Fatal,
) {
    let Some(mut art) = art.filter(|art| art.ready) else {
        return;
    };
    let Some(effects) = effects else { return };
    let samples = gpu.cameras.single().map_or(1, Msaa::samples);
    if !shared.matches(&art) || shared.stage.as_ref().unwrap().samples != samples {
        art.gpu = None;
        match super::field_view::image_ready(&server, &gpu.images, &effects.flashback_mask) {
            Ok(true) => {}
            Ok(false) => return,
            Err(error) => {
                exit.fail("field flashback artwork", error);
                return;
            }
        }
        let mut draws = shared.start(&art.map, Some(art.model_revision.clone()), samples);
        shared.models(art.models.values().flatten(), &mut draws);
        draws.images.insert(effects.flashback_mask.id());
        draws.armed = true;
        *shared.draws.lock().unwrap() = draws;
    }
    let report = shared.draws.lock().unwrap();
    if let Some(error) = &report.error {
        exit.fail("field capture preparation", anyhow::anyhow!(error.clone()));
    } else if report.completed.load(Ordering::Acquire) {
        art.gpu = Some(samples);
    }
}

fn retire(
    session: Option<Res<super::new_game::Session>>,
    pending: Option<Res<super::loading::Pending>>,
    resident: Res<Resident>,
    mut shared: ResMut<Shared>,
    field: Option<Res<super::loading::FieldPending>>,
    art: Option<Res<Art>>,
) {
    let stale = match (&shared.stage, &shared.map) {
        (Some(p), _) if p.revision.is_some() => art.is_none_or(|a| !shared.matches(&a)),
        // The source may be an overworld scene while the destination field warms.
        (Some(_), Some(map)) if field.is_some_and(|f| f.map == *map) => return,
        (Some(_), map) => session.as_ref().and_then(|s| s.field_key()) != map.as_ref(),
        _ => false,
    };
    if !stale && (session.as_ref().is_some_and(|s| s.is_field()) || pending.is_some()) {
        return;
    }
    if session.is_none() {
        resident.active.store(false, Ordering::Release);
        // The title also owns prepared files without a gameplay session. Scene
        // transitions own that snapshot; retiring field GPU work must keep it.
    }
    if shared.map.take().is_some() {
        shared.stage = None;
        *shared.draws.lock().unwrap() = default();
    }
}

impl Shared {
    fn models<'a>(
        &self,
        models: impl Iterator<Item = &'a super::field_view::Part>,
        report: &mut gpu::Report,
    ) {
        profile_span!("field pipeline requests");
        let samples = self.stage.as_ref().unwrap().samples;
        let mut groups = HashMap::new();
        for part in models {
            report.images.extend(part.sampled_images());
            for draw in &part.resolved().layout.draws {
                let spec = &part.spec.materials[draw.slot.0];
                if spec.image == resonance_content::SceneImage::Capture {
                    report.capture_mesh(draw.mesh.id());
                }
                let constant = part.spec.outline_color_for(spec).is_some();
                let blended = crate::materials::scene_blend(spec, false).is_some();
                let variants = groups
                    .entry((constant, spec.cull, blended))
                    .or_insert_with(|| {
                        crate::materials::SurfaceKey::field_variants(constant, spec.cull, blended)
                    });
                for &variant in variants.iter() {
                    report.field(
                        draw.mesh.id(),
                        crate::native::Prepare::Surface(variant),
                        samples,
                    );
                }
            }
        }
    }
}

/// Once the live field takes over it must submit its own revision even if the
/// camera sees the same map. During travel only the pending geometry can warm.
fn active(session: Option<&super::new_game::Session>, art: &Art) -> bool {
    art.ready
        && session.is_some_and(|session| {
            let world = &session.events.world;
            art.belongs_to(session)
                && world.field_transition.is_none()
                && world.world_transition.is_none()
        })
}

fn prefetch(
    graphics: Option<ResMut<super::loading::FieldPrefetch>>,
    pending: Option<Res<super::loading::FieldPending>>,
    session: Option<Res<super::new_game::Session>>,
    art: Option<Res<Art>>,
    mut assets: super::model_asset::ModelAssets,
    mut shared: ResMut<Shared>,
    cameras: Query<&Msaa, With<super::FieldCamera>>,
) {
    let Some(graphics) = graphics else { return };
    let graphics = graphics.into_inner();
    let map = &graphics.map;
    if graphics.disabled
        || !(pending.is_some_and(|p| p.map == *map)
            || session.as_ref().and_then(|s| s.field_key()) == Some(map))
    {
        return;
    }
    // A ramp or the previous scene can delay the first submission. Resolve
    // layouts in parallel with them and include every resolved part on the
    // first pass. Later submissions only add newly available geometry.
    let first = shared.stage.is_none();
    let mut changed = Vec::new();
    for part in graphics.models.values_mut().flatten() {
        let unresolved = part.plan.is_none();
        if unresolved && part.resolve(&mut assets).is_err() {
            graphics.disabled = true; // Full capture keeps its normal error policy.
            return;
        }
        if (first || unresolved) && part.plan.is_some() {
            changed.push(&*part);
        }
    }
    if changed.is_empty()
        || !assets.images.contains(&graphics.toon_ramp)
        || art.is_some_and(|a| active(session.as_deref(), &a))
        || shared
            .stage
            .as_ref()
            .is_some_and(|p| p.revision.is_some() || shared.map.as_ref() != Some(map))
    {
        return;
    }
    let mut report = shared.start(map, None, cameras.single().map_or(1, Msaa::samples));
    report.restart_submission(true);
    report.images.insert(graphics.toon_ramp.id());
    shared.models(changed.into_iter(), &mut report);
    *shared.draws.lock().unwrap() = report;
}

#[allow(clippy::too_many_arguments)]
fn begin(
    mut commands: Commands,
    art: Option<Res<Art>>,
    effects: Option<Res<super::field_effects::Artwork>>,
    resident: Res<Resident>,
    mut shared: ResMut<Shared>,
    gpu: Gpu,
    ui: Option<Res<super::field_ui::Artwork>>,
    ui_materials: Res<Assets<super::field_ui::Surface>>,
    server: Res<AssetServer>,
    mut failures: super::field_view::Failures,
    session: Option<Res<super::new_game::Session>>,
    backdrop: Query<&Mesh2d, With<super::menu_backdrop::Quad>>,
) {
    let Some(art) = art.filter(|a| active(session.as_deref(), a)) else {
        return;
    };
    let samples = gpu.cameras.single().map_or(1, Msaa::samples);
    if resident.active.load(Ordering::Acquire) || shared.matches(&art) {
        return;
    }
    let (Some(ui), Some(effects)) = (ui, effects) else {
        return;
    };
    let ready = ui.essential_ready(&gpu.images, &server).and_then(|ready| {
        Ok(ready && super::field_view::image_ready(&server, &gpu.images, &effects.flashback_mask)?)
    });
    match ready {
        Ok(true) => {}
        Ok(false) => return,
        Err(error) => return failures.fatal("field essential artwork", error),
    }
    let Ok(mesh) = backdrop.single() else {
        return;
    };
    let mut draws = shared.start(&art.map, Some(art.model_revision.clone()), samples);
    // Early uploads can finish independently. Final admission also needs the
    // newly instantiated scene's materials and actual draws, captured below.
    draws.restart_submission(false);
    draws
        .images
        .extend([art.toon_ramp.id(), effects.flashback_mask.id()]);
    // Warm the backdrop offscreen even when loading has frozen the live cameras.
    draws.field(mesh.0.id(), crate::native::Prepare::Backdrop, samples);
    if let Some(panorama) = &art.panorama
        && let Some(draw) = &panorama.draw
    {
        let material = gpu
            .surfaces
            .get(&draw.material)
            .expect("prepared panorama material");
        draws.field(draw.mesh.id(), material, samples);
        draws.images.insert(panorama.image.id());
    }
    for (material, essential) in ui.prepared_layers() {
        // Optional pages may still be loading, or may never be selected. Their
        // missing textures must not enter the mandatory submission fence.
        let surface = ui_materials.get(material);
        if essential || surface.is_some_and(|s| s.images_ready(&gpu.images)) {
            let surface = surface.expect("prepared field UI material");
            draws.ui(surface, samples);
        }
    }
    // Immutable effects prepared by the loader share the models/UI fence.
    for (mesh, material) in effects.prepared_bindings().chain(art.shadow_binding()) {
        let surface = gpu
            .surfaces
            .get(&material)
            .expect("prepared field effect material");
        draws.field(mesh.id(), surface, samples);
    }
    if art.gpu != Some(samples) {
        let models = art
            .models
            .values()
            .flatten()
            .filter(|part| part.plan.is_some());
        shared.models(models, &mut draws);
    }
    let count = draws.requested.len();
    *shared.draws.lock().unwrap() = draws;
    commands.remove_resource::<super::loading::FieldPrefetch>();
    info!("Field {} preparing {} pipeline bindings", art.map, count);
}

fn capture_frame(world: &mut World) {
    let shared = world.resource::<Shared>();
    if shared.stage.as_ref().is_none_or(|p| p.revision.is_none()) {
        return;
    }
    let draws = shared.draws.clone();
    let mut report = draws.lock().unwrap();
    // Wait for the opening pose even if the previous visit prepared its geometry.
    if report.armed || super::field_view::ready(world) {
        capture_draws(world, &mut report);
    }
}

/// An entry script can hide the captured opening pose until the field is
/// admitted, and admission waits on this preparation: a captured draw that is
/// hidden or gone is not waited on. The requested pipelines still are.
fn forget_hidden_draws(world: &World, report: &mut gpu::Report) {
    if report.completed.load(Ordering::Acquire) {
        return;
    }
    report.expected.retain(|entity| {
        world
            .get::<InheritedVisibility>(entity.id())
            .is_some_and(|visibility| visibility.get())
    });
}

/// Admit only the opening pose. Native compilation has already removed inactive
/// cameras and those covered by a later clear. Keep waiting until at least one
/// 3D view exists, including its material handles that are not resolved yet.
fn capture_draws(world: &World, report: &mut gpu::Report) {
    use bevy::camera::visibility::RenderLayers;
    if !report.armed {
        let layers = RenderLayers::from_layers(&[0, 3]);
        let views = world
            .resource::<crate::native::Compiled>()
            .views
            .iter()
            .filter_map(|(&camera, draws)| {
                let camera = world.get_entity(camera).ok()?;
                let model = camera.contains::<Camera3d>();
                (camera.contains::<Camera>()
                    && (model || camera.contains::<Camera2d>())
                    && camera
                        .get::<RenderLayers>()
                        .is_none_or(|l| l.intersects(&layers)))
                .then_some((model, draws))
            });
        if !views.clone().any(|(model, _)| model) {
            return;
        }
        for (model, entities) in views {
            for &entity in entities {
                if model {
                    let Some(mesh) = world.get::<Mesh3d>(entity) else {
                        continue;
                    };
                    if world.get::<MeshMaterial3d<TitleSurface>>(entity).is_none() {
                        continue;
                    }
                    report.meshes.insert(mesh.0.id());
                } else if world
                    .get::<MeshMaterial2d<super::field_ui::Surface>>(entity)
                    .is_none()
                {
                    continue;
                }
                report.expected.insert(entity.into());
            }
        }
        report.armed = true;
    }
    forget_hidden_draws(world, report);
}

#[allow(clippy::too_many_arguments)]
fn complete(
    shared: ResMut<Shared>,
    resident: Res<Resident>,
    refraction: Res<super::field_refraction::Ready>,
    mut failures: super::field_view::Failures,
    art: Option<ResMut<Art>>,
    cameras: Query<&Msaa, With<super::FieldCamera>>,
    names: Query<NameOrEntity>,
) {
    let shared = shared.into_inner();
    let Some(preparation) = &shared.stage else {
        return;
    };
    let report = shared.draws.lock().unwrap();
    if let Some(error) = &report.error {
        failures.fatal("field preparation", anyhow::anyhow!(error.clone()));
        return;
    }
    let samples = cameras.single().map_or(1, Msaa::samples);
    if samples != preparation.samples {
        shared.stage = None;
        return;
    }
    let Some(mut art) = art.filter(|art| shared.matches(art)) else {
        return;
    };
    if report.completed.load(Ordering::Acquire) && refraction.get() {
        info!(
            "Field {} GPU preparation complete in {:.3}s: {} draws, {} pipelines",
            art.map,
            preparation.started.elapsed().as_secs_f64(),
            report.requested.len(),
            report.pipelines.len()
        );
        resident.active.store(true, Ordering::Release);
        art.gpu = Some(preparation.samples);
        art.retaining_output = false;
        shared.stage = None;
    } else if preparation.started.elapsed().as_secs() > 120 {
        let waiting: Vec<_> = report
            .pending
            .iter()
            .take(4)
            .map(|entity| {
                names
                    .get(entity.id())
                    .map_or_else(|_| format!("{}", entity.id()), |name| format!("{name}"))
            })
            .collect();
        failures.fatal(
            "field preparation",
            anyhow::anyhow!(
                "Field {} GPU preparation timed out: {} requests left, {} of {} draws not drawn \
                 yet (such as {}), submitted {}, refraction ready {}",
                art.map,
                report.requests.len(),
                report.pending.len(),
                report.expected.len(),
                waiting.join(", "),
                report.submitted,
                refraction.get()
            ),
        );
    }
}

fn guard(shared: Res<Shared>, resident: Res<Resident>, mut exit: crate::diagnostics::Fatal) {
    let report = shared.draws.lock().unwrap();
    let failure = report.error.clone().or_else(|| {
        (resident.unprepared_reads.load(Ordering::Relaxed) > 0)
            .then(|| format!("field {:?} attempted an undeclared asset read", shared.map))
    });
    if let Some(error) = failure
        && let Err(error) = resident
            .diagnostics
            .report("field GPU", anyhow::anyhow!(error))
    {
        exit.fail("field GPU", error);
    }
}

fn rendered(report: &mut gpu::Report, observer: &gpu::Observer) {
    let resident = observer.resident.as_deref().expect("field residency");
    if resident.battle.load(Ordering::Acquire) {
        return;
    }
    if resident.active.load(Ordering::Acquire) {
        if let Some(error) = observer.failed(report)
            && resident
                .diagnostics
                .report("field draw pipeline", anyhow::anyhow!(error.clone()))
                .is_err()
        {
            report.error = Some(error);
        }
    } else {
        observer.render(report, Some((&resident.diagnostics, "field draw pipeline")));
    }
}

#[cfg(test)]
pub(super) fn begin_test_startup(world: &mut World) -> bool {
    use crate::test_support::TestApp;
    world.run_once(begin);
    world.resource::<Shared>().stage.is_some()
}

/// CPU tests acknowledge only the GPU completion; activation still runs through
/// the production preparation owner and its completion system.
#[cfg(test)]
pub(super) fn complete_test_startup(world: &mut World) {
    use crate::test_support::TestApp;
    world
        .resource::<Shared>()
        .draws
        .lock()
        .unwrap()
        .completed
        .store(true, Ordering::Release);
    world.insert_resource(super::field_refraction::Ready::completed());
    world.run_once(complete);
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::test_support::{TestApp, observe};

    #[test]
    #[ignore = "requires a GPU; verifies admission cannot omit unresolved visible materials"]
    fn opening_frame_waits_for_visible_materials_before_admission() -> anyhow::Result<()> {
        use crate::test_support::gpu as rendering;
        use bevy::camera::visibility::{NoFrustumCulling, RenderLayers};
        let mut app = rendering::app(default());
        let target = rendering::scene(&mut app, 32, 32);
        gpu::install(&mut app);
        let shared = gpu::Shared::new(app.world());
        app.insert_resource(shared.clone()).add_systems(
            Last,
            (|world: &World| {
                let mut report = world.resource::<gpu::Shared>().0.lock().unwrap();
                if !report.submitted {
                    capture_draws(world, &mut report);
                }
            })
            .after(crate::native::Compile),
        );
        let mesh = rendering::square(&mut app, 1.);
        let solid = |tint| TitleSurface {
            constant_color: true,
            tint,
            ..default()
        };
        let mut surfaces = app.edit_resource::<Assets<TitleSurface>>();
        let ready = surfaces.add(solid(Vec4::new(0., 0., 1., 1.)));
        let missing = surfaces.reserve_handle();
        let missing_ui = app
            .read_resource::<Assets<crate::field_ui::Surface>>()
            .reserve_handle();
        let mut draw = |material, x| {
            app.spawn_node((
                Mesh3d(mesh.clone()),
                MeshMaterial3d(material),
                Transform::from_xyz(x, 0., 0.),
                NoFrustumCulling,
            ))
        };
        let healthy = draw(ready, -0.5);
        let model = draw(missing.clone(), 0.5);
        let other_layer = draw(missing.clone(), 0.);
        app.world_mut()
            .entity_mut(other_layer)
            .insert(RenderLayers::layer(9));
        let quad = app.spawn_node((
            crate::field_ui::UiGeometry::default(),
            MeshMaterial2d(missing_ui),
            NoFrustumCulling,
        ));
        app.world_mut()
            .spawn((Camera3d::default(), rendering::unit_view(&target, true)));
        app.spawn_node((
            Camera2d,
            rendering::view(&target, 1, ClearColorConfig::None),
        ));
        crate::test_support::finish_app(&mut app)?;
        rendering::wait_for_draws(&mut app, &[healthy], None, "healthy field material")?;
        for _ in 0..4 {
            app.update();
        }
        {
            let report = shared.0.lock().unwrap();
            observe! {"unresolved field draws";
                report.expected => [healthy.into(),model.into(),quad.into()].into();
                report.pending => [model.into(),quad.into()].into();
                !report.expected.contains(&other_layer.into());
                !report.submitted;
                !report.completed.load(Ordering::Acquire);
            }
        }
        // A now-hidden draw must stop blocking admission. The remaining visible
        // material must actually publish, upload and render before it completes.
        app.world_mut().entity_mut(quad).insert(Visibility::Hidden);
        let red = solid(Vec4::new(1., 0., 0., 1.));
        app.edit_resource::<Assets<TitleSurface>>()
            .insert(missing.id(), red)?;
        rendering::render_until(&mut app, "ready opening frame did not complete", |_| {
            shared.0.lock().unwrap().completed.load(Ordering::Acquire)
        })?;
        let pixels = rendering::capture(&mut app, &target)?;
        assert_eq!(pixels.get_pixel(8, 16).0, [0, 0, 255, 255]);
        assert_eq!(pixels.get_pixel(24, 16).0, [255, 0, 0, 255]);
        Ok(())
    }

    #[test]
    fn captured_draws_hidden_or_removed_before_admission_are_not_awaited() {
        let mut world = World::new();
        let shown = world.spawn_node(InheritedVisibility::VISIBLE);
        let hidden = world.spawn_node(InheritedVisibility::HIDDEN);
        let removed = world.spawn_node(InheritedVisibility::VISIBLE);
        world.despawn(removed);
        let mut report = gpu::Report {
            expected: [shown.into(), hidden.into(), removed.into()].into(),
            ..Default::default()
        };
        forget_hidden_draws(&world, &mut report);
        assert_eq!(report.expected, [shown.into()].into());

        // A completed report keeps what it waited on.
        report.expected.insert(hidden.into());
        report.completed.store(true, Ordering::Release);
        forget_hidden_draws(&world, &mut report);
        assert_eq!(report.expected.len(), 2);
    }

    #[test]
    #[ignore = "requires locally cooked field assets; CPU simulation of GPU acknowledgements"]
    fn background_only_field_holds_until_the_latest_model_submission() -> anyhow::Result<()> {
        let install = crate::test_support::Install::at(crate::test_support::asset_root())?;
        let mut session = crate::new_game::Session::iselia(&install.base, true)?;
        session.events.world.actors.clear();
        let mut app = App::new();
        app.add_plugins((MinimalPlugins, AssetPlugin::default()))
            .init_asset::<Image>()
            .init_resource::<Assets<crate::materials::TitleOutput>>()
            .init_resource::<Shared>();
        let resident = Resident::default();
        let art =
            crate::field_view::prepared_live_test_art(&session, app.read_resource::<AssetServer>());
        app.insert_resource(art)
            .insert_resource(session)
            .insert_resource(resident.clone());
        let world = app.world_mut();
        let camera = world.spawn_node((Camera::default(), crate::FieldOverlayCamera));
        let output = TestApp::add_asset(
            world,
            crate::materials::TitleOutput {
                source: default(),
                overlay: None,
                brightness: Vec4::X,
            },
        );
        let check_hold = |world: &mut World, retain, black| {
            world.run_once(crate::loading::black_hold);
            let mode = &world.component::<Camera>(camera).output_mode;
            resonance_content::observe! {"field loading cover";
                matches!(mode,bevy::camera::CameraOutputMode::Skip) => retain;
                world.asset(&output).brightness.z => f32::from(black);
            }
        };
        let submit = |world: &mut World| {
            let mut art = world.resource_mut::<Art>();
            art.ready = true;
            let (map, revision) = (art.map.clone(), art.model_revision.clone());
            let mut shared = world.resource_mut::<Shared>();
            let report = shared.start(&map, Some(revision), 1);
            let completed = report.completed.clone();
            *shared.draws.lock().unwrap() = report;
            completed
        };
        // An initial load has no image to retain until the field is admitted.
        world.resource_mut::<Art>().begin_model_load(&resident);
        check_hold(world, false, true);
        submit(world);
        complete_test_startup(world);
        world.resource_mut::<Art>().begin_model_load(&resident);
        check_hold(world, true, false);
        world.insert_resource(crate::loading::Pending::spawn("transition cover", |_| {
            anyhow::bail!("unused transition result")
        })?);
        check_hold(world, false, true);
        world.remove_resource::<crate::loading::Pending>();
        let obsolete = submit(world);
        world.resource_mut::<Art>().begin_model_load(&resident);
        world.run_once(retire);
        assert!(world.resource::<Shared>().stage.is_none());
        world.run_once(complete);
        check_hold(world, true, false);
        assert!(!resident.active.load(Ordering::Acquire));
        submit(world);
        obsolete.store(true, Ordering::Release);
        world.run_once(complete);
        check_hold(world, true, false);
        complete_test_startup(world);
        check_hold(world, false, false);
        assert!(resident.active.load(Ordering::Acquire));
        Ok(())
    }

    #[test]
    fn field_retirement_keeps_title_files_while_releasing_field_gpu_work() {
        let mut world = World::new();
        let files = Arc::new(resonance_content::prepared::Files::default());
        let resident = Resident::default();
        resident.files.install(files.clone());
        resident.active.store(true, Ordering::Release);
        world.insert_resource(resident.clone());
        world.init_resource::<Shared>();
        let key = resonance_content::field::document::Key::new("fields/test/retirement").unwrap();
        world
            .resource_mut::<Shared>()
            .start(&key, Some(Arc::new(())), 1);

        // Covers both returning from a field and subsequent title-only updates.
        for _ in 0..2 {
            world.run_once(retire);
            assert!(Arc::ptr_eq(resident.files.get().as_ref().unwrap(), &files,));
            assert!(!resident.active.load(Ordering::Acquire));
            assert!(world.resource::<Shared>().stage.is_none());
            assert!(world.resource::<Shared>().map.is_none());
        }
    }

    #[test]
    fn unprepared_field_reads_honor_the_session_policy_without_panicking() {
        for paranoid in [false, true] {
            let mut world = World::new();
            world.init_resource::<Resident>();
            let diagnostics = resonance_content::diagnostics::Diagnostics::new(paranoid);
            let mut resident = world.resource_mut::<Resident>();
            resident.diagnostics = diagnostics.clone();
            resident.active.store(true, Ordering::Release);
            resident.unprepared_reads.store(1, Ordering::Release);
            world.insert_resource(Shared::default());
            world.init_resource::<Messages<AppExit>>();
            world.run_once(guard);
            observe!(
                !world.resource::<Messages<AppExit>>().is_empty() => paranoid,
                world.resource::<Resident>().active.load(Ordering::Acquire),
                diagnostics.entries()[0].message.contains("undeclared asset read"),
            );
        }
    }
}
