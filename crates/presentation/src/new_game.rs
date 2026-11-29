//! Scene ownership, field preparation and checkpoint entry.
mod fields;
mod media;
mod transitions;
pub(crate) use media::PreparedSkit;
use transitions::finish_world_candidate;
pub(super) use transitions::transition;
#[cfg(test)]
use transitions::transition_failed;
pub(crate) mod scene_fade;
use super::{Events, PendingAudio, PendingInput, RunOptions, audio, movie};
use super::{
    audio_output::Player as AudioPlayer,
    diagnostics,
    field_audio::Assets as Bank,
    loading::{Cache, Pending, Resident, Task},
    overworld, saves,
};
use anyhow::{Context as ContextExt, Result, ensure};
use bevy::prelude::*;
pub(super) use fields::{FieldPackage, FieldState, ScriptResources};
use resonance_content::{
    diagnostics::Diagnostics, library::Library, menu_data::CustomizeSettings, session::SessionData,
};
use resonance_content::{field::FieldAssets, prepared::Files};
use resonance_events::{
    EventRuntime,
    party::{Party, Settings},
};
use resonance_game::field::{FieldCheckpoint, FieldEntry, FieldSession};
use resonance_game::{clock::PlayTime, menu::Menu};
#[cfg(test)]
use std::collections::BTreeSet;
use std::{path::Path, sync::Arc};

#[derive(Resource)]
pub(super) struct Request(pub Option<Vec<u8>>);

/// Keep the source and its pending operation alive after preparation fails.
#[derive(Resource)]
pub(super) struct TransitionFailure;

#[derive(Resource)]
pub(super) struct InitialPreferences(pub CustomizeSettings);

#[derive(Resource)]
pub(super) struct Session {
    pub scene: Scene,
    pub allow_incomplete_scripts: bool,
    /// Actual publication state, retained for load validation before normal updates.
    pub restored_checkpoint: Option<FieldCheckpoint>,
    pub ready_for_field: bool,
    pub audio: Option<Arc<Bank>>,
    audio_bank: Arc<Bank>,
    pending_audio: Option<Task<Arc<Bank>>>,
    pending_models: Option<super::loading::WorldPending>,
    pending_world: Option<Task<media::WorldEntry>>,
    pending_skit: Selection<(resonance_content::skit::document::Key, u64), PreparedSkit>,
    skit_media: Option<media::SkitMedia>,
    pending_movie: Selection<u64, movie::Prepared>,
    opening_sequence: bool,
}

pub(super) enum Scene {
    Field(Box<FieldScene>),
    World(Box<overworld::Scene>, Arc<overworld::Package>),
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

type Selection<K, T> = Option<(K, Task<T>)>;

/// Fields and travel keep their own simulation state. Access shared services
/// on the active scene without copying them into another session model.
macro_rules! scene_access {
    (only $(
        $vis:vis fn $name:ident($($receiver:tt)+) -> $ty:ty = $variant:pat => $body:expr, $other:expr;
    )+) => {
        $($vis fn $name($($receiver)+) -> $ty {
            match $($receiver)+.scene {
                $variant => $body,
                _ => $other,
            }
        })+
    };
    ($(
        fn $name:ident($($receiver:tt)+) -> $ty:ty = |$scene:ident| $body:expr;
    )+) => {
        $(pub(super) fn $name($($receiver)+) -> $ty {
            match $($receiver)+.scene {
                Scene::Field($scene) => $body,
                Scene::World($scene, _) => $body,
            }
        })+
    };
}

impl Session {
    scene_access! {
        fn menu(&self) -> Option<&Menu> = |scene| scene.session.menu.as_ref();
        fn menu_mut(&mut self) -> Option<&mut Menu> = |scene| scene.session.menu.as_mut();
        fn events(&self) -> &EventRuntime = |scene| &scene.session.events;
        fn events_mut(&mut self) -> &mut EventRuntime = |scene| &mut scene.session.events;
        fn play_time(&self) -> PlayTime = |scene| scene.session.play_time;
        fn advance_play_time(&mut self) -> () = |scene| scene.session.play_time.advance();
        fn files(&self) -> Arc<Files> = |scene| scene.package.files.clone();
        fn pending_skit(&self) -> Option<&resonance_events::skit::Request> = |s| s.session.pending_skit();
        fn skit_active(&self) -> bool = |scene| scene.session.active_skit.is_some();
    }

    /// A superseded media request cancels its worker before another starts.
    /// Never publish bytes from a previous operation on the same resource.
    fn select<K: Eq, T: Send + 'static>(
        &mut self,
        slot: fn(&mut Self) -> &mut Selection<K, T>,
        key: K,
        start: impl FnOnce(&Self) -> Result<Task<T>>,
    ) -> Result<Option<T>> {
        let pending = slot(self);
        if let Some((id, task)) = pending
            && *id == key
        {
            let Some(result) = task.poll()? else {
                return Ok(None);
            };
            *pending = None;
            return result.map(Some);
        }
        *pending = None;
        let task = start(self)?;
        *slot(self) = Some((key, task));
        Ok(None)
    }

    pub(super) fn audio_assets(&self) -> &Arc<Bank> {
        &self.audio_bank
    }

    pub(super) fn movie_owns_audio(&self) -> bool {
        self.is_field() && !self.ready_for_field
    }

    #[cfg(test)]
    pub(super) fn load(root: &Path) -> Result<Self> {
        let library = Library::open(root, &[])?;
        Self::start(&library)
    }

    pub(super) fn capture_start(
        library: &Library,
        saved: Option<FieldCheckpoint>,
        preferences: Option<CustomizeSettings>,
        cache: &mut Cache,
        diagnostics: Diagnostics,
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
        initial_preferences: Option<CustomizeSettings>,
    ) -> Result<Self> {
        ensure!(
            saved.is_none() || initial_preferences.is_none(),
            "initial preferences require a fresh New Game"
        );
        if let Some(preferences) = &initial_preferences {
            preferences.validate()?;
        }
        let data = &initial.data;
        let field = saved
            .as_ref()
            .map_or(&data.initial.start_field, |saved| &saved.field);
        ensure!(
            &initial.assets.key == field,
            "prepared field differs from session start"
        );
        let (field, restored_checkpoint) = if let Some(checkpoint) = &saved {
            initial.restore(checkpoint, initial.files.catalogue()?.clone())?
        } else {
            let entry = FieldEntry {
                persistent: resonance_events::PersistentState {
                    party: Some(Party::new(
                        data,
                        Settings {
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

    // Strict field access reports a programming error. Callers handling both
    // scene types use the optional accessors below.
    scene_access! {
        only
        pub(super) fn field(&self) -> &FieldSession = Scene::Field(f) => &f.session,
            panic!("field access requires an active field");
        pub(super) fn field_mut(&mut self) -> &mut FieldSession = Scene::Field(f) => &mut f.session,
            panic!("field access requires an active field");
        pub(super) fn field_package(&self) -> &Arc<FieldPackage> = Scene::Field(f) => &f.package,
            panic!("field resources require an active field");
        pub(super) fn field_key(&self) -> Option<&resonance_content::field::document::Key> =
            Scene::Field(f) => Some(&f.package.assets.key), None;
        pub(super) fn overworld(&self) -> Option<&overworld::Scene> =
            Scene::World(scene, _) => Some(scene), None;
        pub(super) fn overworld_mut(&mut self) -> Option<&mut overworld::Scene> =
            Scene::World(scene, _) => Some(scene), None;
        fn world_package(&self) -> Option<&Arc<overworld::Package>> =
            Scene::World(_, package) => Some(package), None;
    }

    pub(super) fn is_field(&self) -> bool {
        matches!(self.scene, Scene::Field(_))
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

    pub(super) fn scene_name(&self) -> &str {
        self.field_key().map_or("world", |key| key.as_str())
    }

    pub(super) fn load_world_prepared(
        package: Arc<overworld::Package>,
        saved: resonance_game::Checkpoint,
        cache: &mut Cache,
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
        let scene = overworld::Scene::new(entry.session, package.world.clone())?;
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

    pub(super) fn data(&self) -> &Arc<SessionData> {
        self.events()
            .resources()
            .session_data
            .as_ref()
            .expect("active scene has prepared session definitions")
    }

    fn prepare_world(&self, package: Arc<overworld::Package>) -> Result<media::WorldEntry> {
        use resonance_game::overworld::Session as Travel;
        let world = &package.world;
        let persistent = self.events().persistent_state()?;
        let transition = self.events().world.world_transition.as_ref();
        let mut session = if let Some(scene) = self.overworld()
            && let Some(destination) = scene.session.world_destination()
        {
            scene
                .session
                .change_world(world.assets(destination, &persistent)?)?
        } else {
            let request = transition.context("world transition is missing")?;
            let play_time = if self.opening_sequence {
                Default::default()
            } else {
                self.play_time()
            };
            if let resonance_events::WorldTarget::Cinematic { key, .. } = &request.target {
                let definition = world
                    .definition
                    .visuals
                    .cinematics
                    .get(key)
                    .context("world cinematic is not prepared")?
                    .clone();
                Travel::play_cinematic(world, request, Arc::new(definition), persistent, play_time)?
            } else {
                let destination = overworld::destination(&request.target, &persistent, world)?;
                Travel::return_from_field(
                    world.assets(destination, &persistent)?,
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
            source: transition.map(|request| request.operation.clone()),
        })
    }

    #[cfg(test)]
    fn change_world(&mut self, package: Arc<overworld::Package>) -> Result<()> {
        let entry = self
            .prepare_world(package)?
            .capture(&mut Default::default(), || false)?;
        let candidate = Self::world_session(entry)?;
        self.replace_loaded(candidate);
        Ok(())
    }

    fn change_field(&mut self, package: Arc<FieldPackage>) -> Result<()> {
        let starting_story = self.opening_sequence;
        let field = if let Some(scene) = self.overworld() {
            package.destination(&scene.session.events)?;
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
    data: &SessionData,
) -> Result<()> {
    // Field setup may yield; never confirm dialogue to make a checkpoint loadable.
    let mut settled = false;
    for _ in 0..120 {
        let had_control = field.checkpoint().is_ok();
        let world = &field.events.world;
        ensure!(
            !world.blocked_by_movie()
                && world.dialogue.values().all(|d| !d.operation.is_pending())
                && world.choices.values().all(|c| !c.operation.is_pending())
                && world.field_transition.is_none(),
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
    field.play_time = PlayTime::resume(checkpoint.played_ticks);
    Ok(())
}

#[cfg(test)]
pub(crate) mod tests;

/// Exclusive access makes replacement atomic: validate first, then cancel
/// the old scene. A missing asset leaves the title usable for another attempt.
pub(super) fn enter(world: &mut World) {
    if world.contains_resource::<overworld::warm::Candidate>() {
        finish_world_candidate(world);
        return;
    }
    if !super::loading::startup::ready(world) || world.contains_resource::<Session>() {
        return;
    }
    if let Some(Request(checkpoint)) = world.remove_resource::<Request>()
        && !world.contains_resource::<Pending>()
    {
        let preferences = world
            .get_resource::<InitialPreferences>()
            .filter(|_| checkpoint.is_none())
            .map(|p| p.0.clone());
        match Pending::start(
            world.resource::<RunOptions>().assets.clone(),
            checkpoint,
            preferences,
            world.resource::<Resident>(),
        ) {
            Ok(pending) => world.insert_resource(pending),
            Err(error) => {
                entry_failed(world, "New Game preparation", error);
                return;
            }
        }
    }
    let Some(pending) = world.get_resource::<Pending>() else {
        return;
    };
    let Some(result) = pending.result() else {
        return;
    };
    let elapsed = pending.started.elapsed();
    world.remove_resource::<Pending>();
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
        saves::install_loaded(world, session);
    } else {
        activate(world, session);
    }
}

fn entry_failed(world: &mut World, scope: &str, error: anyhow::Error) {
    diagnostics::remember_failure(scope, &format_args!("{error:#}"));
    let diagnostics = world.resource::<Resident>().diagnostics.clone();
    // The title has not been retired yet. Clearing the one-shot request/worker
    // leaves it available for another action instead of retrying every update.
    world.remove_resource::<Request>();
    world.remove_resource::<Pending>();
    if let Err(error) = diagnostics.report(scope, error) {
        diagnostics::fatal(world, scope, error);
    }
}

/// A fully validated candidate can replace the title only after preparation succeeds.
pub(super) fn activate(world: &mut World, mut session: Session) {
    if let Some(mut preferences) = world.get_resource_mut::<super::config::Preferences>() {
        let new_game = session.opening_sequence;
        preferences.apply(&mut session, new_game);
    }
    world.remove_resource::<super::TitleActive>();
    world.remove_resource::<saves::title::Selector>();
    saves::title::retire(world);
    super::session_screen::retire(world);
    let resident = world.resource::<Resident>();
    *resident.files.write().unwrap() = Some(session.files());
    resident
        .active
        .store(false, std::sync::atomic::Ordering::Release);
    if let Some(mut events) = world.remove_resource::<Events>() {
        events.0.cancel();
    }
    world.resource_mut::<PendingAudio>().0 = None;
    world.resource_mut::<audio::MenuSounds>().control = None;
    world.despawn_all::<With<AudioPlayer<audio::GameAudio>>>();
    // Retain the title for returning sessions and share its output/camera.
    world.despawn_all::<(
        Or<(With<WorldAssetRoot>, With<crate::model_asset::Root>)>,
        Without<super::scene::PartRoot>,
        Without<overworld::WorldRoot>,
    )>();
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
    world.resource_mut::<PendingInput>().reset_edges();
    world.insert_resource(session);
    info!("Started field {}", world.resource::<Session>().scene_name());
    diagnostics::record(world, true);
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

/// Observe movie requests after the field's fixed update. Field loading and
/// input stay in one update path, including the scene before the story movie.
pub(super) fn advance(
    mut session: Option<ResMut<Session>>,
    mut movie: ResMut<movie::Playback>,
    mut images: ResMut<Assets<Image>>,
    mut exit: crate::diagnostics::Fatal,
) {
    let Some(session) = &mut session else { return };
    if movie.active || !session.is_field() || session.events().world.screen_request.is_some() {
        return;
    }
    if let Err(error) = session.advance_movie(&mut movie, &mut images) {
        session.events_mut().cancel();
        exit.fail("field movie", error);
    }
}

impl Session {
    fn advance_movie(
        &mut self,
        movie: &mut movie::Playback,
        images: &mut Assets<Image>,
    ) -> Result<()> {
        let current = &self.events().world.movie;
        let Some(request) = current
            .as_ref()
            .filter(|r| r.operation.is_pending())
            .cloned()
        else {
            self.pending_movie = None;
            return Ok(());
        };
        let key = request.key.clone();
        let prepared = self.select(
            |s| &mut s.pending_movie,
            request.operation.id(),
            |s| {
                Task::media(
                    format!("movie {key}"),
                    s.files(),
                    "movie requires a named content library",
                    move |snapshot, cancelled| movie::Prepared::capture(snapshot, &key, cancelled),
                )
            },
        )?;
        let Some(prepared) = prepared.filter(|_| request.operation.is_pending()) else {
            return Ok(());
        };
        ensure!(
            prepared.key == request.key,
            "prepared movie differs from its request"
        );
        movie.start_script_movie(
            request.original,
            prepared,
            request.operation.clone(),
            images,
        )?;
        let world = &mut self.events_mut().world;
        world.voice = None;
        world
            .audio_commands
            .push(resonance_events::AudioCommand::StopVoice);
        self.ready_for_field = false;
        Ok(())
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
        Some(false) => overworld::ready(world),
        None => false,
    }
}
