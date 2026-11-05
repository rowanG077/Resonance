//! Shared driver for the residency regression and the optional diagnostic tool.
use crate::new_game::Session;
use crate::transition_metrics::{Place, Trace};
use anyhow::{Context as ContextExt, Result, ensure};
use bevy::render::view::screenshot::{Screenshot, ScreenshotCaptured};
use bevy::{
    prelude::*,
    time::TimeUpdateStrategy::{self, ManualDuration},
};
use resonance_events::input::Button;
use resonance_game::{clock::UPDATE_STEP, field::FieldInput};
use std::sync::mpsc::{self, Receiver};
use std::time::{Duration, Instant};

pub(super) struct Scenario {
    pub app: App,
    #[cfg(feature = "preparation-trace")]
    pub boot_ms: f64,
    #[cfg(feature = "preparation-trace")]
    pub preparation_overlapped: bool,
    mixer: resonance_audio::playback::Control,
    audio: resonance_audio::playback::Offline,
    transition_sequence: u64,
}

impl Scenario {
    pub fn boot(resolution: crate::Resolution, configure: impl FnOnce(&mut App)) -> Result<Self> {
        Self::boot_with_options(Self::options()?, resolution, configure)
    }

    pub fn options() -> Result<crate::RunOptions> {
        let root = std::env::var_os("RESONANCE_TEST_ASSETS").context("assets required")?;
        Ok(crate::test_support::run_options(root))
    }

    pub fn common(&self) -> std::sync::Arc<crate::loading::startup::Common> {
        self.app
            .world()
            .resource::<crate::loading::Resident>()
            .common
            .get()
            .expect("startup inputs missing")
    }

    pub fn enable_prediction(&mut self) {
        let mut options = self.app.world_mut().resource_mut::<crate::RunOptions>();
        options.capture = None;
        options.speculative = true;
    }

    pub fn session(&self) -> &Session {
        self.app.world().resource()
    }

    pub fn session_mut(&mut self) -> &mut Session {
        self.app.world_mut().resource_mut::<Session>().into_inner()
    }

    pub fn wait_for_playback(&mut self) -> Result<()> {
        self.wait("startup never released playback", |app| {
            app.world().resource::<crate::timing::Ready>().0
        })
    }

    pub fn enter_playable_field(&mut self) -> Result<()> {
        self.enter(332)?;
        self.app.insert_resource(ManualDuration(UPDATE_STEP));
        self.wait("field did not release control", |app| {
            app.world()
                .resource::<Session>()
                .field()
                .player_has_control()
        })
    }

    pub fn press(&mut self, button: Button) -> Result<()> {
        self.session_mut().field_mut().step(FieldInput {
            pressed_buttons: [button].into(),
            ..default()
        })
    }

    pub fn advance(&mut self, frames: usize) -> Result<()> {
        for _ in 0..frames {
            self.update()?;
        }
        Ok(())
    }

    pub fn tick(&mut self, frames: usize) -> Result<()> {
        self.app.insert_resource(ManualDuration(UPDATE_STEP));
        self.advance(frames)?;
        self.app.insert_resource(ManualDuration(Duration::ZERO));
        Ok(())
    }

    pub fn request_screenshot(&mut self) -> Receiver<Image> {
        let framebuffer = self.app.world().resource::<crate::Framebuffer>().0.clone();
        let (send, receive) = mpsc::channel();
        self.app.world_mut().spawn(Screenshot(framebuffer)).observe(
            move |event: On<ScreenshotCaptured>| {
                send.send(event.image.clone()).unwrap();
            },
        );
        receive
    }

    pub fn read_screenshot(&mut self, receive: Receiver<Image>) -> Result<Image> {
        let start = Instant::now();
        loop {
            if let Ok(image) = receive.try_recv() {
                return Ok(image);
            }
            ensure!(start.elapsed().as_secs() < 30, "screenshot timed out");
            self.update()?;
        }
    }

    pub fn boot_with_options(
        mut options: crate::RunOptions,
        resolution: crate::Resolution,
        configure: impl FnOnce(&mut App),
    ) -> Result<Self> {
        options.capture = Some("unused-residency-test.png".into());
        let (mut app, _) = crate::build_app_with_display(options, resolution)?;
        let began = Instant::now();
        while app.plugins_state() == bevy::app::PluginsState::Adding {
            ensure!(began.elapsed().as_secs() < 30, "GPU setup timed out");
            bevy::tasks::tick_global_task_pools_on_main_thread();
            std::thread::sleep(Duration::from_millis(1));
        }
        configure(&mut app);
        app.finish();
        app.cleanup();
        app.insert_resource(ManualDuration(Duration::ZERO));
        #[cfg(feature = "preparation-trace")]
        let mut preparation_overlapped = false;
        loop {
            app.update();
            app.world()
                .resource::<crate::diagnostics::FatalErrors>()
                .finish(crate::playthrough::check_exit(&app))?;
            #[cfg(feature = "preparation-trace")]
            {
                preparation_overlapped |= crate::loading::startup::pipelines_building(app.world());
            }
            if crate::loading::startup::ready(app.world()) {
                break;
            }
            ensure!(
                !app.world().resource::<crate::timing::Ready>().0
                    && app
                        .world()
                        .resource::<Assets<crate::materials::TitleOutput>>()
                        .iter()
                        .all(|(_, output)| output.brightness.z == 1.),
                "cache preparation exposed or advanced startup playback"
            );
            ensure!(began.elapsed().as_secs() < 60, "residency boot timed out");
            std::thread::sleep(Duration::from_millis(1));
        }
        let (mixer, audio) = resonance_audio::playback::Offline::new();
        Ok(Self {
            app,
            #[cfg(feature = "preparation-trace")]
            boot_ms: began.elapsed().as_secs_f64() * 1000.,
            #[cfg(feature = "preparation-trace")]
            preparation_overlapped,
            mixer,
            audio,
            transition_sequence: 0,
        })
    }

    pub fn update(&mut self) -> Result<()> {
        let held = self
            .app
            .world()
            .contains_resource::<crate::new_game::scene_fade::Fade>()
            && matches!(self.app.world().resource::<TimeUpdateStrategy>(), ManualDuration(duration) if duration.is_zero());
        if held {
            self.app.insert_resource(ManualDuration(UPDATE_STEP));
        }
        self.app.update();
        if held {
            self.app.insert_resource(ManualDuration(Duration::ZERO));
        }
        crate::playthrough::check_exit(&self.app)?;
        crate::audio_output::attach_players(self.app.world_mut(), &self.mixer)?;
        for _ in 0..1600 {
            self.audio.next().context("offline audio stopped")?;
        }
        Ok(())
    }

    pub fn wait(&mut self, message: &str, mut ready: impl FnMut(&mut App) -> bool) -> Result<()> {
        let since = Instant::now();
        loop {
            self.update()?;
            if ready(&mut self.app) {
                return Ok(());
            }
            ensure!(since.elapsed().as_secs() < 30, "{message}");
            std::thread::sleep(Duration::from_millis(1));
        }
    }

    fn library(&self) -> Result<resonance_content::library::Library> {
        let world = self.app.world();
        world
            .resource::<crate::loading::Resident>()
            .library(&world.resource::<crate::RunOptions>().assets)
    }

    pub fn native_field(&self, map: u32) -> Result<resonance_content::field::document::Key> {
        self.library()?.native_key(map)
    }

    pub fn enter(&mut self, map: u32) -> Result<()> {
        self.request_scene(map)?;
        self.wait_for_scene(map)
    }

    pub fn request_scene(&mut self, map: u32) -> Result<()> {
        let field = self.native_field(map)?;
        self.app.insert_resource(ManualDuration(Duration::ZERO));
        if self.app.world().contains_resource::<Session>() {
            self.request_destination(resonance_events::SceneDestination::Field {
                field,
                position: [-100., -100., 0.],
                heading: 0.,
            })?;
        } else {
            ensure!(map == 332, "the residency fixture starts in field 332");
            let common = self.common();
            let work = tempfile::tempdir()?;
            let save = work.path().join("checkpoint.json");
            crate::saves::prepare_checkpoint_fixture(
                common.files.library().context("missing startup library")?,
                crate::test_support::field_checkpoint(&common.files)?,
                &save,
            )?;
            crate::transition_metrics::begin(
                self.app.world_mut(),
                Place::Title,
                Place::Field(field),
            );
            self.app
                .insert_resource(crate::new_game::Request(Some(std::fs::read(save)?)));
        }
        Ok(())
    }

    fn request_destination(
        &mut self,
        destination: resonance_events::SceneDestination,
    ) -> Result<()> {
        self.app.insert_resource(ManualDuration(Duration::ZERO));
        let events = self.session_mut().events_mut();
        let resources = events.resources().clone();
        events
            .world
            .request_destination(destination, &resources)
            .map_err(anyhow::Error::msg)
    }

    pub fn request_world(&mut self) -> Result<()> {
        let key = self.library()?.native_key(2)?;
        self.request_destination(resonance_events::SceneDestination::Landmark { key, direction: 0 })
    }

    pub fn enter_world(&mut self) -> Result<()> {
        self.request_world()?;
        self.wait_for_world()
    }

    pub fn native_cinematic(&mut self, original: u16) -> Result<()> {
        let key = self.library()?.native_key(u32::from(original))?;
        let events = self.session_mut().events_mut();
        let resources = events.resources().clone();
        events
            .world
            .request_world_target(
                resonance_events::WorldTarget::Cinematic {
                    key,
                    original: Some(original),
                    following: resonance_events::SceneDestination::ResumeWorld,
                },
                &resources,
            )
            .map(|_| ())
            .map_err(anyhow::Error::msg)
    }

    pub fn wait_for_scene(&mut self, map: u32) -> Result<()> {
        self.wait_for_place(Place::Field(self.native_field(map)?))
    }

    pub fn wait_for_world(&mut self) -> Result<()> {
        self.wait_for_place(Place::World)
    }

    fn wait_for_place(&mut self, target: Place) -> Result<()> {
        self.wait("scene admission timed out", |app| {
            app.world()
                .get_resource::<Session>()
                .is_some_and(|session| {
                    (match &target {
                        Place::Field(field) => session.field_key() == Some(field),
                        Place::World => session.overworld().is_some(),
                        _ => false,
                    }) && session.events().world.field_transition.is_none()
                        && session.events().world.world_transition.is_none()
                })
                && scene_ready(app)
        })?;
        self.wait_for_transition(target)?;
        self.wait("scene fade did not finish", |app| {
            !app.world()
                .contains_resource::<crate::new_game::scene_fade::Fade>()
        })
    }

    fn wait_for_transition(&mut self, destination: Place) -> Result<()> {
        let sequence = self.transition_sequence;
        self.wait("scene frame submission timed out", |app| {
            app.world()
                .resource::<Trace>()
                .completed_since(sequence, destination.clone())
                .is_some()
        })?;
        self.transition_sequence = self
            .app
            .world()
            .resource::<Trace>()
            .last
            .as_ref()
            .unwrap()
            .sequence;
        Ok(())
    }

    pub fn battle(&mut self) -> Result<resonance_events::battle::Request> {
        self.battle_with_clock(ManualDuration(UPDATE_STEP))
    }

    #[cfg(feature = "preparation-trace")]
    pub fn battle_realtime(&mut self) -> Result<resonance_events::battle::Request> {
        // Held/manual frames leave Real's instant behind (or ahead of) wall time.
        // Rebase it before Automatic so entry cannot inherit a catch-up delta.
        self.app
            .world_mut()
            .resource_mut::<Time<Real>>()
            .update_with_instant(Instant::now());
        self.battle_with_clock(TimeUpdateStrategy::Automatic)
    }

    fn battle_with_clock(
        &mut self,
        clock: TimeUpdateStrategy,
    ) -> Result<resonance_events::battle::Request> {
        let realtime = matches!(clock, TimeUpdateStrategy::Automatic);
        self.app.insert_resource(clock);
        let session = self.session();
        let library = session
            .events()
            .resources()
            .namespace()
            .map_err(anyhow::Error::msg)?;
        let formation = library.native_key::<resonance_content::battle_rules::Formation>(1)?;
        let arena =
            library.native_key::<resonance_content::battle_stage::document::Definition>(13)?;
        let request = self
            .session_mut()
            .events_mut()
            .world
            .request_battle(resonance_events::battle::Setup {
                encounter: resonance_events::battle::Encounter::Formation(formation),
                arena,
                route: [0; 5],
                music: None,
                defeat: resonance_events::battle::DefeatPolicy::ResumeEvent,
            })
            .map_err(anyhow::Error::msg)?;
        let mut observed_shatter = false;
        let mut last_entry_update = None;
        let mut animated_entry = false;
        self.wait("battle admission timed out", |app| {
            let (presenting, transition) = crate::battle::entry_status(app.world());
            observed_shatter |= transition;
            if transition && presenting {
                let (_, update, _) = app
                    .world()
                    .resource::<crate::battle::Owner>()
                    .capture_clock()
                    .unwrap();
                animated_entry |= last_entry_update.is_some_and(|previous| update > previous);
                last_entry_update = Some(update);
            }
            presenting && !transition
        })?;
        ensure!(
            realtime || animated_entry,
            "battle opening stayed frozen beneath the shatter"
        );
        ensure!(
            !realtime || observed_shatter,
            "battle benchmark requires a visible outgoing scene and shatter"
        );
        self.app.insert_resource(ManualDuration(Duration::ZERO));
        self.wait_for_transition(Place::Battle)?;
        Ok(request)
    }

    pub fn return_from_battle(&mut self, request: resonance_events::battle::Request) -> Result<()> {
        request
            .complete(resonance_events::battle::Outcome::Escaped)
            .map_err(anyhow::Error::msg)?;
        self.wait("battle return timed out", |app| {
            !app.world().contains_resource::<crate::battle::Owner>() && scene_ready(app)
        })?;
        let session = self.session();
        self.wait_for_transition(if session.is_field() {
            Place::Field(session.field_key().unwrap().clone())
        } else {
            Place::World
        })
    }
}

pub(super) fn scene_ready(app: &mut App) -> bool {
    crate::new_game::scene_ready(app.world_mut())
        && app
            .world()
            .resource::<crate::loading::Resident>()
            .active
            .load(std::sync::atomic::Ordering::Acquire)
}
