//! Scene ownership, field preparation and checkpoint entry.
mod fields;
mod media;
pub(crate) use media::PreparedSkit;
pub(crate) mod scene_fade;
use super::audio_output::Player as AudioPlayer;
use super::{Events, PendingAudio, PendingInput, RunOptions, audio, movie};
use anyhow::{Context as ContextExt, Result, ensure};
use bevy::prelude::*;
pub(super) use fields::{FieldPackage, FieldState, ScriptResources};
use resonance_content::{field::FieldAssets, prepared::Files};
use resonance_game::field::{FieldCheckpoint, FieldEntry, FieldSession};
#[cfg(test)]
use std::collections::BTreeSet;
use std::{path::Path, sync::Arc};

#[derive(Resource)]
pub(super) struct Request(pub Option<Vec<u8>>);

/// Keep the source and its pending operation alive after preparation fails.
#[derive(Resource)]
pub(super) struct TransitionFailure;

fn transition_failed(world: &mut World, error: anyhow::Error) {
    super::transition_metrics::failed(world);
    super::diagnostics::remember_failure("area transition", &format_args!("{error:#}"));
    super::diagnostics::record(world, true);
    error!("Area transition failed: {error:#}");
    world.remove_resource::<super::loading::FieldPending>();
    world.remove_resource::<super::loading::FieldPrefetch>();
    world.remove_resource::<super::loading::WorldPending>();
    world.insert_resource(TransitionFailure);
    let resident = world.resource::<super::loading::Resident>();
    resident
        .active
        .store(true, std::sync::atomic::Ordering::Release);
    let title = format!(
        "Resonance — {error:#} — {}",
        resident.menu_labels()["area_retry"]
    );
    for mut window in world.query::<&mut Window>().iter_mut(world) {
        window.title.clone_from(&title);
    }
}

#[derive(Resource)]
pub(super) struct InitialPreferences(pub resonance_content::menu_data::CustomizeSettings);

#[derive(Resource)]
pub(super) struct Session {
    pub scene: Scene,
    pub allow_incomplete_scripts: bool,
    /// Actual publication state, retained for load validation before normal updates.
    pub restored_checkpoint: Option<FieldCheckpoint>,
    pub ready_for_field: bool,
    pub audio: Option<Arc<super::field_audio::Assets>>,
    audio_bank: Arc<super::field_audio::Assets>,
    pending_audio: Option<super::loading::Task<Arc<super::field_audio::Assets>>>,
    pending_models: Option<super::loading::WorldPending>,
    pending_world: Option<super::loading::Task<media::WorldEntry>>,
    pending_skit: Option<(
        resonance_content::skit::document::Key,
        u64,
        super::loading::Task<media::PreparedSkit>,
    )>,
    skit_media: Option<media::SkitMedia>,
    pending_movie: Option<(u64, super::loading::Task<movie::Prepared>)>,
    opening_sequence: bool,
}

pub(super) enum Scene {
    Field(Box<FieldScene>),
    World(Box<super::overworld::Scene>, Arc<super::overworld::Package>),
}

/// A field can still exist after removing a mod but have different collision
/// or a setup event that now owns the saved position.
#[derive(Debug)]
pub(super) struct UnplayablePosition;

impl std::fmt::Display for UnplayablePosition {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("cannot resume at the saved field position")
    }
}

pub(super) struct FieldScene {
    pub session: FieldSession,
    pub package: Arc<FieldPackage>,
}

impl Session {
    pub(super) fn audio_assets(&self) -> &Arc<crate::field_audio::Assets> {
        &self.audio_bank
    }

    pub(super) fn movie_owns_audio(&self) -> bool {
        self.is_field() && !self.ready_for_field
    }

    #[cfg(test)]
    pub(super) fn load(root: &Path) -> Result<Self> {
        let library = resonance_content::library::Library::open(root, &[])?;
        Self::capture_start(
            &library,
            None,
            None,
            &mut Default::default(),
            Default::default(),
            || false,
        )
    }

    pub(super) fn capture_start(
        library: &resonance_content::library::Library,
        saved: Option<FieldCheckpoint>,
        preferences: Option<resonance_content::menu_data::CustomizeSettings>,
        cache: &mut super::loading::Cache,
        diagnostics: resonance_content::diagnostics::Diagnostics,
        cancelled: impl Fn() -> bool + Sync,
    ) -> Result<Self> {
        let (field, assets, party) = match &saved {
            Some(checkpoint) => (
                &checkpoint.field,
                checkpoint.progress.assets()?.cloned().collect(),
                Some(&checkpoint.progress.party),
            ),
            None => (
                &library
                    .document::<resonance_content::session::PartyRules>(
                        resonance_content::session::PARTY_RULES,
                    )?
                    .initial
                    .start_field,
                Vec::new(),
                None,
            ),
        };
        let package = FieldPackage::capture_publishing(
            library,
            field,
            cache,
            cancelled,
            diagnostics,
            &mut |_, _| Ok(()),
            FieldState {
                assets: &assets,
                party,
            },
        )?;
        Self::load_prepared(Arc::new(package), saved, preferences)
    }

    pub(super) fn load_prepared(
        initial: Arc<FieldPackage>,
        saved: Option<FieldCheckpoint>,
        initial_preferences: Option<resonance_content::menu_data::CustomizeSettings>,
    ) -> Result<Self> {
        ensure!(
            saved.is_none() || initial_preferences.is_none(),
            "initial preferences require a fresh New Game"
        );
        if let Some(preferences) = &initial_preferences {
            preferences.validate()?;
        }
        let field = saved
            .as_ref()
            .map_or(&initial.data.initial.start_field, |checkpoint| {
                &checkpoint.field
            });
        ensure!(
            &initial.assets.key == field,
            "prepared field differs from session start"
        );
        let data = &initial.data;
        let (field, restored_checkpoint) = if let Some(checkpoint) = &saved {
            initial.restore(checkpoint, initial.files.catalogue()?.clone())?
        } else {
            let entry = FieldEntry {
                persistent: resonance_events::PersistentState {
                    party: Some(resonance_events::party::Party::new(
                        data,
                        resonance_events::party::Settings {
                            preferences: initial_preferences.unwrap_or_default(),
                            ..Default::default()
                        },
                    )?),
                    ..Default::default()
                },
                available_fields: initial.files.catalogue()?.clone(),
                position: data.initial.start_position,
                heading: data.initial.start_heading,
                idle_animation: data.initial.start_idle.clone(),
                ..Default::default()
            };
            let mut field = initial.enter(entry)?;
            initial.queue_entry(&mut field, resonance_game::field::EntryKind::Arrival);
            (field, None)
        };
        let mut session = Self::new(Scene::Field(Box::new(FieldScene {
            session: field,
            package: initial,
        })));
        session.restored_checkpoint = restored_checkpoint;
        // A clear save keeps its preferences and lets the Grade Shop decide play time.
        session.opening_sequence = saved.is_none();
        Ok(session)
    }

    fn new(scene: Scene) -> Self {
        let (audio, allow_incomplete_scripts) = match &scene {
            Scene::Field(field) => (
                field.package.audio.clone(),
                field.session.allow_incomplete_scripts,
            ),
            Scene::World(_, package) => (package.audio.clone(), false),
        };
        Self {
            ready_for_field: matches!(scene, Scene::Field(_)),
            scene,
            allow_incomplete_scripts,
            restored_checkpoint: None,
            audio: Some(audio.clone()),
            audio_bank: audio,
            pending_audio: None,
            pending_models: None,
            pending_world: None,
            pending_skit: None,
            skit_media: None,
            pending_movie: None,
            opening_sequence: false,
        }
    }

    fn world_package(&self) -> Option<&Arc<super::overworld::Package>> {
        match &self.scene {
            Scene::Field(_) => None,
            Scene::World(_, package) => Some(package),
        }
    }

    pub(super) fn is_field(&self) -> bool {
        matches!(self.scene, Scene::Field(_))
    }

    pub(super) fn menu(&self) -> Option<&resonance_game::menu::Menu> {
        match &self.scene {
            Scene::Field(field) => field.session.menu.as_ref(),
            Scene::World(scene, _) => scene.session.menu.as_ref(),
        }
    }

    pub(super) fn menu_mut(&mut self) -> Option<&mut resonance_game::menu::Menu> {
        match &mut self.scene {
            Scene::Field(field) => field.session.menu.as_mut(),
            Scene::World(scene, _) => scene.session.menu.as_mut(),
        }
    }

    pub(super) fn field(&self) -> &FieldSession {
        let Scene::Field(field) = &self.scene else {
            panic!("field access requires an active field");
        };
        &field.session
    }

    pub(super) fn field_mut(&mut self) -> &mut FieldSession {
        let Scene::Field(field) = &mut self.scene else {
            panic!("field access requires an active field");
        };
        &mut field.session
    }

    pub(super) fn field_package(&self) -> &Arc<FieldPackage> {
        let Scene::Field(field) = &self.scene else {
            panic!("field resources require an active field");
        };
        &field.package
    }

    pub(super) fn field_assets(&self) -> &FieldAssets {
        &self.field_package().assets
    }

    pub(super) fn install_field_assets(&mut self, assets: FieldAssets, files: Arc<Files>) {
        let Scene::Field(field) = &mut self.scene else {
            unreachable!("dynamic resources require a field");
        };
        let package = Arc::make_mut(&mut field.package);
        package.assets = assets;
        package.files = files;
    }

    pub(super) fn overworld(&self) -> Option<&super::overworld::Scene> {
        match &self.scene {
            Scene::World(scene, _) => Some(scene),
            Scene::Field(_) => None,
        }
    }

    pub(super) fn overworld_mut(&mut self) -> Option<&mut super::overworld::Scene> {
        match &mut self.scene {
            Scene::World(scene, _) => Some(scene),
            Scene::Field(_) => None,
        }
    }

    pub(super) fn field_key(&self) -> Option<&resonance_content::field::document::Key> {
        match &self.scene {
            Scene::Field(field) => Some(&field.package.assets.key),
            Scene::World(..) => None,
        }
    }

    pub(super) fn scene_name(&self) -> &str {
        self.field_key().map_or("world", |key| key.as_str())
    }

    pub(super) fn play_time(&self) -> resonance_game::clock::PlayTime {
        match &self.scene {
            Scene::Field(field) => field.session.play_time,
            Scene::World(scene, _) => scene.session.play_time,
        }
    }

    pub(super) fn advance_play_time(&mut self) {
        match &mut self.scene {
            Scene::Field(field) => field.session.play_time.advance(),
            Scene::World(scene, _) => scene.session.play_time.advance(),
        }
    }

    pub(super) fn files(&self) -> Arc<Files> {
        match &self.scene {
            Scene::Field(field) => field.package.files.clone(),
            Scene::World(scene, _) => scene.package.files.clone(),
        }
    }

    pub(super) fn load_world_prepared(
        package: Arc<super::overworld::Package>,
        saved: resonance_game::Checkpoint,
        cache: &mut super::loading::Cache,
        cancelled: impl Fn() -> bool,
    ) -> Result<Self> {
        let world = &package.world;
        let game = match saved {
            resonance_game::Checkpoint::World(saved) => saved
                .restore(&world.resources, |map, persistent| {
                    world.assets(map, persistent)
                })?,
            resonance_game::Checkpoint::Field(field) => {
                resonance_game::overworld::Session::recover_field(field, world)?
            }
        };
        let entry = media::WorldEntry {
            session: game,
            package,
            source: None,
        }
        .capture(cache, cancelled)?;
        Self::world_session(entry)
    }

    fn world_session(entry: media::WorldEntry) -> Result<Self> {
        let package = entry.package;
        let scene = super::overworld::Scene::new(entry.session, package.world.clone())?;
        Ok(Self::new(Scene::World(Box::new(scene), package)))
    }

    pub(super) fn replace_loaded(&mut self, candidate: Self) {
        self.events_mut().cancel();
        *self = candidate;
    }

    pub(super) fn activate(
        &mut self,
        mut field: FieldSession,
        package: Arc<FieldPackage>,
        starting_story: bool,
    ) {
        self.pending_movie = None;
        if starting_story {
            field.play_time = Default::default();
            field.events.world.played_ticks = 0;
        }
        self.replace_loaded(Self::new(Scene::Field(Box::new(FieldScene {
            session: field,
            package,
        }))));
    }

    pub(super) fn data(&self) -> &Arc<resonance_content::session::SessionData> {
        self.events()
            .resources()
            .session_data
            .as_ref()
            .expect("active scene has prepared session definitions")
    }

    pub(super) fn events(&self) -> &resonance_events::EventRuntime {
        match &self.scene {
            Scene::Field(field) => &field.session.events,
            Scene::World(scene, _) => &scene.session.events,
        }
    }

    pub(super) fn events_mut(&mut self) -> &mut resonance_events::EventRuntime {
        match &mut self.scene {
            Scene::Field(field) => &mut field.session.events,
            Scene::World(scene, _) => &mut scene.session.events,
        }
    }

    fn prepare_world(&self, package: Arc<super::overworld::Package>) -> Result<media::WorldEntry> {
        let persistent = self.events().persistent_state()?;
        let mut session = if let Some(scene) = self.overworld()
            && let Some(destination) = scene.session.world_destination()
        {
            scene
                .session
                .change_world(package.world.assets(destination, &persistent)?)?
        } else {
            let request = self
                .events()
                .world
                .world_transition
                .as_ref()
                .context("world transition is missing")?;
            let play_time = if self.opening_sequence {
                Default::default()
            } else {
                self.play_time()
            };
            if let resonance_events::WorldTarget::Cinematic { key, .. } = &request.target {
                let definition = package
                    .world
                    .definition
                    .visuals
                    .cinematics
                    .get(key)
                    .context("world cinematic is not prepared")?
                    .clone();
                resonance_game::overworld::Session::play_cinematic(
                    &package.world,
                    request,
                    Arc::new(definition),
                    persistent,
                    play_time,
                )?
            } else {
                let destination =
                    super::overworld::destination(&request.target, &persistent, &package.world)?;
                resonance_game::overworld::Session::return_from_field(
                    package.world.assets(destination, &persistent)?,
                    request,
                    persistent,
                    play_time,
                )?
            }
        };
        if self.opening_sequence {
            session.play_time = Default::default();
            session.events.world.played_ticks = 0;
        }
        Ok(media::WorldEntry {
            session,
            package,
            source: self
                .events()
                .world
                .world_transition
                .as_ref()
                .map(|request| request.operation.clone()),
        })
    }

    #[cfg(test)]
    fn change_world(&mut self, package: Arc<super::overworld::Package>) -> Result<()> {
        let entry = self
            .prepare_world(package)?
            .capture(&mut Default::default(), || false)?;
        let candidate = Self::world_session(entry)?;
        self.replace_loaded(candidate);
        Ok(())
    }

    fn change_field(&mut self, package: Arc<FieldPackage>) -> Result<()> {
        let request = self
            .events()
            .world
            .field_transition
            .as_ref()
            .context("field transition is missing")?;
        ensure!(
            package.assets.key == request.map,
            "prepared field differs from the requested destination"
        );
        let starting_story = self.opening_sequence;
        let field = if let Some(scene) = self.overworld() {
            let mut entry = scene.session.field_entry()?;
            entry.allow_incomplete_scripts = self.allow_incomplete_scripts;
            let mut field = package.enter(entry)?;
            package.queue_entry(&mut field, resonance_game::field::EntryKind::Arrival);
            field
        } else {
            package.transition(self.field())?
        };
        if let Some(reason) = &field.events.exploration_error {
            warn!(
                "Field {} entered as an exploration preview: {reason}",
                package.assets.key
            );
        }
        self.activate(field, package, starting_story);
        Ok(())
    }
}

pub(super) fn initialize_checkpoint(
    field: &mut FieldSession,
    checkpoint: &FieldCheckpoint,
    data: &resonance_content::session::SessionData,
) -> Result<()> {
    // Field setup may yield; never confirm dialogue to make a checkpoint loadable.
    let mut settled = false;
    for _ in 0..120 {
        let had_control = field.checkpoint().is_ok();
        ensure!(
            !field.events.world.blocked_by_movie()
                && field
                    .events
                    .world
                    .dialogue
                    .values()
                    .all(|d| !d.operation.is_pending())
                && field
                    .events
                    .world
                    .choices
                    .values()
                    .all(|c| !c.operation.is_pending())
                && field.events.world.field_transition.is_none(),
            "saved progression restarts a foreground event"
        );
        // Input release follows actor updates. A complete ordinary pose update
        // may also queue a touch handler; let it retire before accepting the load.
        field.step(Default::default())?;
        if had_control && field.checkpoint().is_ok() {
            settled = true;
            break;
        }
    }
    field
        .checkpoint()
        .context("saved field did not return player control")?;
    ensure!(
        settled,
        "saved field did not keep control through a complete update"
    );
    checkpoint.validate_ground(field)?;
    // Setup builds transient actors and services against a private copy of the
    // saved progress. Its writes and random draws are construction-only. Keep
    // the event clock advancing so waits and effect timestamps stay coherent,
    // then publish the captured progress before ordinary gameplay resumes.
    field
        .events
        .restore_script_globals(&checkpoint.progress, data)?;
    let persistent = checkpoint.progress.clone().into_state(data)?;
    let party = persistent.party.context("saved party is missing")?;
    let world = &mut field.events.world;
    ensure!(
        world
            .actors
            .get(&world.controlled_actor)
            .and_then(|actor| actor.character.as_ref())
            == party.field_leader.as_ref(),
        "saved field setup changed its controlled actor"
    );
    world.party = Some(party);
    world
        .event_flags
        .clone_from(&checkpoint.progress.event_flags);
    world.event_records = persistent.event_records;
    world.random_state = checkpoint.progress.random_state;
    world
        .gameplay_random
        .clone_from(&checkpoint.progress.gameplay_random);
    let player = world
        .actors
        .get_mut(&world.controlled_actor)
        .context("saved field has no controlled actor")?;
    // Setup advances ground correction. A save made while walking on a slope
    // must resume at its captured pose, before the next ordinary physics step.
    player.position = checkpoint.position;
    player.face(checkpoint.heading);
    player.motion = None;
    if let Some(animation) = &mut player.animation {
        animation.blend_ticks = 0;
    }
    world
        .field_camera
        .as_mut()
        .context("saved field has no camera")?
        .snap_follow_view(&world.actors);
    // Preparing the scene must not consume the saved gameplay clocks.
    let travel = &mut world
        .party
        .as_mut()
        .context("saved field has no party")?
        .travel;
    let saved = &checkpoint.progress.party.travel;
    travel.field_ticks = saved.field_ticks;
    travel.field_countdown = saved.field_countdown;
    travel.ring_timer = saved.ring_timer;
    field.play_time = resonance_game::clock::PlayTime::resume(checkpoint.played_ticks);
    Ok(())
}

#[cfg(test)]
pub(crate) mod tests;

/// Exclusive access makes replacement atomic: validate first, then cancel
/// the old scene. A missing asset leaves the title usable for another attempt.
pub(super) fn enter(world: &mut World) {
    if world.contains_resource::<super::overworld::warm::Candidate>() {
        finish_world_candidate(world);
        return;
    }
    if !super::loading::startup::ready(world) {
        return;
    }
    if world.contains_resource::<Session>() {
        return;
    }
    if let Some(request) = world.remove_resource::<Request>()
        && !world.contains_resource::<super::loading::Pending>()
    {
        let preferences = request
            .0
            .is_none()
            .then(|| {
                world
                    .get_resource::<InitialPreferences>()
                    .map(|preferences| preferences.0.clone())
            })
            .flatten();
        match super::loading::Pending::start(
            world.resource::<RunOptions>().assets.clone(),
            request.0,
            preferences,
            world.resource::<super::loading::Resident>(),
        ) {
            Ok(pending) => world.insert_resource(pending),
            Err(error) => {
                entry_failed(world, "New Game preparation", error);
                return;
            }
        }
    }
    let Some(pending) = world.get_resource::<super::loading::Pending>() else {
        return;
    };
    let result = match pending.poll() {
        Ok(None) => return,
        Ok(Some(result)) => result,
        Err(error) => Err(error),
    };
    let elapsed = pending.started.elapsed();
    world.remove_resource::<super::loading::Pending>();
    let session = match result {
        Ok(session) => session,
        Err(error) => {
            entry_failed(world, "New Game entry", error);
            return;
        }
    };
    let files = session.files();
    info!(
        "Field prepared in {:.3}s: {} bytes read",
        elapsed.as_secs_f64(),
        files.disk_bytes()
    );
    if session.restored_checkpoint.is_some() || !session.is_field() {
        super::saves::install_loaded(world, session);
    } else {
        activate(world, session);
    }
}

fn entry_failed(world: &mut World, scope: &str, error: anyhow::Error) {
    super::diagnostics::remember_failure(scope, &format_args!("{error:#}"));
    let diagnostics = world
        .resource::<super::loading::Resident>()
        .diagnostics
        .clone();
    // The title has not been retired yet. Clearing the one-shot request/worker
    // leaves it available for another action instead of retrying every update.
    world.remove_resource::<Request>();
    world.remove_resource::<super::loading::Pending>();
    if let Err(error) = diagnostics.report(scope, error) {
        super::diagnostics::fatal(world, scope, error);
    }
}

/// A fully validated candidate can replace the title only after preparation succeeds.
pub(super) fn activate(world: &mut World, mut session: Session) {
    if let Some(mut preferences) = world.get_resource_mut::<super::config::Preferences>() {
        let new_game = session.opening_sequence;
        preferences.apply(&mut session, new_game);
    }
    world.remove_resource::<super::TitleActive>();
    world.remove_resource::<super::saves::title::Selector>();
    super::saves::title::retire(world);
    super::session_screen::retire(world);
    let files = session.files();
    *world
        .resource::<super::loading::Resident>()
        .files
        .write()
        .unwrap() = Some(files);
    world
        .resource::<super::loading::Resident>()
        .active
        .store(false, std::sync::atomic::Ordering::Release);
    if let Some(mut events) = world.remove_resource::<Events>() {
        events.0.cancel();
    }
    world.resource_mut::<PendingAudio>().0 = None;
    world.resource_mut::<audio::MenuSounds>().control = None;
    let music: Vec<_> = world
        .query_filtered::<Entity, With<AudioPlayer<audio::GameAudio>>>()
        .iter(world)
        .collect();
    for entity in music {
        world.despawn(entity);
    }
    // Retain the title for returning sessions and share its output/camera.
    let models: Vec<_> = world
        .query_filtered::<Entity, (
            Or<(With<WorldAssetRoot>, With<crate::model_asset::Instance>)>,
            Without<super::scene::PartRoot>,
            Without<super::overworld::WorldRoot>,
        )>()
        .iter(world)
        .collect();
    for entity in models {
        world.despawn(entity);
    }
    let title_art: Vec<_> = world
        .query_filtered::<Entity, Or<(
            With<super::TitleQuad>,
            With<super::glow::GlowMesh>,
            With<super::scene::PartRoot>,
        )>>()
        .iter(world)
        .collect();
    for entity in title_art {
        world.entity_mut(entity).insert(Visibility::Hidden);
    }
    super::scene::suspend_title(world);
    let held = world.resource::<PendingInput>().held;
    world.insert_resource(PendingInput {
        held,
        ..Default::default()
    });
    world.insert_resource(session);
    info!("Started field {}", world.resource::<Session>().scene_name());
    super::diagnostics::record(world, true);
}

/// Replay testing resolves the pending encounter and resumes its original caller.
pub(super) fn skip_test_battles(options: Res<RunOptions>, session: Option<ResMut<Session>>) {
    if options.skip_battles
        && let Some(mut session) = session
    {
        if options.allow_incomplete_scripts && !session.allow_incomplete_scripts {
            session.allow_incomplete_scripts = true;
            if let Scene::Field(field) = &mut session.scene {
                field.session.allow_incomplete_scripts = true;
            }
        }
        if let Err(error) = session.events_mut().skip_battle_as_victory() {
            error!("Could not finish test battle: {error}");
        }
    }
}

/// The VM requests a field; the scene owner replaces it after validating its
/// cooked package. Outstanding callbacks are cancelled before actors retire.
pub(super) fn transition(world: &mut World) {
    if world.contains_resource::<super::overworld::warm::Candidate>() {
        return;
    }
    if world.contains_resource::<TransitionFailure>() {
        let retry = world
            .resource::<ButtonInput<KeyCode>>()
            .just_pressed(KeyCode::Enter)
            || world
                .query::<&Gamepad>()
                .iter(world)
                .any(|pad| pad.just_pressed(GamepadButton::South));
        if !retry {
            return;
        }
        world.remove_resource::<TransitionFailure>();
    }
    let Some(session) = world.get_resource::<Session>() else {
        return;
    };
    if session.events().world.world_transition.is_some()
        || session
            .overworld()
            .is_some_and(|s| s.session.world_destination().is_some())
    {
        transition_world(world);
        return;
    }
    let Some(request) = session.events().world.field_transition.clone() else {
        return;
    };
    if let Some(from) = super::transition_metrics::Place::current(world) {
        super::transition_metrics::begin(
            world,
            from,
            super::transition_metrics::Place::Field(request.map.clone()),
        );
    }
    world
        .resource::<super::loading::Resident>()
        .active
        .store(false, std::sync::atomic::Ordering::Release);
    let result = (|| -> Result<()> {
        let audio_ready = super::field_audio::leave_field(world)?;
        let next = if let Some(pending) = world.get_resource::<super::loading::FieldPending>() {
            if !audio_ready {
                return Ok(());
            }
            profile_span!("field handoff poll");
            let Some(result) = pending.poll()? else {
                return Ok(());
            };
            let pending = world
                .remove_resource::<super::loading::FieldPending>()
                .unwrap();
            if let Some(graphics) = pending.take_graphics() {
                world.insert_resource(graphics);
            }
            result?
        } else {
            info!(
                "Preparing field transition: {} -> {}; request={request:?}",
                world.resource::<Session>().scene_name(),
                request.map
            );
            super::diagnostics::record(world, true);
            let pending = super::loading::FieldPending::prefetch(
                world.resource::<RunOptions>().assets.clone(),
                request.map.clone(),
                world.resource::<super::loading::Resident>(),
                world.get_resource::<AssetServer>().cloned(),
                world.resource::<Session>().events().world.party.clone(),
                world.resource::<Session>().events().persistent_assets()?,
            )?;
            world.insert_resource(pending);
            return Ok(());
        };
        profile_span!(profile = "field session activation");
        world.resource_mut::<Session>().change_field(next)?;
        profile_span!(end profile);
        let files = world.resource::<Session>().files();
        *world
            .resource::<super::loading::Resident>()
            .files
            .write()
            .unwrap() = Some(files);
        info!("Entered field {} through SymphoniaScript", request.map);
        super::diagnostics::record(world, true);
        Ok(())
    })();
    if let Err(error) = result {
        transition_failed(world, error);
    }
}

fn transition_world(world: &mut World) {
    if let Some(from) = super::transition_metrics::Place::current(world) {
        super::transition_metrics::begin(world, from, super::transition_metrics::Place::World);
    }
    scene_fade::begin(world);
    if !scene_fade::outgoing(world) {
        world
            .resource::<super::loading::Resident>()
            .active
            .store(false, std::sync::atomic::Ordering::Release);
    }
    let result = (|| -> Result<()> {
        if let Some(task) = world.resource_mut::<Session>().pending_world.take() {
            let entry = match task.poll()? {
                Some(result) => result?,
                None => {
                    world.resource_mut::<Session>().pending_world = Some(task);
                    return Ok(());
                }
            };
            let source = entry.source.clone();
            let mut candidate = Session::world_session(entry)?;
            candidate.allow_incomplete_scripts =
                world.resource::<Session>().allow_incomplete_scripts;
            super::overworld::warm::Candidate::begin(
                world,
                candidate,
                super::overworld::warm::Commit::Transition(source),
            )?;
            return Ok(());
        }
        let cinematic = world
            .resource::<Session>()
            .events()
            .world
            .world_transition
            .as_ref()
            .and_then(|request| {
                if let resonance_events::WorldTarget::Cinematic { key, .. } = &request.target {
                    Some(key.clone())
                } else {
                    None
                }
            });
        let owner = world.resource::<Session>();
        let files = owner.files();
        let library = files
            .library()
            .context("world transition namespace missing")?;
        let assets = owner.events().persistent_assets()?;
        let models = super::overworld::Package::required_models(
            library,
            owner
                .events()
                .world
                .party
                .as_ref()
                .context("world transition party missing")?,
            &assets,
        )?;
        let cached = world
            .resource::<Session>()
            .world_package()
            .cloned()
            .filter(|package| match &cinematic {
                Some(key) => package
                    .world
                    .definition
                    .visuals
                    .cinematics
                    .contains_key(key),
                None => package.world.definition.visuals.cinematics.is_empty(),
            })
            .filter(|package| {
                models
                    .iter()
                    .all(|key| package.world.definition.visuals.models.contains_key(key))
            });
        let package = if let Some(package) = cached {
            package
        } else if let Some(pending) = world.get_resource::<super::loading::WorldPending>() {
            if scene_fade::outgoing(world) {
                return Ok(());
            }
            let Some(result) = pending.poll()? else {
                return Ok(());
            };
            world.remove_resource::<super::loading::WorldPending>();
            Arc::new(result?)
        } else {
            info!(
                "Preparing overworld transition from map {}",
                world.resource::<Session>().scene_name()
            );
            super::diagnostics::record(world, true);
            let pending = super::loading::WorldPending::overworld(
                library.clone(),
                world.resource::<super::loading::Resident>(),
                cinematic,
                assets,
                models,
            )?;
            world.insert_resource(pending);
            return Ok(());
        };
        let entry = world.resource::<Session>().prepare_world(package)?;
        let resident = world.resource::<super::loading::Resident>();
        let cache = resident.cache.clone();
        world.resource_mut::<Session>().pending_world = Some(super::loading::Task::spawn(
            "selected world entry",
            move |stop| {
                entry.capture(&mut cache.lock().unwrap(), || {
                    stop.load(std::sync::atomic::Ordering::Relaxed)
                })
            },
        )?);
        Ok(())
    })();
    if let Err(error) = result {
        transition_failed(world, error);
    }
}

fn finish_world_candidate(world: &mut World) {
    use super::overworld::warm::{Candidate, Commit};
    let commit = world.resource::<Candidate>().commit().clone();
    if matches!(commit, Commit::Transition(_)) && !world.contains_resource::<Session>() {
        Candidate::abort(world);
        return;
    }
    let result = (|| -> Result<()> {
        if let Commit::Transition(Some(source)) = &commit {
            ensure!(
                source.is_pending()
                    && world
                        .resource::<Session>()
                        .events()
                        .world
                        .world_transition
                        .as_ref()
                        .is_some_and(|request| request.operation.id() == source.id()),
                "world entry request was cancelled or replaced"
            );
        }
        if !world.resource::<Candidate>().ready(world)? {
            return Ok(());
        }
        if matches!(commit, Commit::Transition(_)) && !super::field_audio::leave_field(world)? {
            return Ok(());
        }
        let (candidate, commit) = Candidate::take(world);
        match commit {
            Commit::Loaded => super::saves::install_loaded_ready(world, candidate),
            Commit::Transition(_) => {
                scene_fade::cover(world);
                world.resource_mut::<Session>().replace_loaded(candidate);
                info!("Entered overworld through SymphoniaScript");
                super::diagnostics::record(world, true);
            }
        }
        Ok(())
    })();
    if let Err(error) = result {
        Candidate::abort(world);
        match commit {
            Commit::Loaded => super::saves::load_failed(world, error),
            Commit::Transition(_) => transition_failed(world, error),
        }
    }
}

/// Observe movie requests after the field's fixed update. Field loading and
/// input stay in one update path, including the scene before the story movie.
pub(super) fn advance(
    mut session: Option<ResMut<Session>>,
    mut movie: ResMut<movie::Playback>,
    mut images: ResMut<Assets<Image>>,
    mut exit: crate::diagnostics::Fatal,
) {
    let Some(session) = &mut session else {
        return;
    };
    if session.overworld().is_some() || session.events().world.screen_request.is_some() {
        return;
    }
    if movie.active {
        return;
    }
    let result = (|| -> Result<()> {
        if let Some(request) = session
            .field()
            .events
            .world
            .movie
            .clone()
            .filter(|request| request.operation.is_pending())
        {
            let prepared = {
                if session
                    .pending_movie
                    .as_ref()
                    .is_some_and(|(id, _)| *id != request.operation.id())
                {
                    session.pending_movie = None;
                }
                if let Some((_, pending)) = &session.pending_movie {
                    let Some(prepared) = pending.poll()? else {
                        return Ok(());
                    };
                    session.pending_movie = None;
                    Some(prepared?)
                } else {
                    let key = request.key.clone();
                    let files = session.files();
                    let library = files
                        .library()
                        .context("movie requires a named content library")?
                        .clone();
                    let pending =
                        super::loading::Task::spawn(format!("movie {key}"), move |stop| {
                            let mut snapshot = library.snapshot();
                            snapshot.reuse(files)?;
                            movie::Prepared::capture(&mut snapshot, &key, || {
                                stop.load(std::sync::atomic::Ordering::Relaxed)
                            })
                        })?;
                    session.pending_movie = Some((request.operation.id(), pending));
                    None
                }
            };
            let Some(prepared) = prepared else {
                return Ok(());
            };
            if !request.operation.is_pending() {
                return Ok(());
            }
            ensure!(
                prepared.key == request.key,
                "prepared movie differs from its request"
            );
            movie.start_script_movie(
                request.original,
                prepared,
                request.operation.clone(),
                &mut images,
            )?;
            session.field_mut().events.world.voice = None;
            session
                .field_mut()
                .events
                .world
                .audio_commands
                .push(resonance_events::AudioCommand::StopVoice);
            session.ready_for_field = false;
        } else {
            session.pending_movie = None;
        }
        Ok(())
    })();
    if let Err(error) = result {
        session.field_mut().events.cancel();
        exit.fail("field movie", error);
    }
}

pub(super) fn movie_handoff(mut session: Option<ResMut<Session>>, movie: Res<movie::Playback>) {
    if let Some(session) = &mut session
        && session.is_field()
        && !movie.active
        && !session.ready_for_field
        && session
            .field()
            .events
            .world
            .movie
            .as_ref()
            .is_some_and(|request| request.operation.progress().outcome.is_some())
    {
        session.ready_for_field = true;
        info!(
            "Movie returned to field {} presentation",
            session.scene_name()
        );
    }
}

/// Renderer readiness follows the active scene for audio, saves and handoffs.
pub(super) fn scene_ready(world: &mut World) -> bool {
    match world
        .get_resource::<Session>()
        .map(|session| session.is_field())
    {
        Some(true) => super::field_view::ready(world),
        Some(false) => super::overworld::ready(world),
        None => false,
    }
}
