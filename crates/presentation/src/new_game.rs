//! Scene ownership, field preparation and checkpoint entry.
mod fields;
mod media;
mod transitions;
use crate::input::Controls as PlayerInput;
use crate::prelude::*;
pub(crate) use media::PreparedSkit;
#[cfg(test)]
use transitions::transition_failed;
pub(super) use transitions::{Request, Source, transition};
pub(crate) mod scene_fade;
use super::{Events, PendingAudio, RunOptions, audio, movie};
use super::{
    audio_output::Player as AudioPlayer,
    diagnostics,
    field_audio::Assets as Bank,
    loading::{Cache, Pending, Resident, Task},
    overworld, saves,
};
use anyhow::{Context as ContextExt, Result};
use bevy::prelude::*;
pub(super) use fields::{FieldArrival, FieldPackage, ScriptResources};
use resonance_content::{field::FieldAssets, prepared::Files};
use resonance_content::{menu_data::CustomizeSettings, session::SessionData};
use resonance_events::{
    PersistentState,
    party::{Party, Settings},
};
use resonance_game::field::{FieldCheckpoint, FieldEntry, FieldSession};

/// New Game, scene preparation and probes start with the same party defaults.
pub(crate) fn initial_progress(
    data: &SessionData,
    preferences: Option<CustomizeSettings>,
) -> Result<PersistentState> {
    let settings = Settings {
        preferences: preferences.unwrap_or_default(),
        ..default()
    };
    Ok(PersistentState::new(Party::new(data, settings)?))
}

pub(crate) fn story_progress(data: &SessionData, story: i32) -> Result<PersistentState> {
    let mut progress = initial_progress(data, None)?;
    progress.memory.write(
        symphonia_script::scenario::known_global_address(symphonia_constants::GlobalId::Story),
        symphonia_script::Width::S32,
        story,
    )?;
    Ok(progress)
}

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
    pub restored_checkpoint: Option<Arc<FieldCheckpoint>>,
    pub ready_for_field: bool,
    pub audio: Option<Arc<Bank>>,
    audio_bank: Arc<Bank>,
    pending_audio: Option<Task<Arc<Bank>>>,
    pending_models: Selection<overworld::ModelRequest, overworld::Package>,
    pending_skit: Selection<(resonance_content::skit::document::Key, u64), PreparedSkit>,
    skit_media: Option<media::SkitMedia>,
    pending_movie: Selection<u64, movie::Prepared>,
    opening_sequence: bool,
}

pub(super) enum Scene {
    Field(Box<FieldScene>),
    /// The scene owns the prepared world. Keep its original audio alongside
    /// it, independently of any augmented or temporarily selected bank.
    World(Box<overworld::Scene>, Arc<Bank>),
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
}

impl std::ops::Deref for Session {
    type Target = resonance_game::Live;
    fn deref(&self) -> &Self::Target {
        match &self.scene {
            Scene::Field(field) => &field.session.live,
            Scene::World(world, _) => &world.session.live,
        }
    }
}
impl std::ops::DerefMut for Session {
    fn deref_mut(&mut self) -> &mut Self::Target {
        match &mut self.scene {
            Scene::Field(field) => &mut field.session.live,
            Scene::World(world, _) => &mut world.session.live,
        }
    }
}

impl Session {
    pub(super) fn menu_resources(&self) -> &resonance_game::menu::Resources {
        match &self.scene {
            Scene::Field(field) => field.package.menu(),
            Scene::World(world, _) => world.package.menu(),
        }
    }

    pub(super) fn files(&self) -> Arc<Files> {
        self.menu_resources().files.clone()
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
            let Some(result) = task.result() else {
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

    /// Synchronous, isolated session for the capture and save tools.
    pub(crate) fn start(library: &Library, saved: Option<&FieldCheckpoint>) -> Result<Self> {
        let mut cache = Cache::default();
        match saved {
            Some(checkpoint) => FieldPackage::capture_saved(
                library,
                &mut checkpoint.clone(),
                &mut cache,
                default(),
                &|| false,
                None,
            ),
            None => FieldPackage::new_game(library, None, &mut cache, default(), &|| false, None),
        }
    }

    pub(super) fn from_field(session: FieldSession, package: Arc<FieldPackage>) -> Self {
        Self::new(Scene::Field(Box::new(FieldScene { session, package })))
    }

    fn new(scene: Scene) -> Self {
        let (audio, allow_incomplete_scripts) = match &scene {
            Scene::Field(field) => (
                field.package.audio.clone(),
                field.session.allow_incomplete_scripts,
            ),
            Scene::World(_, audio) => (audio.clone(), false),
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
        fn world_package(&self) -> Option<overworld::Package> =
            Scene::World(scene, audio) => Some(overworld::Package {
                world: scene.package.clone(), audio: audio.clone()
            }), None;
    }

    pub(super) fn is_field(&self) -> bool {
        matches!(self.scene, Scene::Field(_))
    }

    pub(super) fn field_assets(&self) -> &FieldAssets {
        &self.field_package().assets
    }

    pub(super) fn install_field_assets(
        &mut self,
        request: &resonance_events::ResourceRequest,
        prepared: Arc<FieldPackage>,
    ) -> Result<()> {
        let Scene::Field(field) = &mut self.scene else {
            unreachable!("dynamic resources require a field");
        };
        field
            .session
            .events
            .install_resource(request, prepared.resources().clone())?;
        field.package = prepared;
        Ok(())
    }

    pub(super) fn scene_name(&self) -> &str {
        self.field_key().map_or("world", |key| key.as_str())
    }

    pub(super) fn load_world_prepared(
        package: overworld::Package,
        saved: resonance_game::Checkpoint,
        cache: &mut Cache,
        cancelled: impl Fn() -> bool + Sync,
        calendar_time: Option<i64>,
    ) -> Result<Self> {
        let world = &package.world;
        let game = match saved {
            resonance_game::Checkpoint::World(saved) => saved.restore_at(world, calendar_time)?,
            resonance_game::Checkpoint::Field(field) => {
                resonance_game::overworld::Session::recover_field(field, world, calendar_time)?
            }
        };
        Self::world_session(game, package, cache, cancelled)
    }

    pub(super) fn replace_loaded(&mut self, candidate: Self) {
        self.events.cancel();
        *self = candidate;
    }

    pub(super) fn data(&self) -> &Arc<SessionData> {
        &self.menu_resources().session
    }

    fn world_entry(&self) -> Result<resonance_game::overworld::Entry> {
        let mut entry = resonance_game::overworld::Entry::from_transition(
            self,
            self.overworld().map(|scene| &scene.session),
        )?;
        if self.opening_sequence {
            entry.play_time = default();
        }
        Ok(entry)
    }

    #[cfg(test)]
    fn change_world(&mut self, package: overworld::Package) -> Result<()> {
        let world = self.world_entry()?.start(&package.world)?;
        self.commit_transition(Self::world_session(
            world,
            package,
            &mut Default::default(),
            || false,
        )?);
        Ok(())
    }

    /// The opening sequence is setup time. A clear save keeps its clock
    /// and lets the Grade Shop decide what carries into the new story.
    fn commit_transition(&mut self, mut candidate: Self) {
        if self.opening_sequence {
            candidate.play_time = Default::default();
            candidate.events.world.played_ticks = 0;
        }
        candidate.allow_incomplete_scripts = self.allow_incomplete_scripts;
        if self.is_field() && candidate.is_field() {
            candidate.field_mut().continue_ambient(self.field());
        }
        if let Some(reason) = &candidate.events.exploration_error {
            warn!(
                "Field {} entered as an exploration preview: {reason}",
                candidate.scene_name()
            );
        }
        self.replace_loaded(candidate);
    }

    #[cfg(test)]
    fn change_field(&mut self, cache: &mut Cache) -> Result<()> {
        let arrival = FieldArrival::stage(self)?;
        let (package, field) = arrival.prepare(
            &self.data().namespace,
            cache,
            Diagnostics::new(true),
            &|| false,
            |_, _, _| Ok(()),
        )?;
        self.commit_transition(Self::from_field(field, Arc::new(package)));
        Ok(())
    }
}

#[cfg(test)]
pub(crate) mod tests;

fn entry_failed(world: &mut World, error: anyhow::Error) {
    let scope = "New Game entry";
    diagnostics::remember_failure(scope, &format_args!("{error:#}"));
    let diagnostics = world.resource::<Resident>().diagnostics.clone();
    // The title has not been retired yet. Clearing the one-shot request/worker
    // leaves it available for another action instead of retrying every update.
    world.remove_resource::<Request>();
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
    resident.files.install(session.files());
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
        With<crate::model_asset::Root>,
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
    world.resource_mut::<PlayerInput>().title.reset_edges();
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
        if let Err(error) = session.events.skip_battle_as_victory() {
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
    if movie.active {
        return;
    }
    let Some(request) = session.requested_movie().cloned() else {
        if session.pending_movie.is_some() {
            session.pending_movie = None;
        }
        return;
    };
    if let Err(error) = session.advance_movie(request, &mut movie, &mut images) {
        session.events.cancel();
        exit.fail("field movie", error);
    }
}

impl Session {
    /// The field yields to the request before the decoder owns any output.
    /// A terminal screen takes priority over an outstanding movie.
    pub(super) fn requested_movie(&self) -> Option<&resonance_events::dialogue::Movie> {
        self.events.world.movie.as_ref().filter(|request| {
            self.is_field()
                && self.events.world.screen_request.is_none()
                && request.operation.is_pending()
        })
    }

    fn advance_movie(
        &mut self,
        request: resonance_events::dialogue::Movie,
        movie: &mut movie::Playback,
        images: &mut Assets<Image>,
    ) -> Result<()> {
        let prepared = self.select(
            |s| &mut s.pending_movie,
            request.operation.id(),
            |s| {
                let key = request.key.clone();
                Task::media(
                    format!("movie {key}"),
                    s.files(),
                    "movie requires a named content library",
                    move |snapshot| movie::Prepared::capture(snapshot, &key),
                )
            },
        )?;
        let Some(prepared) = prepared.filter(|_| request.operation.is_pending()) else {
            return Ok(());
        };
        (prepared.key == request.key).require("prepared movie differs from its request")?;
        movie.start_script_movie(request.original, prepared, request.operation, images)?;
        let world = &mut self.events.world;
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
