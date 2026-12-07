//! Shared driver for the residency regression and the optional diagnostic tool.
use crate::new_game::Session;
use crate::new_game::scene_fade::Fade;
use crate::test_support::{TestApp, gpu, until};
use crate::transition_metrics::{Place, Record, Trace};
use anyhow::{Context as ContextExt, Result, ensure};
use bevy::{
    prelude::*,
    time::TimeUpdateStrategy::{self, ManualDuration},
};
use resonance_events::input::Button;
use resonance_events::{SceneDestination, battle};
use resonance_game::clock::UPDATE_STEP;
use std::sync::mpsc::Receiver;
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
        Ok(crate::test_support::run_options(
            crate::test_support::installed_assets()?,
        ))
    }

    pub fn common(&self) -> std::sync::Arc<crate::loading::startup::Common> {
        self.app
            .read_resource::<crate::loading::Resident>()
            .common
            .get()
            .expect("startup inputs missing")
    }

    pub fn enable_prediction(&mut self) {
        let mut options = self.app.edit_resource::<crate::RunOptions>();
        options.capture = None;
        options.speculative = true;
    }

    pub fn session(&self) -> &Session {
        self.app.read_resource()
    }

    pub fn session_mut(&mut self) -> &mut Session {
        self.app.edit_resource::<Session>().into_inner()
    }

    pub fn wait_for_playback(&mut self) -> Result<()> {
        self.wait("startup never released playback", |app| {
            app.read_resource::<crate::timing::Ready>().0
        })
    }

    pub fn enter_playable_field(&mut self) -> Result<()> {
        self.enter(332)?;
        self.clock(UPDATE_STEP);
        self.wait("field did not release control", |app| {
            app.read_resource::<Session>().field().player_has_control()
        })
    }

    pub fn press(&mut self, button: Button) -> Result<()> {
        self.session_mut()
            .field_mut()
            .step(crate::field_ui::fixture::tap(button))
    }

    pub fn select(&mut self, buttons: &[Button], frames: usize) -> Result<()> {
        for &button in buttons {
            self.press(button)?;
        }
        self.tick(frames)
    }

    pub fn advance(&mut self, frames: usize) -> Result<()> {
        for _ in 0..frames {
            self.update()?;
        }
        Ok(())
    }

    pub fn clock(&mut self, step: Duration) {
        self.app.insert_resource(ManualDuration(step));
    }

    pub fn tick(&mut self, frames: usize) -> Result<()> {
        self.clock(UPDATE_STEP);
        self.advance(frames)?;
        self.clock(Duration::ZERO);
        Ok(())
    }

    pub fn capture(&mut self, path: Option<std::path::PathBuf>) -> Result<image::RgbImage> {
        let receive = self.request_screenshot();
        let image = self.read_screenshot(receive)?;
        if let Some(path) = path {
            crate::screenshot::write(&image, &path, None)?;
        }
        Ok(image.try_into_dynamic()?.into_rgb8())
    }

    pub fn request_screenshot(&mut self) -> Receiver<Image> {
        let framebuffer = self.app.read_resource::<crate::Framebuffer>().0.clone();
        gpu::readback(&mut self.app, framebuffer)
    }

    pub fn read_screenshot(&mut self, receive: Receiver<Image>) -> Result<Image> {
        self.poll("screenshot timed out", || Ok(receive.try_recv().ok()))
    }

    /// The offscreen app owns the render and audio pumps while a job is pending.
    pub fn poll<T>(
        &mut self,
        message: &str,
        mut poll: impl FnMut() -> Result<Option<T>>,
    ) -> Result<T> {
        until(30, 0, message, || {
            let item = poll()?;
            if item.is_none() {
                self.update()?;
            }
            Ok(item)
        })
    }

    pub fn boot_with_options(
        mut options: crate::RunOptions,
        resolution: crate::Resolution,
        configure: impl FnOnce(&mut App),
    ) -> Result<Self> {
        options.capture = Some("unused-residency-test.png".into());
        let (mut app, _) = crate::build_app_with_display(options, resolution)?;
        let began = Instant::now();
        crate::finish_plugins(&mut app, 30, "GPU setup timed out", configure)?;
        app.insert_resource(ManualDuration(Duration::ZERO));
        #[cfg(feature = "preparation-trace")]
        let mut preparation_overlapped = false;
        loop {
            app.update();
            app.read_resource::<crate::diagnostics::FatalErrors>()
                .finish(crate::playthrough::check_exit(&app))?;
            #[cfg(feature = "preparation-trace")]
            {
                preparation_overlapped |= crate::loading::startup::pipelines_building(app.world());
            }
            if crate::loading::startup::ready(app.world()) {
                break;
            }
            ensure!(
                !app.read_resource::<crate::timing::Ready>().0
                    && app
                        .read_resource::<Assets<crate::materials::TitleOutput>>()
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
        let held = self.app.world().contains_resource::<Fade>()
            && matches!(self.app.read_resource::<TimeUpdateStrategy>(),ManualDuration(step) if step.is_zero());
        if held {
            self.clock(UPDATE_STEP);
        }
        self.app.update();
        if held {
            self.clock(Duration::ZERO);
        }
        crate::playthrough::check_exit(&self.app)?;
        crate::audio_output::attach_players(self.app.world_mut(), &self.mixer)?;
        for _ in 0..1600 {
            self.audio.next().context("offline audio stopped")?;
        }
        Ok(())
    }

    pub fn wait(&mut self, message: &str, mut ready: impl FnMut(&mut App) -> bool) -> Result<()> {
        until(30, 1, message, || {
            self.update()?;
            Ok(ready(&mut self.app).then_some(()))
        })
    }

    fn library(&self) -> Result<resonance_content::library::Library> {
        let world = self.app.world();
        world
            .resource::<crate::loading::Resident>()
            .library(&world.resource::<crate::RunOptions>().assets)
    }

    /// Numbered fields and the world map use the same admission and fade checks.
    pub fn enter(&mut self, map: impl Into<Option<u32>>) -> Result<()> {
        let target = match map.into() {
            Some(map) => Place::Field(self.request_scene(map)?),
            None => {
                self.request_world()?;
                Place::World
            }
        };
        self.wait_for_place(target)
    }

    pub fn request_scene(&mut self, map: u32) -> Result<resonance_content::field::document::Key> {
        let field = self
            .library()?
            .native_key::<resonance_content::field::document::Definition>(map)?;
        if self.app.world().contains_resource::<Session>() {
            self.request_destination(SceneDestination::Field {
                field: field.clone(),
                position: [-100., -100., 0.],
                heading: 0.,
            })?;
        } else {
            ensure!(map == 332, "the residency fixture starts in field 332");
            self.clock(Duration::ZERO);
            let common = self.common();
            let bytes = crate::saves::fixture::field(
                common.files.library().context("missing startup library")?,
                crate::test_support::field_checkpoint(&common.files)?,
            )?;
            crate::transition_metrics::begin(
                self.app.world_mut(),
                Place::Title,
                Place::Field(field.clone()),
            );
            self.app
                .insert_resource(crate::new_game::Request(Some(bytes)));
        }
        Ok(field)
    }

    fn request_destination(&mut self, destination: SceneDestination) -> Result<()> {
        self.clock(Duration::ZERO);
        let events = &mut self.session_mut().events;
        let resources = events.resources().clone();
        events
            .world
            .request_destination(destination, &resources)
            .map_err(anyhow::Error::msg)
    }

    pub fn request_world(&mut self) -> Result<()> {
        let key = self.library()?.native_key(2)?;
        self.request_destination(SceneDestination::Landmark { key, direction: 0 })
    }

    pub fn native_cinematic(&mut self, original: u16) -> Result<()> {
        let key = self.library()?.native_key(u32::from(original))?;
        let events = &mut self.session_mut().events;
        let resources = events.resources().clone();
        events
            .world
            .request_world_target(
                resonance_events::WorldTarget::Cinematic {
                    key,
                    original: Some(original),
                    following: SceneDestination::ResumeWorld,
                },
                &resources,
            )
            .map(|_| ())
            .map_err(anyhow::Error::msg)
    }

    pub fn wait_for_place(&mut self, target: Place) -> Result<()> {
        self.wait("scene admission timed out", |app| {
            app.world()
                .get_resource::<Session>()
                .is_some_and(|session| {
                    (match &target {
                        Place::Field(field) => session.field_key() == Some(field),
                        Place::World => session.overworld().is_some(),
                        _ => false,
                    }) && session.events.world.field_transition.is_none()
                        && session.events.world.world_transition.is_none()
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
            app.read_resource::<Trace>()
                .completed_since(sequence, destination.clone())
                .is_some()
        })?;
        self.transition_sequence = self.last_transition().sequence;
        Ok(())
    }

    pub fn last_transition(&self) -> &Record {
        self.app.read_resource::<Trace>().last.as_ref().unwrap()
    }

    pub fn battle(&mut self) -> Result<battle::Request> {
        self.battle_with_clock(ManualDuration(UPDATE_STEP))
    }

    #[cfg(feature = "preparation-trace")]
    pub fn battle_realtime(&mut self) -> Result<battle::Request> {
        // Held/manual frames leave Real's instant behind (or ahead of) wall time.
        // Rebase it before Automatic so entry cannot inherit a catch-up delta.
        self.app
            .edit_resource::<Time<Real>>()
            .update_with_instant(Instant::now());
        self.battle_with_clock(TimeUpdateStrategy::Automatic)
    }

    fn battle_with_clock(&mut self, clock: TimeUpdateStrategy) -> Result<battle::Request> {
        let realtime = matches!(clock, TimeUpdateStrategy::Automatic);
        self.app.insert_resource(clock);
        let library = self
            .session()
            .events
            .resources()
            .namespace()
            .map_err(anyhow::Error::msg)?;
        let formation = library.native_key(1)?;
        let arena = library.native_key(13)?;
        let request = self
            .session_mut()
            .events
            .world
            .request_battle(battle::Setup {
                encounter: battle::Encounter::Formation(formation),
                arena,
                route: [0; 5],
                music: None,
                defeat: battle::DefeatPolicy::ResumeEvent,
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
                    .read_resource::<crate::battle::Owner>()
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
        self.clock(Duration::ZERO);
        self.wait_for_transition(Place::Battle)?;
        Ok(request)
    }

    pub fn return_from_battle(&mut self, request: battle::Request) -> Result<()> {
        request
            .complete(battle::Outcome::Escaped)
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
            .read_resource::<crate::loading::Resident>()
            .active
            .load(std::sync::atomic::Ordering::Acquire)
}
