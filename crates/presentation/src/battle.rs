//! The battle scene borrows presentation while retaining the complete field owner.
#[cfg(test)]
use resonance_battle::TechniqueId;
use symphonia_constants::CommonEffect;
use symphonia_constants::{GlobalId, StoryFlag};
use symphonia_script::scenario::known_global_address;
pub(crate) mod appearance;
mod capture;
mod event_models;
mod feedback;
#[cfg(test)]
pub(crate) mod fixtures;
pub(crate) mod input;
mod interpolation;
#[cfg(test)]
pub(crate) mod menu_script;
pub(crate) use interpolation::{continuous_camera, nearby};
#[cfg(test)]
mod oracle;
pub(crate) mod prediction;
mod rumble;
mod transition;
use anyhow::{Context as ContextExt, Result, ensure};
use bevy::{
    camera::{
        RenderTarget, ScalingMode,
        visibility::{NoFrustumCulling, RenderLayers},
    },
    prelude::*,
};
use resonance_battle::{ActorId, Battle, BattleFrame, Side};
use resonance_content::prepared::Files;
use resonance_content::{menu_data::MenuData, session::SessionData};
use resonance_events::{battle::Request, party::Party};
use resonance_game::battle::{encounter, lifecycle, results};
use std::{
    collections::BTreeMap,
    sync::{Arc, atomic::Ordering},
};
pub(crate) use transition::State as Shatter;

pub(crate) fn camera_transform(camera: resonance_battle::CameraPose) -> Transform {
    Transform::from_translation(camera.eye.into()).looking_at(camera.focus.into(), Vec3::Y)
}

/// Projection shared by battle HUD elements and positioned audio, in 640 × 480 pixels.
#[derive(Debug)]
pub(crate) struct ScreenProjection {
    view_from_world: bevy::math::Affine3A,
    focal_length: f32,
}

impl ScreenProjection {
    pub fn new(frame: &BattleFrame) -> Option<Self> {
        let transform = camera_transform(frame.camera?);
        let fov = frame.vertical_fov_degrees();
        Some(Self {
            view_from_world: transform.compute_affine().inverse(),
            focal_length: 240. / (fov.to_radians() / 2.).tan(),
        })
    }

    pub fn point_and_scale(&self, anchor: [f32; 3]) -> Option<([f32; 2], f32)> {
        let view = self.view_from_world.transform_point3(anchor.into());
        let depth = -view.z;
        if !(super::battle_view::NEAR..=super::battle_view::FAR).contains(&depth) {
            return None;
        }
        let scale = self.focal_length / depth;
        let point = [320. + view.x * scale, 240. - view.y * scale];
        point
            .into_iter()
            .all(f32::is_finite)
            .then_some((point, scale))
    }

    pub fn point(&self, anchor: [f32; 3]) -> Option<[f32; 2]> {
        self.point_and_scale(anchor).map(|(point, _)| point)
    }
}

fn audio_camera(frame: &BattleFrame) -> Result<ScreenProjection> {
    ScreenProjection::new(frame).context("battle audio frame has no camera")
}

/// Field-owned inputs captured together before the preparation worker starts.
pub(super) struct Entry {
    pub snapshot: resonance_content::library::Snapshot,
    pub party: Party,
    pub setup: resonance_events::battle::Setup,
    pub options: encounter::PrepareOptions,
    pub data: Arc<SessionData>,
    pub menus: Arc<MenuData>,
    pub gameplay_random: resonance_events::GameplayRandom,
}

impl Entry {
    /// Seed the private candidate. Only a completed battle publishes its draw.
    fn capture(
        session: &super::new_game::Session,
        request: &resonance_events::battle::Request,
        resident: &super::loading::Resident,
    ) -> Result<Self> {
        let events = session.events();
        let party =
            request.battle_party(events.world.party.as_ref().context("battle has no party")?);
        let mut gameplay_random = events.world.gameplay_random;
        let files = session.files();
        let library = files
            .library()
            .context("battle requires a named content library")?;
        let mut snapshot = match resident.common.get() {
            Some(common) => library.snapshot_with(&common.files)?,
            None => library.snapshot(),
        };
        use resonance_events::battle::Encounter;
        let mut setup = request.setup.clone();
        let mut selected = Vec::new();
        for encounter in std::iter::once(&setup.encounter).chain(&request.additional_encounters) {
            match encounter {
                Encounter::Formation(id) => selected.push(id.clone()),
                Encounter::Combined(ids) => selected.extend(ids.iter().cloned()),
                Encounter::Pool(pool) => selected.push(
                    snapshot
                        .resource(pool)?
                        .select(gameplay_random.next_u32())?,
                ),
            }
        }
        setup.encounter = if selected.len() == 1 {
            Encounter::Formation(selected.remove(0))
        } else {
            Encounter::Combined(selected)
        };
        let options = encounter::PrepareOptions {
            hunting_symbol: request.hunting_symbol.clone(),
            event_flags: events.world.event_flags.clone(),
            random_seed: gameplay_random.next_u64(),
            field: session.field_key().cloned(),
            world_music: events.memory().read(
                known_global_address(GlobalId::WorldMusicBank),
                symphonia_script::Width::S32,
            )?,
            story: events.memory().read(
                known_global_address(GlobalId::Story),
                symphonia_script::Width::S32,
            )?,
            colette_state: events.memory().read(
                known_global_address(GlobalId::ColetteAngelProgress),
                symphonia_script::Width::S32,
            )?,
            devils_arms_unlocked: events.world.event_flags.contains(&0x3fa),
            victory_story_flags: [
                StoryFlag::RegalFullNameRevealed,
                StoryFlag::PreseaDefaultCostumeEnabled,
            ]
            .map(|flag| events.world.event_flags.contains(&flag.raw())),
            overlimit_boost: party
                .new_game_plus
                .benefits
                .contains(&resonance_content::grade::Benefit::IncreasedTension),
        };
        Ok(Self {
            snapshot,
            party,
            setup,
            options,
            data: session.data().clone(),
            menus: events
                .resources()
                .menu_data
                .clone()
                .context("battle has no menu data")?,
            gameplay_random,
        })
    }
    /// The worker owns selection, CPU decoding and the final library snapshot.
    /// Drop binding tables, unselected media and source models before returning
    /// control to the render thread.
    pub(super) fn prepare(
        self,
        cache: &mut super::loading::Cache,
        diagnostics: resonance_content::diagnostics::Diagnostics,
        cancelled: &impl Fn() -> bool,
    ) -> Result<Package> {
        let Self {
            mut snapshot,
            party,
            setup,
            options,
            data,
            menus,
            gameplay_random,
        } = self;
        let entry_seed = options.random_seed;
        let common = cache.common.get();
        let inputs = encounter::Assets::capture(
            &mut snapshot,
            &menus,
            &data,
            &party,
            encounter::Capture::Battle(
                setup,
                common.as_ref().and_then(|common| common.battle.as_deref()),
            ),
            diagnostics.clone(),
            cancelled,
        )?;
        let (mut assets, mut prepared, selected) = inputs.prepare_named(&menus, options)?;
        let audio = super::battle_audio::Assets::capture_named(
            &assets.audio,
            &selected,
            &mut snapshot,
            diagnostics.clone(),
            &mut cache.audio,
            cancelled,
        )?;
        audio.install_defeat_voice_clocks(&mut prepared);
        capture_view_files(&mut snapshot)?;
        assets.files = Files::from_snapshot(snapshot, cancelled, diagnostics)?;
        let enemies = enemy_hud(&assets, &prepared)?;
        // The view retains its diagnostic and skip policy for invalid stages.
        let scenery_models = if assets.stage.validate().is_ok() {
            resonance_game::battle::stage::Model::load(&assets.files, &assets.stage)?
        } else {
            Default::default()
        };
        let cutins = assets
            .cutins()
            .into_iter()
            .map(|(id, art)| (id, art.clone()))
            .collect();
        Ok(Package {
            assets: Box::new(ViewAssets {
                files: Arc::new(assets.files),
                ui: assets.ui,
                game_over: assets.game_over,
                stage: assets.stage,
                unison: assets.unison,
                enemies,
                authored_cutins: assets.authored_cutins,
                cutins,
            }),
            catalogue: assets.catalogue,
            scenery_models,
            prepared,
            audio,
            party,
            menus,
            data,
            gameplay_random,
            entry_seed,
        })
    }
}

/// Only the artwork and labels consumed when constructing the scene.
struct ViewAssets {
    files: Arc<Files>,
    ui: resonance_content::battle_ui::Art,
    game_over: Option<resonance_game::game_over::Assets>,
    stage: resonance_content::battle_stage::Stage,
    unison: Arc<resonance_content::battle_unison::Catalogue>,
    enemies: Vec<super::field_ui::BattleEnemyHud>,
    authored_cutins: BTreeMap<resonance_battle::ArteScene, resonance_content::font::UiTexture>,
    cutins: Vec<(
        resonance_battle::ArteScene,
        resonance_content::battle_scene::Texture,
    )>,
}

pub(super) struct Package {
    assets: Box<ViewAssets>,
    pub scenery_models: BTreeMap<u8, resonance_game::battle::stage::Model>,
    pub prepared: encounter::Prepared,
    pub audio: Arc<super::battle_audio::Assets>,
    pub party: Party,
    pub menus: Arc<MenuData>,
    pub data: Arc<SessionData>,
    pub catalogue: Arc<resonance_content::arte::Catalogue>,
    pub gameplay_random: resonance_events::GameplayRandom,
    pub entry_seed: u64,
}

#[derive(Resource)]
pub(super) struct Owner {
    request: Request,
    phase: Phase,
    input_tick: u32,
    publish_field: bool,
}
impl Owner {
    fn scene(&self) -> Option<&Scene> {
        match &self.phase {
            Phase::Scene(scene) => Some(scene),
            _ => None,
        }
    }

    fn scene_mut(&mut self) -> Option<&mut Scene> {
        match &mut self.phase {
            Phase::Scene(scene) => Some(scene),
            _ => None,
        }
    }

    pub(super) fn capturing_arte_binding(&self) -> bool {
        self.scene()
            .and_then(|scene| scene.candidate.as_ref())
            .is_some_and(results::Candidate::capturing_arte_binding)
    }

    pub(crate) fn benchmark_counts(&self) -> Option<[u64; 8]> {
        let scene = self.scene()?;
        let frame = scene.frame.as_ref()?;
        Some([
            frame.update,
            u64::from(scene.core.ledger().combat_ticks),
            frame
                .actors
                .iter()
                .filter(|a| matches!(a.activity, resonance_battle::Activity::Casting { .. }))
                .count() as u64,
            frame.actors.iter().filter(|a| a.cast_releasing).count() as u64,
            frame.spell_origins.len() as u64,
            scene.particles.len() as u64,
            frame.projectiles.len() as u64,
            frame.actions.len() as u64,
        ])
    }

    pub(super) fn crash_context(&self) -> String {
        let mut text = String::new();
        let _ = self.write_crash_context(&mut text);
        text
    }

    pub(super) fn write_crash_context(&self, out: &mut impl std::fmt::Write) -> std::fmt::Result {
        write!(out, "Battle: ")?;
        match &self.phase {
            Phase::Loading(_) => write!(out, "loading")?,
            Phase::Failed => write!(out, "failed")?,
            Phase::Scene(scene) => {
                write!(
                    out,
                    "scene; state={:?}; published tick={:?}; seed={}",
                    scene.state, scene.published_tick, scene.entry_seed
                )?;
                if let Some(error) = &scene.failure {
                    write!(out, "; failure={error:#}")?;
                }
            }
        }
        writeln!(
            out,
            "; input tick={}; setup={:?}",
            self.input_tick, self.request.setup
        )
    }
    pub(super) fn prompt_party(&self) -> Option<&resonance_events::party::Party> {
        Some(self.scene()?.candidate.as_ref()?.persistent_party())
    }

    /// The menu borrows its draft only while running the script. Presentation
    /// reads it from the candidate and animates on the same clock as the HUD.
    pub(super) fn menu_editor(&self) -> Option<(&resonance_game::menu::Menu, &Party, u32)> {
        let scene = self.active_scene()?;
        if scene.lifecycle.event().is_some() || !uses_menu_canvas(scene) {
            return None;
        }
        let candidate = scene.candidate.as_ref()?;
        let menu = candidate.editor()?;
        let script = candidate.command_script()?;
        // A replacement strip can take over the entire display. A child
        // opened directly by the strip can itself be that replacement.
        if !script.themed() && script.instance != menu.script_instance() {
            return None;
        }
        Some((menu, candidate.menu_party(), self.input_tick))
    }

    pub(super) fn republish(&mut self) {
        if let Some(scene) = self.scene_mut() {
            scene.published_tick = None;
        }
    }

    pub(super) fn failed(&self) -> bool {
        matches!(self.phase, Phase::Failed)
    }

    /// The submitted battle view can be shown while the opening camera is still held.
    fn visible_scene(&self) -> Option<&Scene> {
        self.scene().filter(|scene| {
            matches!(scene.state, SceneState::Revealing | SceneState::Active)
                && scene.menu_ready
                && scene.failure.is_none()
        })
    }

    fn active_scene(&self) -> Option<&Scene> {
        self.visible_scene()
            .filter(|scene| scene.state == SceneState::Active)
    }

    pub(crate) fn view_ready(&self) -> bool {
        self.visible_scene().is_some()
    }

    pub(super) fn presenting(&self) -> bool {
        self.active_scene().is_some()
    }

    pub(crate) fn event(&self) -> Option<&resonance_game::battle::event::Playback> {
        self.scene()?.lifecycle.event()
    }

    #[cfg(all(test, feature = "preparation-trace"))]
    pub(crate) fn frame_update(&self) -> Option<u64> {
        Some(self.scene()?.frame.as_ref()?.update)
    }

    pub(super) fn model_particle_stats(&self) -> Option<super::battle_view::ModelParticleStats> {
        Some(self.scene()?.view.model_particle_stats())
    }
}
enum Phase {
    Loading(super::loading::BattlePending),
    Scene(Box<Scene>),
    Failed,
}

fn diagnostics(world: &World) -> resonance_content::diagnostics::Diagnostics {
    super::diagnostics::policy(world)
}

/// A missing mandatory battle input cannot produce a meaningful outcome. Keep
/// the application usable without completing its caller or saving guessed state.
fn finish_failed(world: &mut World, owner: Owner) {
    super::transition_metrics::failed(world);
    // manage() has removed this owner from the world. Preserve it before
    // recording the world or retiring the scene, including when logs are off.
    let context = owner.crash_context();
    super::diagnostics::remember_failure("battle", &context);
    error!("Battle failure: {context}");
    super::diagnostics::record(world, true);
    if diagnostics(world).paranoid() {
        let request = owner.request.clone();
        retire(world, owner, false);
        world.insert_resource(Owner {
            request,
            phase: Phase::Failed,
            input_tick: 0,
            publish_field: false,
        });
        super::diagnostics::fatal(world, "battle", anyhow::anyhow!(context));
    } else {
        retire(world, owner, false);
        if let Err(error) = super::game_over::return_to_title(world) {
            let _ = diagnostics(world).report("return from failed battle", error);
        }
    }
}

struct Scene {
    view: super::battle_view::View,
    hud: super::field_ui::BattleHud,
    dialogue: Option<super::field_ui::DialogueOverlay>,
    event_models: Option<event_models::State>,
    game_over: Option<super::field_ui::GameOverArt>,
    audio: Arc<super::battle_audio::Assets>,
    settings: resonance_content::menu_data::CustomizeSettings,
    core: Battle,
    feedback: feedback::Feedback,
    effects: resonance_battle::Effects,
    particles: Vec<resonance_battle::ParticleFrame>,
    lifecycle: lifecycle::Lifecycle,
    candidate: Option<results::Candidate>,
    characters: Vec<resonance_content::characters::Key>,
    action_names: BTreeMap<resonance_battle::ActionKey, String>,
    music: resonance_content::music::Key,
    frame: Option<BattleFrame>,
    published_tick: Option<u32>,
    prediction_revision: u64,
    smoothing: interpolation::Cache,
    camera: Option<Entity>,
    target: RenderTarget,
    state: SceneState,
    menu_ready: bool,
    failure: Option<anyhow::Error>,
    completed: Option<results::Completed>,
    entry_seed: u64,
    preparing_since: std::time::Instant,
    diagnostics: resonance_content::diagnostics::Diagnostics,
}

impl Scene {
    fn feedback_paused(&self) -> bool {
        self.frame
            .as_ref()
            .is_none_or(|frame| frame.clock.feedback_paused())
    }
}

/// Each state waits for a real render submission, then simulation owns the scene.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum SceneState {
    Warming,
    Activating,
    Revealing,
    Active,
}

/// Title, field, world and battle share session preferences independently of saves.
#[derive(Resource, Default, Deref, DerefMut)]
pub(super) struct MenuMemory(resonance_game::battle::command::Memory);

impl MenuMemory {
    pub(super) fn retained(world: &World) -> resonance_game::menu::script::UiState {
        world
            .get_resource::<Self>()
            .map(|m| m.ui.clone())
            .unwrap_or_default()
    }
}

/// Used by every field simulation and rendering pass, including standalone
/// captures which do not install the live scene owner.
pub(super) fn field_running(
    session: Option<Res<super::new_game::Session>>,
    resident: Option<Res<super::loading::Resident>>,
) -> bool {
    !session.is_some_and(|session| session.events().battle_pending())
        && !resident.is_some_and(|resident| resident.battle.load(Ordering::Acquire))
}

/// The request-producing update still publishes its final field pose and UI.
/// Simulation keeps using field_running; this gate admits only publication.
pub(super) fn field_presenting(
    owner: Option<Res<Owner>>,
    resident: Option<Res<super::loading::Resident>>,
) -> bool {
    owner.as_ref().is_some_and(|owner| owner.publish_field)
        || !resident.is_some_and(|resident| resident.battle.load(Ordering::Acquire))
}

fn publish_field(owner: Option<ResMut<Owner>>) {
    if let Some(mut owner) = owner {
        owner.publish_field = false;
    }
}

#[derive(SystemSet, Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub(super) struct PublishBattle;

pub(super) fn configure_publication(app: &mut App) {
    app.configure_sets(
        PostUpdate,
        PublishBattle
            .after(bevy::transform::TransformSystems::Propagate)
            // Cache the lens selected for this frame before drawing the world and HUD.
            .before(bevy::camera::CameraUpdateSystems)
            .before(bevy::asset::AssetEventSystems)
            // Layer::show queues Visibility changes. CheckVisibility consumes
            // InheritedVisibility, so these must reach propagation in this
            // same composed frame, including a newly opened menu.
            .before(bevy::camera::visibility::VisibilitySystems::VisibilityPropagate)
            .before(bevy::camera::visibility::VisibilitySystems::CalculateBounds)
            .before(bevy::camera::visibility::VisibilitySystems::UpdateFrusta)
            .before(bevy::camera::visibility::VisibilitySystems::CheckVisibility),
    );
}

pub(super) fn install(app: &mut App) {
    configure_publication(app);
    app.init_resource::<input::Controls>()
        .init_resource::<MenuMemory>()
        .init_resource::<rumble::State>()
        .add_systems(
            PreUpdate,
            input::gather
                .after(bevy::input::InputSystems)
                .after(crate::input::HostActions)
                .run_if(not(resource_exists::<super::saves::ScenarioInput>)),
        )
        .add_systems(
            FixedPreUpdate,
            input::gather
                .after(bevy::input::InputSystems)
                .run_if(resource_exists::<super::saves::ScenarioInput>),
        )
        .add_systems(
            Update,
            manage
                .after(super::field_view::FieldPreparation)
                .after(super::loading::party::update),
        )
        .add_systems(Update, prepare.after(manage))
        .add_systems(PostUpdate, publish_field.after(super::field_audit::check))
        .add_systems(
            FixedUpdate,
            advance
                .after(super::field_view::advance_live)
                .after(super::timing::advance_clock),
        )
        .add_systems(Update, prediction::update.after(prepare))
        .add_systems(PostUpdate, render.in_set(PublishBattle))
        .add_systems(PostUpdate, rumble::present.after(PublishBattle));
    super::battle_view::install(app);
    transition::install(app);
}

/// Move the exact request only after the worker is owned. Neither preparation
/// failure nor cancellation retires the retained event VM or its party state.
fn start_pending(world: &mut World) -> Option<Owner> {
    if world.contains_resource::<super::battle_audio::Playback>() {
        return None;
    }
    let mut request = world
        .get_resource::<super::new_game::Session>()?
        .events()
        .world
        .battle_request
        .clone()?;
    if !request.is_pending() {
        return None;
    }
    // The pending battle suppresses the ordinary audio update. Reconcile
    // its mixer and drain outgoing commands before transferring ownership.
    match super::field_audio::prepare_handoff(world) {
        Ok(true) => {}
        Ok(false) => return None,
        Err(error) => {
            super::diagnostics::fatal(world, "battle entry audio", error);
            return None;
        }
    }
    if let Some(from) = super::transition_metrics::Place::current(world) {
        super::transition_metrics::begin(world, from, super::transition_metrics::Place::Battle);
    }
    let assets_ready = super::loading::party::battle_ready(world);
    if matches!(assets_ready, Ok(false)) {
        return None;
    }
    info!(
        "Battle requested: id={}, setup={:?}",
        request.id(),
        request.setup
    );
    super::diagnostics::record(world, true);
    let _audio_owner = debug_span!(
        "battle_audio_owner",
        request = request.id(),
        phase = "entry"
    )
    .entered();
    let result = assets_ready.and_then(|_| {
        let resident = world.resource::<super::loading::Resident>();
        let entry = Entry::capture(
            world.resource::<super::new_game::Session>(),
            &request,
            resident,
        )?;
        request.setup = entry.setup.clone();
        let seed = entry.options.random_seed;
        let pending = super::loading::BattlePending::battle(entry, resident)?;
        transition::begin(world, seed, &request)?;
        Ok(pending)
    });
    let phase = match result {
        Ok(task) => Phase::Loading(task),
        Err(error) => {
            if let Err(error) = diagnostics(world).report("battle preparation", error) {
                super::diagnostics::fatal(world, "battle preparation", error);
            }
            Phase::Failed
        }
    };
    let resident = world.resource::<super::loading::Resident>();
    resident.battle.store(true, Ordering::Release);
    resident
        .active
        .store(matches!(phase, Phase::Failed), Ordering::Release);
    world
        .resource_mut::<super::field_view::Controls>()
        .clear_actions();
    world.resource_mut::<input::Controls>().reset();
    if let Some(mut controls) = world.get_resource_mut::<super::overworld::Controls>() {
        *controls = Default::default();
    }
    world
        .resource_mut::<super::new_game::Session>()
        .events_mut()
        .world
        .battle_request
        .take();
    Some(Owner {
        request,
        phase,
        input_tick: 0,
        publish_field: true,
    })
}

fn manage(world: &mut World) {
    retry_audio(world);
    let Some(mut owner) = world
        .remove_resource::<Owner>()
        .or_else(|| start_pending(world))
    else {
        return;
    };
    let _audio_owner = debug_span!(
        "battle_audio_owner",
        request = owner.request.id(),
        phase = "manage"
    )
    .entered();
    if matches!(owner.phase, Phase::Failed) {
        finish_failed(world, owner);
        return;
    }
    if !owner.request.is_pending() || !world.contains_resource::<super::new_game::Session>() {
        retire(world, owner, false);
        return;
    }
    if let Phase::Scene(scene) = &mut owner.phase {
        if let Some(error) = scene.failure.take().or_else(|| scene.view.check().err()) {
            if let Err(error) = scene.diagnostics.report("battle", error) {
                super::diagnostics::fatal(world, "battle", error);
            }
            finish_failed(world, owner);
            return;
        }
        let Some(completed) = scene.completed.take() else {
            world.insert_resource(owner);
            return;
        };
        if scene.core.is_diagnostic() {
            let _ = diagnostics(world).report(
                "battle result",
                anyhow::anyhow!("diagnostic battle finished; persistent result discarded"),
            );
            finish_failed(world, owner);
            return;
        }
        if completed.result == resonance_battle::BattleResult::Defeat
            && owner.request.setup.defeat == resonance_events::battle::DefeatPolicy::GameOver
        {
            let Some(art) = scene.game_over.take() else {
                scene.failure = Some(anyhow::anyhow!(
                    "fatal defeat has no prepared game-over artwork"
                ));
                world.insert_resource(owner);
                return;
            };
            if !art.ready(world.resource::<Assets<Image>>()) {
                scene.game_over = Some(art);
                scene.failure = Some(anyhow::anyhow!(
                    "game-over artwork lost its prepared resources"
                ));
                world.insert_resource(owner);
                return;
            }
            let request = owner.request.clone();
            // Defeat music and the retained pending caller pass to Game Over;
            // no successful field callback or battle-audio End is issued.
            dispose(world, owner, None);
            if let Err(error) = super::game_over::enter(world, art) {
                if let Err(error) = diagnostics(world).report("Game-over entry", error) {
                    super::diagnostics::fatal(world, "Game-over entry", error);
                }
                world.insert_resource(Owner {
                    request,
                    phase: Phase::Failed,
                    input_tick: 0,
                    publish_field: false,
                });
            }
            return;
        }
        if let Err(error) = commit(world, &owner.request, completed) {
            scene.failure = Some(error);
            world.insert_resource(owner);
        } else {
            retire(world, owner, true);
        }
        return;
    }
    if let Phase::Loading(task) = &owner.phase
        && let Some(result) = task.poll().transpose()
    {
        match result.flatten().and_then(|package| scene(world, package)) {
            Ok(mut scene) => {
                if let Err(error) = begin_audio(world, &scene) {
                    scene.failure = Some(error);
                }
                owner.phase = Phase::Scene(Box::new(scene));
            }
            Err(error) => {
                if let Err(error) = diagnostics(world).report("battle preparation", error) {
                    super::diagnostics::fatal(world, "battle preparation", error);
                }
                owner.phase = Phase::Failed;
                world
                    .resource::<super::loading::Resident>()
                    .active
                    .store(false, Ordering::Release);
            }
        }
    }
    world.insert_resource(owner);
}

fn begin_audio(world: &mut World, scene: &Scene) -> Result<()> {
    ensure!(
        !world.contains_resource::<super::battle_audio::Playback>(),
        "battle audio already owned"
    );
    let mut control = world
        .get_resource_mut::<super::field_audio::Control>()
        .context("battle needs the retained audio mixer")?;
    let playback = super::battle_audio::Playback::begin(
        &mut control,
        scene.audio.clone(),
        (&scene.settings).into(),
        Some(scene.music.clone()),
    )?;
    world.insert_resource(playback);
    Ok(())
}

pub(super) fn retry_audio(world: &mut World) {
    handoff_audio(world, None);
}

fn handoff_audio(world: &mut World, resume_field: Option<bool>) {
    use super::field_audio::{Control, recover_handoff};
    let Some(mut playback) = world.remove_resource::<super::battle_audio::Playback>() else {
        return;
    };
    let Some(mut control) = world.get_resource_mut::<Control>() else {
        return;
    };
    let result = match resume_field {
        Some(resume) => playback.finish(&mut control, resume),
        None => playback.retry(&mut control),
    };
    // A timed-out or retired mixer can be replaced once the field owns audio again.
    let result = match result {
        Err(error) if playback.returning() => recover_handoff(world, error),
        result => result,
    };
    if !matches!(result, Ok(true)) {
        world.insert_resource(playback);
    }
    if let Err(error) = result {
        crate::diagnostics::fatal(world, "Battle audio handoff failed", error);
    }
}

/// Hidden formations use a neutral label, independent of Monster Book knowledge.
fn enemy_hud(
    assets: &encounter::Assets,
    prepared: &encounter::Prepared,
) -> Result<Vec<super::field_ui::BattleEnemyHud>> {
    let mut groups = Vec::new();
    for (index, resource) in assets.enemies.resources.iter().enumerate() {
        let enemy = &resource.monster;
        let name = if resource.hidden_name {
            assets.ui.captions.unknown_enemy.clone()
        } else {
            enemy.name.clone()
        };
        // Enemy portraits share the effect bank's icon atlas.
        let icon = assets
            .enemy_effects(index)
            .and_then(|bank| bank.art.as_ref())
            .and_then(|art| art.textures.get(&14))
            .and_then(|textures| textures.first())
            .and_then(|texture| texture.images.first())
            .map(|icon| {
                let checked = assets
                    .files
                    .read(&icon.path)
                    .and_then(|bytes| super::field_ui::EnemyIcon::prepare(icon, &bytes));
                assets
                    .files
                    .diagnostics()
                    .attempt("battle enemy icon", checked)
            })
            .transpose()?
            .flatten();
        groups.push((name, icon));
    }
    let mut active_groups = BTreeMap::new();
    for resource in assets
        .enemies
        .spawns
        .iter()
        .map(|spawn| spawn.resource)
        .collect::<std::collections::BTreeSet<_>>()
    {
        let group = active_groups.len();
        active_groups
            .entry(assets.enemies.resources[resource].key.clone())
            .or_insert(group);
    }
    let party_count = prepared.characters.len();
    ensure!(
        prepared.core.actors().len() == party_count + assets.enemies.spawns.len(),
        "enemy HUD roster differs from prepared battle"
    );
    assets
        .enemies
        .spawns
        .iter()
        .enumerate()
        .map(|(index, spawn)| {
            let (name, icon) = groups
                .get(spawn.resource)
                .context("enemy HUD group is not prepared")?;
            Ok(super::field_ui::BattleEnemyHud {
                actor: ActorId::from_index(party_count + index)?,
                group: u8::try_from(active_groups[&assets.enemies.resources[spawn.resource].key])?,
                name: name.clone(),
                icon: icon.clone(),
            })
        })
        .collect()
}

fn action_names(
    battle: &Battle,
    actors: &[(ActorId, resonance_content::characters::Key)],
    menus: &MenuData,
    files: &Files,
    feedback: &resonance_game::battle::feedback::Feedback,
) -> BTreeMap<resonance_battle::ActionKey, String> {
    actors
        .iter()
        .flat_map(|(actor, _)| battle.prepared_techniques(*actor))
        .map(|prepared| (prepared.action, prepared.catalogue))
        .chain(
            feedback
                .action_catalogues
                .iter()
                .map(|(&action, &catalogue)| (action, catalogue)),
        )
        .chain(
            feedback
                .casting
                .iter()
                .map(|(&action, cast)| (action, cast.catalogue)),
        )
        .filter_map(|(action, catalogue)| {
            // Missing optional text is reported if this action emits a notice.
            files
                .catalogue::<resonance_content::arte::document::Entry>()
                .ok()
                .and_then(|entries| entries.key(usize::from(catalogue.0)).ok())
                .and_then(|key| menus.technique_text(key).ok())
                .map(|text| (action, text.name.clone()))
        })
        .collect()
}

/// Battle shading owns this dependency even when the suspended scene is the
/// overworld, which does not prepare or load the field's toon ramp.
pub(super) fn capture_view_files(
    snapshot: &mut resonance_content::library::Snapshot,
) -> Result<()> {
    snapshot.read(
        resonance_content::model_preview::document::TOON_RAMP,
        resonance_content::preparation::ASSET_LIMIT,
    )?;
    Ok(())
}

fn scene(world: &mut World, package: Package) -> Result<Scene> {
    let target = world
        .query_filtered::<&RenderTarget, With<super::FieldCamera>>()
        .single(world)?
        .clone();
    construct_scene(world, package, target)
}

fn construct_scene(world: &mut World, package: Package, target: RenderTarget) -> Result<Scene> {
    let diagnostics = diagnostics(world);
    let Package {
        assets,
        scenery_models,
        mut prepared,
        audio,
        party,
        menus,
        data,
        catalogue,
        gameplay_random,
        entry_seed,
    } = package;
    let assets = *assets;
    let action_names = action_names(
        &prepared.core,
        &prepared.results.actors,
        &menus,
        &assets.files,
        &prepared.feedback,
    );
    *world
        .resource::<super::loading::Resident>()
        .files
        .write()
        .unwrap() = Some(assets.files.clone());
    let server = world.resource::<AssetServer>().clone();
    // Install the battle snapshot before any asynchronous asset-server reads.
    let toon = server
        .load_builder()
        .with_settings(|settings: &mut bevy::image::ImageLoaderSettings| {
            settings.sampler = bevy::image::ImageSampler::linear();
        })
        .load(resonance_content::model_preview::document::TOON_RAMP);
    let texture_formats = world
        .get_resource::<bevy::image::CompressedImageFormatSupport>()
        .map_or(bevy::image::CompressedImageFormats::NONE, |formats| {
            formats.0
        });
    let ui_resident = world.resource::<super::field_ui::Resident>().clone();
    let (mut hud, game_over, dialogue) = world.resource_scope(
        |world, mut materials: Mut<Assets<super::field_ui::Surface>>| {
            let mut images = world.resource_mut::<Assets<Image>>();

            let mut hud = super::field_ui::BattleHud::load(
                assets.ui,
                menus.clone(),
                data.clone(),
                |path| Ok(assets.files.read(path)?.to_vec()),
                &assets.enemies,
                prepared.results.formation_count > 1,
                &server,
                &mut materials,
                &mut images,
                &diagnostics,
                &ui_resident,
            )?;

            let game_over = assets
                .game_over
                .as_ref()
                .map(|art| match ui_resident.game_over() {
                    Some(common) => Ok(common),
                    None => super::field_ui::GameOverArt::load(
                        art,
                        &mut materials,
                        &mut images,
                        texture_formats,
                    ),
                })
                .transpose()?;
            let dialogue = prepared
                .lifecycle
                .has_events()
                .then(|| {
                    hud.load_event_dialogue(
                        &assets.files,
                        &mut materials,
                        &mut images,
                        texture_formats,
                    )
                })
                .transpose()?;

            hud.load_cutins(
                assets.cutins.iter().map(|(id, art)| (*id, art)),
                &mut materials,
                &server,
            )?;

            for (&scene, portrait) in &assets.authored_cutins {
                hud.add_cutin((scene, 0), portrait, &mut materials, &server, true);
            }

            Ok::<_, anyhow::Error>((hud, game_over, dialogue))
        },
    )?;

    let event_models = prepared
        .lifecycle
        .has_events()
        .then(|| event_models::State::new(&assets.files, &mut prepared))
        .transpose()?;

    let common = world.resource::<super::loading::Resident>().common.get();
    let view = super::battle_view::View::load_with_diagnostics(
        assets.stage,
        scenery_models,
        prepared.models,
        prepared.accessories,
        toon,
        prepared.effects,
        prepared.trails,
        &assets.files,
        &server,
        common.as_ref().and_then(|c| c.battle.as_deref()),
        diagnostics.clone(),
        world.resource::<super::scene::SampledImages>().clone(),
    )?;

    let settings = party.settings.preferences.clone();
    hud.settings(settings.clone());
    hud.configure_unison_names(&assets.unison)?;
    let mut candidate = results::Candidate::new(
        prepared.results,
        prepared.core.actors(),
        party,
        gameplay_random,
        data,
        menus,
        catalogue,
    )?;

    let core = prepared.core;
    let session = world.resource::<super::new_game::Session>();
    candidate.set_menu_scripts(match &session.scene {
        super::new_game::Scene::Field(field) => field.package.menu_scripts.clone(),
        super::new_game::Scene::World(world, _) => world
            .package
            .menu_scripts
            .clone()
            .context("missing battle menu scripts in world package")?,
    });
    let mut lifecycle = if world.contains_resource::<transition::State>() {
        prepared.lifecycle.without_entry_fade()
    } else {
        prepared.lifecycle.with_entry_color(transition::entry_color(
            session.is_field().then_some(&session.events().world),
        ))
    };
    lifecycle.restore_menu_memory(world.resource::<MenuMemory>().0.clone());
    let overlimit_anchors = prepared
        .feedback
        .actors
        .iter()
        .map(|actor| {
            actor
                .overlimit
                .as_ref()
                .map(|effect| (effect.bone, effect.scale))
        })
        .collect();
    let scene = Scene {
        view,
        hud,
        dialogue,
        event_models,
        game_over,
        audio,
        settings,
        core,
        feedback: feedback::Feedback::new(prepared.feedback, !entry_seed),
        effects: resonance_battle::Effects::new(
            prepared.effect_banks,
            Some(prepared.poison_effect),
            !entry_seed,
            diagnostics.clone(),
        )?
        .with_stun_particle(prepared.stun_particle)?
        .with_head_anchors(prepared.head_anchors)
        .with_holy_song(prepared.holy_song_effect)?
        .with_overlimit_aura(
            resonance_battle::EffectAppearance {
                member: CommonEffect::OverLimitAura.raw(),
                ..prepared.holy_song_effect
            },
            overlimit_anchors,
        )?
        .with_ambient(prepared.ambient_effect)?
        .with_passive(prepared.passive_effects)?,
        particles: Vec::new(),
        lifecycle,
        candidate: Some(candidate),
        characters: prepared.characters,
        action_names,
        music: prepared.music,
        frame: None,
        published_tick: None,
        prediction_revision: 0,
        smoothing: Default::default(),
        camera: None,
        target,
        state: SceneState::Warming,
        menu_ready: true,
        failure: None,
        completed: None,
        entry_seed,
        preparing_since: std::time::Instant::now(),
        diagnostics,
    };

    Ok(scene)
}

#[allow(clippy::too_many_arguments, clippy::type_complexity)] // Shared renderer assets and the retained camera/audio owners.
fn prepare(
    mut commands: Commands,
    mut owner: Option<ResMut<Owner>>,
    server: Res<AssetServer>,
    display: Res<super::display::Display>,
    mut assets: super::battle_view::AssetsForView,
    mut ui_surfaces: ResMut<Assets<super::field_ui::Surface>>,
    warmup: Res<super::battle_view::Warmup>,
    resident: Res<super::loading::Resident>,
    mut transition: Option<ResMut<transition::State>>,
    mut cameras: Query<
        &mut Camera,
        Or<(With<super::FieldCamera>, With<super::FieldOverlayCamera>)>,
    >,
    mut outputs: ResMut<Assets<super::materials::TitleOutput>>,
) {
    let Some(scene) = owner.as_deref_mut().and_then(Owner::scene_mut) else {
        return;
    };
    if matches!(scene.state, SceneState::Revealing | SceneState::Active) || scene.failure.is_some()
    {
        return;
    }
    let result = (|| -> Result<()> {
        ensure!(
            scene.preparing_since.elapsed().as_secs() <= 120,
            "battle GPU preparation timed out"
        );
        if !scene.hud.images_ready(
            &server,
            &mut assets.images,
            &mut ui_surfaces,
            &scene.diagnostics,
        )? {
            return Ok(());
        }
        scene.hud.prepare(&mut commands, display.0);
        if let Some(dialogue) = &mut scene.dialogue {
            dialogue.prepare(&mut commands, &mut ui_surfaces);
        }
        if let Some(art) = &mut scene.game_over {
            art.prepare(&mut commands);
        }
        if scene.camera.is_none() {
            scene.camera = Some(
                commands
                    .spawn((
                        Camera2d,
                        Msaa::Off,
                        Camera {
                            order: -3,
                            is_active: false,
                            clear_color: ClearColorConfig::None,
                            ..default()
                        },
                        scene.target.clone(),
                        RenderLayers::layer(super::battle_view::LAYER),
                        super::camera::overlay_alignment(),
                        overlay_projection(display.0),
                    ))
                    .id(),
            );
        }
        if !scene
            .view
            .prepare(&mut commands, &server, &mut assets, &warmup, &scene.target)?
        {
            return Ok(());
        }
        if scene.state == SceneState::Warming {
            if let Some(transition) = &transition
                && !transition.ready()?
            {
                return Ok(());
            }
            super::materials::TitleOutput::update(&mut outputs, |brightness| {
                brightness.x = 1.;
                brightness.y = 0.;
            });
            scene.view.activate(&mut commands, scene.target.clone())?;
            super::battle_view::activate_camera(
                &mut commands,
                scene.camera.context("battle HUD camera missing")?,
                scene.target.clone(),
                overlay_projection(display.0),
                -3,
            );
            for entity in scene
                .hud
                .entities()
                .chain(
                    scene
                        .dialogue
                        .iter()
                        .flat_map(|dialogue| dialogue.entities()),
                )
                .chain(scene.game_over.iter().flat_map(|art| art.entities()))
            {
                commands.entity(entity).insert((
                    RenderLayers::layer(super::battle_view::LAYER),
                    Visibility::Hidden,
                ));
            }
            for mut camera in &mut cameras {
                camera.is_active = false;
            }
            // Keep startup feedback queued for the first visible update.
            let mut frame = scene.core.snapshot();
            scene
                .core
                .advance_models(&mut frame, resonance_battle::BattleClock::Held, false)?;
            scene.lifecycle.apply_view(&mut frame)?;
            if let Some(event) = scene.lifecycle.event() {
                scene
                    .event_models
                    .as_mut()
                    .context("battle event models are not prepared")?
                    .apply(event, &mut frame)?;
            }
            scene.frame = Some(frame);
            scene.state = SceneState::Activating;
            return Ok(());
        }
        if !scene.view.finish_activation()? || !scene.menu_ready {
            return Ok(());
        }
        if let Some(shatter) = transition.as_mut() {
            shatter.start_shatter(scene);
        } else {
            scene.state = SceneState::Active;
        }
        info!(
            "Battle ready; seed={}; tick={:?}; preparation={:.3}s",
            scene.entry_seed,
            scene.published_tick,
            scene.preparing_since.elapsed().as_secs_f64()
        );
        resident.active.store(true, Ordering::Release);
        Ok(())
    })();
    if let Err(error) = result {
        error!("Battle scene preparation failed: {error:#}");
        // Keep the candidate and field owner intact for diagnostics; no caller
        // completion or persistent writeback can occur on this path.
        scene.failure = Some(error);
        resident.active.store(false, Ordering::Release);
    }
}

pub(super) fn overlay_projection(resolution: super::Resolution) -> Projection {
    let size = resolution.ui_size();
    Projection::Orthographic(OrthographicProjection {
        scaling_mode: ScalingMode::Fixed {
            width: size.x,
            height: size.y,
        },
        ..OrthographicProjection::default_2d()
    })
}

fn restore_reader(world: &mut World) {
    let files = world
        .get_resource::<super::new_game::Session>()
        .map(|session| session.files());
    let resident = world.resource::<super::loading::Resident>();
    *resident.files.write().unwrap() = files;
    resident.active.store(true, Ordering::Release);
}

fn retire(world: &mut World, owner: Owner, resume: bool) {
    if matches!(&owner.phase, Phase::Scene(scene) if scene.state == SceneState::Active)
        && let Some(to) = super::transition_metrics::Place::current(world)
    {
        super::transition_metrics::begin(world, super::transition_metrics::Place::Battle, to);
    }
    dispose(world, owner, Some(resume));
    restore_reader(world);
    world
        .resource::<super::loading::Resident>()
        .battle
        .store(false, Ordering::Release);
}

fn dispose(world: &mut World, mut owner: Owner, audio_return: Option<bool>) {
    super::sparse_animation::affine::reset(world);
    transition::dispose(world);
    if let Phase::Scene(scene) = &mut owner.phase {
        world.resource_mut::<MenuMemory>().0 =
            scene.lifecycle.take_menu_memory(scene.candidate.as_mut());
    }
    let _audio_owner = debug_span!(
        "battle_audio_owner",
        request = owner.request.id(),
        phase = "dispose"
    )
    .entered();
    if audio_return.is_some() {
        handoff_audio(world, audio_return);
    }
    if let Phase::Scene(scene) = owner.phase {
        let Scene {
            view,
            hud,
            dialogue,
            camera,
            game_over,
            ..
        } = *scene;
        let mut view = view;
        view.reset_model_bindings(
            &mut world.resource_mut::<Assets<super::materials::TitleSurface>>(),
        );
        view.despawn(&mut world.commands());
        hud.despawn(world);
        if let Some(dialogue) = dialogue {
            dialogue.despawn(world);
        }
        if let Some(art) = game_over {
            art.despawn(world);
        }
        if let Some(camera) = camera {
            world.despawn(camera);
        }
    }
    for mut camera in world.query_filtered::<&mut Camera, Or<(With<super::FieldCamera>, With<super::FieldOverlayCamera>)>>().iter_mut(world) {
        camera.is_active = true;
    }
    let white_fade = world
        .get_resource::<super::new_game::Session>()
        .and_then(|session| {
            session
                .events()
                .world
                .fade
                .as_ref()
                .filter(|fade| fade.white)
                .map(|fade| fade.alpha(session.events().tick()) as u8 as f32 / 255.)
        })
        .unwrap_or(0.);
    super::materials::TitleOutput::update(
        &mut world.resource_mut::<Assets<super::materials::TitleOutput>>(),
        |brightness| {
            brightness.x = 1.;
            brightness.y = white_fade;
        },
    );
    world.resource_mut::<input::Controls>().clear();
    if let Some(mut controls) = world.get_resource_mut::<super::overworld::Controls>() {
        *controls = Default::default();
    }
    world
        .resource_mut::<super::field_view::Controls>()
        .clear_actions();
}

#[allow(clippy::too_many_arguments)] // One fixed visit joins retained session, device input and mixer acknowledgements.
fn advance(
    owner: Option<ResMut<Owner>>,
    mut controls: ResMut<input::Controls>,
    playback: Option<ResMut<super::battle_audio::Playback>>,
    mut session: Option<ResMut<super::new_game::Session>>,
    scenario: Option<ResMut<super::saves::ScenarioInput>>,
) {
    let _timer = crate::performance::smoothing_profile::Timer::start(4);
    let Some(mut owner) = owner.filter(|owner| !owner.failed()) else {
        controls.clear();
        return;
    };
    if !owner.presenting() {
        controls.discard();
        return;
    }
    let request = owner.request.id();
    let tick = owner.input_tick;
    owner.input_tick = owner.input_tick.wrapping_add(1);
    let Phase::Scene(scene) = &mut owner.phase else {
        controls.discard();
        return;
    };
    if scene.completed.is_some() {
        controls.discard();
        return;
    }
    let _audio_owner = debug_span!(
        "battle_audio_owner",
        request,
        input_tick = tick,
        update_before = scene.frame.as_ref().map(|frame| frame.update),
        g_before = scene.core.ledger().elapsed_ticks,
        c_before = scene.core.ledger().combat_ticks
    )
    .entered();
    let result = (|| -> Result<()> {
        let mut playback = playback.context("active battle lost its audio owner")?;
        let input = controls.sample();
        if let Some(mut scenario) = scenario {
            scenario.acknowledge_input();
        }
        let session = session
            .as_mut()
            .context("battle lost its retained session")?;
        session.advance_play_time();
        let voice_busy = playback.busy_voices();
        scene.feedback.occupied_voices = playback.occupied_voices();
        let mut frame = Simulation {
            core: &mut scene.core,
            lifecycle: &mut scene.lifecycle,
            candidate: scene
                .candidate
                .as_mut()
                .context("battle result candidate was already consumed")?,
            feedback: &mut scene.feedback,
            effects: &mut scene.effects,
            event_models: scene.event_models.as_mut(),
            particles: &mut scene.particles,
        }
        .step(
            &input,
            scene.frame.as_ref(),
            &mut Presentation {
                hud: &mut scene.hud,
                audio: &mut playback,
                diagnostics: &scene.diagnostics,
            },
            voice_busy,
        )?;
        if let Some(error) = scene.lifecycle.take_menu_failure() {
            scene.diagnostics.report("battle menu script", error)?;
        }
        let paused = frame.clock.feedback_paused();
        update_hud(
            &mut scene.hud,
            &frame,
            &scene.action_names,
            &scene.feedback.resources,
            &scene.diagnostics,
            paused,
        )?;
        let _audio_frame = debug_span!(
            "battle_audio_frame",
            update = frame.update,
            g = scene.core.ledger().elapsed_ticks,
            c = scene.core.ledger().combat_ticks
        )
        .entered();
        for event in scene.lifecycle.take_command_events() {
            use resonance_game::battle::command::Event;
            match event {
                Event::Cue(cue) => playback.menu_cue(cue)?,
                Event::VoiceStreamsPaused(paused) => playback.pause_voice_streams(paused)?,
            }
        }
        let event_audio = scene.lifecycle.take_event_audio();
        if !event_audio.is_empty() {
            playback.event_audio(event_audio)?;
        }
        let camera = audio_camera(&frame)?;
        playback.update_scene_mix(scene.core.scene_owners())?;
        playback.dispatch(&frame.cues, |point| {
            // None selects the general effects volume. Keep off-camera battle sounds centered.
            Some(camera.point(point).map_or(320., |[x, _]| x))
        })?;
        scene
            .hud
            .update_spoken_line(&mut playback, scene.lifecycle.command_input_kind());
        if let Some(outcome) = &frame.outcome {
            scene.completed = Some(
                scene
                    .candidate
                    .take()
                    .unwrap()
                    .finish(&scene.core, outcome)?,
            );
        }
        // Feedback changes only the published view, after simulation and audio positioning.
        scene.view.advance_feedback(&frame, paused)?;
        if scene.lifecycle.event().is_none() {
            scene
                .feedback
                .advance(&mut frame, paused, scene.effects.actor_effect_ticks());
        }
        scene.frame = Some(frame);
        Ok(())
    })();
    if let Err(error) = result {
        scene.failure = Some(error);
    }
}

/// The committed visit and its speculative branch run exactly the same CPU work.
struct Simulation<'a> {
    core: &'a mut Battle,
    lifecycle: &'a mut lifecycle::Lifecycle,
    candidate: &'a mut results::Candidate,
    feedback: &'a mut feedback::Feedback,
    effects: &'a mut resonance_battle::Effects,
    event_models: Option<&'a mut event_models::State>,
    particles: &'a mut Vec<resonance_battle::ParticleFrame>,
}
impl Simulation<'_> {
    fn input(
        &self,
        input: &input::Frame,
        previous: Option<&BattleFrame>,
        voice_busy: resonance_battle::ActorSet,
    ) -> Result<lifecycle::Input> {
        let command = input.command_input(self.lifecycle.command_controller(), self.core.actors());
        let battle_input = resonance_battle::BattleInput {
            voice_busy: Some(voice_busy),
            unison: input.unison_input(
                self.core.actors(),
                previous.and_then(|frame| frame.unison.as_ref()),
            ),
            controllers: input.actor_inputs(
                self.core.actor_ids().map(|actor| {
                    (
                        actor,
                        &self.core.actors()[actor.index()],
                        self.core.activity(actor),
                    )
                }),
                |key| self.candidate.technique_handle(key),
            )?,
            ..Default::default()
        };
        Ok(lifecycle::Input {
            battle: battle_input,
            command,
            order: input.order(),
            confirm: input.confirm(),
            cook: input.cook(),
        })
    }

    fn step(
        &mut self,
        input: &input::Frame,
        previous: Option<&BattleFrame>,
        presentation: &mut impl results::Presentation,
        voice_busy: resonance_battle::ActorSet,
    ) -> Result<BattleFrame> {
        let visit = self.input(input, previous, voice_busy)?;
        let mut frame = self
            .lifecycle
            .step(self.core, visit, self.candidate, presentation)?;
        let clock = frame.clock;
        let paused = clock.feedback_paused();
        let settle = clock == resonance_battle::BattleClock::Running
            && matches!(
                self.core.phase(),
                resonance_battle::BattlePhase::Entry | resonance_battle::BattlePhase::Combat
            );
        if self.lifecycle.event().is_none() {
            self.feedback
                .resolve(&mut frame, |cues| self.core.record_voice_requests(cues));
        }
        self.core.advance_models(&mut frame, clock, settle)?;
        if let Some(event) = self.lifecycle.event() {
            self.event_models
                .as_mut()
                .context("battle event models are not prepared")?
                .apply(event, &mut frame)?;
        }
        if self.lifecycle.event().is_none() {
            self.feedback.resolve_model_effects(&mut frame)?;
        }
        let effects = self.effects.advance(&frame, paused)?;
        frame.cues.extend(effects);
        self.effects.write_frames(self.particles);
        Ok(frame)
    }
}

struct Presentation<'a> {
    hud: &'a mut super::field_ui::BattleHud,
    audio: &'a mut super::battle_audio::Playback,
    diagnostics: &'a resonance_content::diagnostics::Diagnostics,
}
fn update_hud(
    hud: &mut super::field_ui::BattleHud,
    frame: &BattleFrame,
    action_names: &BTreeMap<resonance_battle::ActionKey, String>,
    feedback: &resonance_game::battle::feedback::Feedback,
    diagnostics: &resonance_content::diagnostics::Diagnostics,
    paused: bool,
) -> Result<()> {
    diagnostics.attempt("battle HUD update", hud.advance(frame, paused))?;
    diagnostics.attempt(
        "Unison HUD update",
        hud.advance_unison(frame, action_names, paused),
    )?;
    for cue in &frame.cues {
        if let resonance_battle::Cue::EffectNotice {
            actor,
            text,
            duration,
        } = cue
        {
            diagnostics.attempt(
                "battle effect notice",
                hud.notice_request(*actor, text, *duration, frame),
            )?;
        }
        if let resonance_battle::Cue::ItemNotice {
            actor,
            item,
            duration,
        } = cue
        {
            diagnostics.attempt(
                "battle item notice",
                hud.item_notice_request(*actor, *item, *duration, frame),
            )?;
        }
        if let Some((actor, text)) = feedback.notice(cue) {
            diagnostics.attempt(
                "battle feedback notice",
                hud.notice_request(actor, &text, 90, frame),
            )?;
        }
        if let resonance_battle::Cue::Notice {
            actor,
            action,
            duration,
        } = cue
        {
            let result = (|| {
                let name = action_names
                    .get(action)
                    .with_context(|| format!("action {action} has no prepared notice text"))?;
                hud.technique_notice_request(*actor, name, *duration, frame)
            })();
            diagnostics.attempt("battle technique notice", result)?;
        }
    }
    Ok(())
}
impl results::Presentation for Presentation<'_> {
    fn results_on_last_page(&self) -> bool {
        self.hud.results_on_last_page()
    }
    fn request(
        &mut self,
        kind: lifecycle::Request,
        results: Option<&results::Results>,
        _battle: &Battle,
    ) -> Result<()> {
        use lifecycle::Request::*;
        match kind {
            PlayMusic { track, fade_ms } => self
                .audio
                .music(Some(self.audio.native_music(track)?), fade_ms)?,
            StopMusic { fade_ms } => self.audio.music(None, fade_ms)?,
            SynchronizeResults => self.hud.synchronize_results(
                results.context("result display has no reward state")?,
                self.diagnostics,
            )?,
            NextResultPage => self.hud.next_result_page(),
            VictoryBanner | DefeatNotice | EscapeNotice => {
                self.diagnostics
                    .attempt("battle overlay", self.hud.overlay_request(kind))?;
            }
        }
        for cue in self.hud.take_result_sounds() {
            self.audio.menu_cue(cue)?;
        }
        Ok(())
    }
}

/// A failed root must stop accepting invisible commands. A failed editor
/// or target picker can return input to the working command strip.
fn recover_menu(scene: &mut Scene, root_failed: bool) -> Result<()> {
    scene.prediction_revision = scene.prediction_revision.wrapping_add(1);
    let candidate = scene
        .candidate
        .as_mut()
        .context("battle menu lost its result candidate")?;
    scene
        .lifecycle
        .recover_command_page(&mut scene.core, candidate)?;
    if root_failed {
        candidate.disable_command_script();
    }
    Ok(())
}

/// A strip link still accepts only its opening controller's input, but its
/// painter uses the same windows and roster as the shared editors.
fn uses_menu_canvas(scene: &Scene) -> bool {
    scene.lifecycle.command_input_kind() == resonance_game::battle::command::InputKind::SharedMenu
        || scene
            .candidate
            .as_ref()
            .and_then(results::Candidate::linked_menu)
            .is_some()
}

/// The page's drawing and command ownership share one success/failure boundary.
fn render_menu(
    scene: &mut Scene,
    time: crate::field_ui::HudTime,
    commands: &mut Commands,
    images: &Assets<Image>,
    server: &AssetServer,
) -> Result<bool> {
    scene.menu_ready = true;
    let shared = uses_menu_canvas(scene);
    let Some(candidate) = scene.candidate.as_ref() else {
        return Ok(false);
    };
    let Some(script) = candidate.command_script() else {
        return Ok(false);
    };
    if !shared && script.themed() && script.commands.is_empty() {
        return Ok(false);
    }
    let Some(command) = scene.lifecycle.command_frame() else {
        return Ok(false);
    };
    let editor = shared && script.themed();
    let result = if editor {
        scene
            .hud
            .render_command_page(candidate, &scene.core, &command, time, script, commands)
    } else {
        scene.hud.render_command_script(script, time, commands)
    }
    .and_then(|()| scene.hud.menu_images_ready(images, server));
    if let Ok(ready) = result {
        scene.menu_ready = ready;
        return Ok(true);
    }
    scene.hud.clear_menu(commands);
    scene.diagnostics.attempt("battle menu page", result)?;
    // A child opened by a strip link draws its own overlay. Its caller is
    // still suspended and can resume after a failed draw.
    let linked = candidate.linked_menu().is_some();
    recover_menu(scene, !editor && !linked)?;
    Ok(false)
}

fn render_command_strip(
    scene: &mut Scene,
    command: Option<&resonance_game::battle::command::Frame>,
    time: crate::field_ui::HudTime,
    commands: &mut Commands,
) -> Result<()> {
    let candidate = scene.candidate.as_ref();
    if candidate.is_some_and(results::Candidate::replaces_command_page) {
        scene.hud.hide_commands(commands);
        return Ok(());
    }
    let pending = scene.core.pending_item();
    let result = scene.hud.render_commands(
        command,
        candidate.and_then(results::Candidate::command_script),
        scene.lifecycle.formation_notice(),
        time,
        pending,
        &scene.characters,
        commands,
    );
    if result.is_err() {
        scene.hud.hide_commands(commands);
        scene.diagnostics.attempt("battle command strip", result)?;
        let strip = candidate.is_none_or(|candidate| candidate.editor_frame().is_none())
            && command.is_some_and(|command| {
                matches!(command.view, resonance_game::battle::command::View::Strip)
            });
        recover_menu(scene, strip)?;
    }
    Ok(())
}

/// Compose the ordinary HUD, command strip and translucent pages in draw order.
fn render_hud(
    scene: &mut Scene,
    time: crate::field_ui::HudTime,
    commands: &mut Commands,
    images: &Assets<Image>,
    server: &AssetServer,
) -> Result<bool> {
    if scene.lifecycle.event().is_some() {
        scene.hud.hide_for_event(commands);
        return Ok(false);
    }
    let committed = scene
        .frame
        .as_ref()
        .context("active battle has no held frame")?;
    let frame = if scene.smoothing.active {
        scene.smoothing.frame()
    } else {
        committed
    };
    let command = scene.lifecycle.command_frame();
    let candidate = scene.candidate.as_ref();
    // Shared windows also draw scan and result panels. Clear an old
    // submenu before the HUD, while retaining an active page's draw fence.
    if !uses_menu_canvas(scene)
        && candidate
            .and_then(results::Candidate::command_script)
            .is_none_or(|frame| frame.themed() && frame.commands.is_empty())
    {
        scene.hud.clear_menu(commands);
    }
    let queued_techniques = frame
        .actors
        .iter()
        .enumerate()
        .filter(|(_, actor)| actor.side == Side::Party)
        .map(|(index, _)| {
            ActorId::from_index(index)
                .ok()
                .and_then(|actor| scene.core.pending_technique(actor))
                .is_some()
        })
        .collect::<Vec<_>>();
    let names = scene
        .characters
        .iter()
        .map(|character| {
            candidate
                .and_then(|candidate| candidate.persistent_party().member(character))
                .and_then(|member| member.name.as_deref())
        })
        .collect::<Vec<_>>();
    let marker_anchors = (0..frame.actors.len())
        .map(|index| {
            let actor = resonance_battle::ActorId::from_index(index)?;
            Ok(super::field_ui::ActorMarkers {
                target: scene.view.target_anchor(committed, actor),
                presented_target: if scene.smoothing.active {
                    scene.view.target_anchor(frame, actor)
                } else {
                    None
                },
                head: scene.effects.head_position(actor, frame)?,
                effect_tick: scene
                    .effects
                    .actor_effect_ticks()
                    .get(index)
                    .copied()
                    .unwrap_or(0),
            })
        })
        .collect::<Result<Vec<_>>>()?;
    let visible_command = command
        .as_ref()
        .filter(|_| !candidate.is_some_and(results::Candidate::replaces_command_page));
    let target = scene.hud.inspection_target(frame, visible_command);
    scene.diagnostics.attempt(
        "battle HUD",
        scene.hud.render(
            (committed, frame),
            super::field_ui::PartyHudInput {
                characters: &scene.characters,
                queued_techniques: &queued_techniques,
                names: &names,
            },
            visible_command,
            target.and_then(|target| {
                scene
                    .view
                    .body_center(frame, target)
                    .map(|center| (target, center))
            }),
            &marker_anchors,
            time,
            commands,
        ),
    )?;
    let order = scene.lifecycle.order_selection();
    let preset_name = match candidate {
        Some(candidate) => candidate.preset_name(order)?,
        None => None,
    };
    scene.diagnostics.attempt(
        "battle information ribbons",
        scene.hud.render_ribbons(
            frame,
            super::field_ui::RibbonInput {
                tick: time.tick,
                fraction: time.visit,
                opening_fraction: time.update,
                menu_open: command.is_some() || frame.target_selector.is_some(),
                target,
                order,
                order_revision: scene.lifecycle.order_revision(),
            },
            preset_name.as_deref(),
            commands,
        ),
    )?;
    // A closed menu supplies None; target selection hides the strip.
    if !frame.summon.as_ref().is_some_and(|summon| summon.hide_hud) {
        render_command_strip(scene, command.as_ref(), time, commands)?;
    }
    // The battle clock holds the scene while a submenu draws above its HUD.
    render_menu(scene, time, commands, images, server)
}

fn scene_cover(frame: &BattleFrame) -> Option<resonance_battle::TransitionFrame> {
    frame
        .event_fade
        .clone()
        .or_else(|| {
            frame.summon.as_ref().filter(|s| s.flash_active).map(|s| {
                resonance_battle::TransitionFrame {
                    color: [255; 3],
                    alpha: s.flash,
                    wipe: None,
                }
            })
        })
        .or_else(|| {
            frame
                .enemy_presentation
                .as_ref()
                .and_then(|p| p.flash.clone())
        })
}

#[allow(clippy::too_many_arguments)] // Apply held poses after propagation without another animation clock.
fn render(
    mut commands: Commands,
    mut owner: Option<ResMut<Owner>>,
    viewer: Option<Res<crate::menu_scene::Viewer>>,
    prediction: Res<crate::field_view::Prediction>,
    mut globals: Query<&mut GlobalTransform>,
    mut transforms: Query<&mut Transform>,
    mut projections: Query<&mut Projection>,
    mut ui_surfaces: ResMut<Assets<super::field_ui::Surface>>,
    display: Res<super::display::Display>,
    mut surfaces: ResMut<Assets<super::materials::TitleSurface>>,
    images: Res<Assets<Image>>,
    server: Res<AssetServer>,
    prompt_device: Res<crate::input_icons::DeviceTracker>,
) {
    let _timer = crate::performance::smoothing_profile::Timer::start(5);
    // `frame.update` is intentionally frozen while a shared menu owns the
    // command visit. Keep menu animation on the presentation input clock so
    // the Tech cursor and popup continue to animate during that pause.
    let Some(Owner {
        phase: Phase::Scene(scene),
        input_tick,
        ..
    }) = owner.as_deref_mut()
    else {
        return;
    };
    if scene.hud.set_prompt_device(prompt_device.device()) {
        scene.published_tick = None;
    }
    if scene.state == SceneState::Warming || scene.failure.is_some() {
        return;
    }
    let result = (|| -> Result<()> {
        let next = prediction.battle();
        if scene.published_tick == Some(*input_tick)
            && scene.menu_ready
            && next.is_none()
            && !scene.smoothing.active
        {
            return scene.view.restore_pose(&mut globals);
        }
        let frame = scene
            .frame
            .as_ref()
            .context("active battle has no held frame")?;
        let revision = (*input_tick, prediction.counts()[0]);
        let visit = next.map_or(0., |_| prediction.alpha);
        let visual = match next {
            Some(next) => {
                scene
                    .smoothing
                    .sample(revision, frame, &scene.particles, next, prediction.alpha)
            }
            None => (frame, scene.particles.as_slice()),
        };
        scene.diagnostics.attempt(
            "battle rendering",
            scene.view.apply(
                visual,
                crate::battle_view::interpolation::Input {
                    source: frame,
                    next: next.map(|next| &next.frame),
                    revision,
                    alpha: visit,
                },
                &mut commands,
                &mut globals,
                &mut transforms,
                &mut projections,
                &mut surfaces,
            ),
        )?;
        scene.smoothing.active = next.is_some();
        // Feedback ages on the next fixed visit only if that visit runs its clock.
        let time = crate::field_ui::HudTime {
            tick: *input_tick,
            viewer: viewer.as_deref(),
            next,
            visit,
            update: if next.is_some_and(|n| n.frame.update != frame.update) {
                visit
            } else {
                0.
            },
            feedback: if next.is_some_and(|n| !n.frame.clock.feedback_paused()) {
                visit
            } else {
                0.
            },
        };
        render_hud(scene, time, &mut commands, &images, &server)?;
        let frame = scene
            .frame
            .as_ref()
            .context("battle transition has no held frame")?;
        if let Some(dialogue) = &mut scene.dialogue {
            if let Some(event) = scene.lifecycle.event() {
                scene.hud.render_event_dialogue(
                    dialogue,
                    &event.events.world,
                    &event.dialogue,
                    frame,
                    next.map(|endpoint| (endpoint, prediction.alpha)),
                    display.0,
                    &mut commands,
                    &mut ui_surfaces,
                )?;
            } else {
                dialogue.hide(&mut commands);
            }
        }
        let scene_cover = scene_cover(frame);
        let transition = scene.core.transition();
        let victory_fade = scene_cover.is_none()
            && frame.recognized_result == Some(resonance_battle::BattleResult::Victory)
            && transition.is_some_and(|fade| fade.wipe.is_none());
        scene.diagnostics.attempt(
            "battle transition",
            scene.hud.render_transition(
                scene_cover.as_ref().or(transition),
                victory_fade,
                frame
                    .enemy_presentation
                    .as_ref()
                    .map_or(0, |opening| opening.letterbox),
                next.map(|next| crate::field_ui::TransitionPrediction {
                    cover: next.cover.as_ref(),
                    letterbox: next
                        .frame
                        .enemy_presentation
                        .as_ref()
                        .map_or(0, |opening| opening.letterbox),
                    hourglass_remaining: next.frame.hourglass_remaining,
                    alpha: prediction.alpha,
                }),
                &mut commands,
            ),
        )?;
        scene.view.submit_frame();
        scene.published_tick = Some(*input_tick);
        Ok(())
    })();
    if let Err(error) = result {
        scene.failure = Some(error);
    }
}

/// Publish the candidate and complete its exact native operation in one exclusive
/// world visit. A cancelled/duplicate token cannot leave a partial party update.
fn commit(world: &mut World, request: &Request, completed: results::Completed) -> Result<()> {
    let outcome = completed.result;
    let mut session = world
        .get_resource_mut::<super::new_game::Session>()
        .context("battle return lost its retained field")?;
    completed.commit(&mut session.events_mut().world, request)?;
    info!(
        "Battle request {} completed once with {:?}",
        request.id(),
        outcome
    );
    Ok(())
}

#[cfg(test)]
#[path = "battle/fatal_tests.rs"]
mod fatal_tests;

#[cfg(test)]
mod named_tests;

#[cfg(test)]
fn native_technique(
    files: &resonance_content::prepared::Files,
    technique: symphonia_constants::TechniqueId,
) -> Result<TechniqueId> {
    use resonance_content::arte::document::Entry;
    let key = files
        .library()
        .context("battle namespace absent")?
        .native_key::<Entry>(technique.into())?;
    Ok(TechniqueId(u16::try_from(
        files.catalogue::<Entry>()?.resolve(&key)?,
    )?))
}

#[cfg(test)]
fn owned_key<T: resonance_content::resources::Resource>(
    library: &resonance_content::library::Library,
    path: &str,
    owner: &resonance_content::characters::Key,
    original: u32,
) -> Result<resonance_content::resources::Key<T>> {
    library
        .document::<BTreeMap<
            resonance_content::characters::Key,
            resonance_content::resources::NativeBindings<T>,
        >>(path)?
        .get(owner)
        .context("fixture owner has no native bindings")?
        .target(original)
        .cloned()
}

#[cfg(test)]
pub(crate) fn entry_status(world: &World) -> (bool, bool) {
    (
        world
            .get_resource::<Owner>()
            .is_some_and(|owner| owner.presenting()),
        world.contains_resource::<transition::State>(),
    )
}

#[cfg(all(test, feature = "preparation-trace"))]
pub(crate) fn skip_shatter_duration_for_benchmark(app: &mut App) {
    app.insert_resource(transition::SkipMinimumDuration);
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    use resonance_game::battle::encounter::fixtures::native_formation;

    pub(crate) fn regal_encounter() -> Result<Package> {
        let root = std::env::var_os("RESONANCE_TEST_ASSETS").map_or_else(
            || std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../local/steam-assets"),
            Into::into,
        );
        let diagnostics = resonance_content::diagnostics::Diagnostics::new(true);
        let library = resonance_content::library::Library::open(&root, &[])?;
        let mut snapshot = library.snapshot();
        resonance_content::preparation::gameplay(&mut snapshot, &diagnostics, &|| false)?;
        let files = Files::from_snapshot(snapshot, || false, diagnostics)?;
        let data = SessionData::load(&files)?;
        let menus = data
            .rules
            .as_ref()
            .context("missing prepared menu rules")?
            .clone();
        let mut party = Party::new(&data, Default::default())?;
        let regal = library.native_key::<resonance_content::characters::Entry>(8)?;
        party.formation = vec![regal.clone()];
        party.field_leader = Some(regal.clone());
        party.settings.battle_controls = [2; 4];
        let member = party
            .members
            .iter_mut()
            .find(|member| member.character == regal)
            .context("missing Regal fixture member")?;
        member.techniques.clear();
        member.disabled_techniques.clear();
        member.arte_bindings.clear();
        member
            .technique_uses
            .remove(&library.native_key::<resonance_content::arte::document::Entry>(201)?);
        party.validate(&data)?;
        Entry {
            snapshot: library.snapshot(),
            setup: native_formation(
                &library,
                2,
                13,
                resonance_events::battle::DefeatPolicy::GameOver,
            )?,
            party,
            menus,
            data: Arc::new(data),
            gameplay_random: resonance_events::GameplayRandom::new(1),
            options: encounter::PrepareOptions {
                hunting_symbol: None,
                event_flags: Default::default(),
                devils_arms_unlocked: false,
                victory_story_flags: [false; 2],
                random_seed: 1,
                field: Some(
                    library.native_key::<resonance_content::field::document::Definition>(332)?,
                ),
                world_music: 0,
                story: 2500,
                colette_state: 0,
                overlimit_boost: false,
            },
        }
        .prepare(
            &mut Default::default(),
            files.diagnostics().clone(),
            &|| false,
        )
    }

    #[test]
    #[ignore = "requires current Regal/Mirage encounter and HUD assets; CPU only"]
    fn newly_learned_technique_reaches_the_live_notice_consumer() -> Result<()> {
        use resonance_battle::{ActionRequest, Activity, BattleInput, Cue};
        use resonance_content::diagnostics::Diagnostics;
        let Package {
            assets,
            prepared,
            menus,
            data,
            ..
        } = regal_encounter()?;
        let mut menus = (*menus).clone();
        for key in ["strategy_title", "unison_title"] {
            menus.presentation.labels.remove(key);
        }
        menus.presentation.strategy.as_mut().unwrap().groups[0][0]
            .as_mut()
            .unwrap()
            .description[0]
            .push('\u{e000}');
        menus.validate_gameplay()?;
        // Construct the same notice lookup before learning occurs.
        let names = action_names(
            &prepared.core,
            &prepared.results.actors,
            &menus,
            &assets.files,
            &prepared.feedback,
        );
        let technique = native_technique(&assets.files, symphonia_constants::TechniqueId::Mirage)?;
        let owner = prepared.results.actors[0].0;
        let mut battle = prepared.core;
        assert_eq!(battle.technique_is_current(owner, technique), Some(false));
        let mut ready = false;
        for _ in 0..300 {
            let frame = battle.step(BattleInput::default())?;
            ready = battle.phase() == resonance_battle::BattlePhase::Combat
                && frame.clock == resonance_battle::BattleClock::Running
                && battle.activity(owner) == Activity::Idle;
            if ready {
                break;
            }
        }
        ensure!(ready, "Regal did not finish entry");
        let action = battle.record_technique_acquisition(owner, technique)?;
        assert_eq!(battle.technique_is_current(owner, technique), Some(true));
        let target = battle
            .target(owner)
            .context("learned technique has no target")?;
        let mut app = App::new();
        app.add_plugins((MinimalPlugins, AssetPlugin::default()))
            .init_asset::<Image>();
        let server = app.world().resource::<AssetServer>().clone();
        let mut materials = Assets::default();
        let mut hud = crate::field_ui::BattleHud::load(
            assets.ui,
            Arc::new(menus),
            data,
            |path| Ok(assets.files.read(path)?.to_vec()),
            &[],
            false,
            &server,
            &mut materials,
            &mut app.world_mut().resource_mut::<Assets<Image>>(),
            assets.files.diagnostics(),
            &crate::field_ui::Resident::default(),
        )?;
        let diagnostics = Diagnostics::new(true);
        for tick in 0..180 {
            let frame = battle.step(BattleInput {
                actions: (tick == 0)
                    .then_some(ActionRequest {
                        actor: owner,
                        action,
                        target,
                    })
                    .into_iter()
                    .collect(),
                ..Default::default()
            })?;
            update_hud(
                &mut hud,
                &frame,
                &names,
                &prepared.feedback,
                &diagnostics,
                battle.is_paused(),
            )?;
            if frame.cues.iter().any(|cue| {
                matches!(cue,
                Cue::Notice { actor, action: used, .. } if *actor == owner && *used == action)
            }) {
                assert_eq!(battle.technique_uses(owner, technique), Some(1));
                assert_eq!(hud.party_notice_text(), Some("Mirage"));
                assert!(!diagnostics.has_errors());
                return Ok(());
            }
        }
        anyhow::bail!("learned Mirage use emitted no notice")
    }
    #[derive(Resource, Default)]
    struct Visits(u32);

    #[test]
    fn command_visibility_reaches_the_first_composed_frame() {
        use bevy::camera::{primitives::Frustum, visibility::VisibilityPlugin};

        #[derive(Resource, Default)]
        struct Publication(Vec<(Entity, Visibility)>);

        fn publish(mut commands: Commands, mut publication: ResMut<Publication>) {
            for (entity, visibility) in publication.0.drain(..) {
                commands.entity(entity).insert(visibility);
            }
        }

        let mut app = App::new();
        app.add_plugins((
            MinimalPlugins,
            crate::renderer::SerialTransformPlugin,
            VisibilityPlugin,
        ))
        .init_resource::<Assets<Mesh>>()
        .init_resource::<Assets<bevy::mesh::skinning::SkinnedMeshInverseBindposes>>()
        .init_resource::<Publication>();
        // Exercise the production publication boundary with Bevy's actual
        // inherited/view visibility systems; no second zero-time draw is used.
        configure_publication(&mut app);
        app.add_systems(PostUpdate, publish.in_set(PublishBattle));
        app.world_mut()
            .spawn((Camera::default(), Frustum::default()));
        let user_label = app
            .world_mut()
            .spawn((Visibility::Visible, Transform::default(), NoFrustumCulling))
            .id();
        let backdrop = app
            .world_mut()
            .spawn((Visibility::Hidden, Transform::default(), NoFrustumCulling))
            .id();
        app.update();
        assert!(
            app.world()
                .get::<InheritedVisibility>(user_label)
                .unwrap()
                .get()
        );
        assert!(app.world().get::<ViewVisibility>(user_label).unwrap().get());
        assert!(
            !app.world()
                .get::<InheritedVisibility>(backdrop)
                .unwrap()
                .get()
        );

        app.world_mut().resource_mut::<Publication>().0 = vec![(user_label, Visibility::Hidden)];
        app.update();
        assert!(
            !app.world()
                .get::<InheritedVisibility>(user_label)
                .unwrap()
                .get()
        );
        assert!(!app.world().get::<ViewVisibility>(user_label).unwrap().get());

        app.world_mut().resource_mut::<Publication>().0 = vec![(backdrop, Visibility::Visible)];
        app.update();
        assert!(
            app.world()
                .get::<InheritedVisibility>(backdrop)
                .unwrap()
                .get()
        );
        assert!(app.world().get::<ViewVisibility>(backdrop).unwrap().get());
        assert!(!app.world().get::<ViewVisibility>(user_label).unwrap().get());
    }

    #[test]
    fn all_field_passes_can_share_a_gate_without_a_live_session() {
        let mut app = App::new();
        app.init_resource::<Visits>()
            .init_resource::<super::super::loading::Resident>()
            .add_systems(
                Update,
                (|mut visits: ResMut<Visits>| visits.0 += 1).run_if(field_running),
            );
        app.update();
        assert_eq!(app.world().resource::<Visits>().0, 1);
        app.world()
            .resource::<super::super::loading::Resident>()
            .battle
            .store(true, Ordering::Release);
        for _ in 0..3 {
            app.update();
        }
        assert_eq!(app.world().resource::<Visits>().0, 1);
        app.world()
            .resource::<super::super::loading::Resident>()
            .battle
            .store(false, Ordering::Release);
        app.update();
        assert_eq!(app.world().resource::<Visits>().0, 2);
    }

    #[test]
    fn positioned_audio_uses_the_final_frame_camera() -> Result<()> {
        use resonance_battle::CameraPose;

        let world = CameraPose {
            eye: [0., 300., 1000.],
            focus: [0.; 3],
            pitch: 15.,
            yaw: 90.,
            radius: 1000.,
        };
        let results = CameraPose {
            eye: [-2165.0625, 308.6477, -1250.0018],
            focus: [0., 112.5, 0.],
            pitch: 4.5,
            yaw: 240.,
            radius: 2500.,
        };
        let mut frame = BattleFrame {
            camera: Some(world),
            ..Default::default()
        };
        let point = [262.11926, 0., 32.63396];
        let before = audio_camera(&frame)?.point(point).unwrap()[0];
        assert!(before > 320.);
        frame.camera = Some(results);
        assert!(audio_camera(&frame)?.point(point).unwrap()[0] < 320.);
        frame.camera = None;
        assert_eq!(
            audio_camera(&frame).unwrap_err().to_string(),
            "battle audio frame has no camera"
        );
        Ok(())
    }
}
