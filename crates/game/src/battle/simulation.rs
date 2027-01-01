use super::{command, encounter, event_models, feedback, lifecycle, results};
use crate::prelude::*;
use resonance_battle::{Battle, BattleClock, BattleFrame, BattlePhase};
use resonance_events::{
    Fork, Operation, OperationFork,
    battle::{Request, Setup},
};

resonance_events::scene_state! {
    /// CPU state shared by the committed visit and isolated predictions.
    pub struct Simulation {
        pub core: Battle = core => clone,
        pub lifecycle: lifecycle::Lifecycle = lifecycle => fork,
        pub feedback: feedback::Player = feedback => clone,
        effects: resonance_battle::Effects = effects => clone,
        event_models: Option<event_models::State> = event_models => clone,
    }
    fn new(core: Battle, lifecycle: lifecycle::Lifecycle, feedback: feedback::Player,
        effects: resonance_battle::Effects, event_models: Option<event_models::State>) -> Self;
}

/// The renderer takes this list by value, including any guest rigs bound by the event script.
pub struct Graphics {
    pub files: Arc<Files>,
    pub stage: resonance_content::battle_stage::Stage,
    pub scenery_models: BTreeMap<u8, super::stage::Model>,
    pub models: Vec<encounter::RenderModel>,
    pub accessories: Vec<encounter::ModelAccessory>,
    pub effects: Vec<encounter::RenderEffect>,
    pub trails: Vec<encounter::RenderTrail>,
}

/// Field-owned inputs captured together before the preparation worker starts.
pub struct Entry {
    caller: Operation,
    snapshot: Snapshot<'static>,
    common: Option<Arc<encounter::Common>>,
    party: Party,
    setup: Setup,
    options: encounter::PrepareOptions,
    data: Arc<SessionData>,
    gameplay_random: resonance_events::GameplayRandom,
}

/// Duration comes from the same dub and PCM that play the defeat cue.
pub trait Recordings: Sized {
    type Cache;
    fn capture_named(
        catalogue: &resonance_content::battle_audio::document::Catalogue,
        selected: &resonance_content::field_audio::Selection,
        snapshot: &mut Snapshot,
        cache: &mut Self::Cache,
    ) -> Result<Arc<Self>>;
    fn duration(&self, sound: resonance_battle::Sound) -> Option<u32>;
}

/// The worker cannot publish an actor or a recording independently.
pub struct Ready<A, H> {
    caller: Operation,
    simulation: Simulation,
    media: Media<A, H>,
}

impl<A, H> Ready<A, H> {
    /// Check the worker's original caller again before changing the audio,
    /// graphics or active session. Predictions can have the same request ID.
    pub fn enter(self, world: &GameWorld, request: &Request) -> Result<(Simulation, Media<A, H>)> {
        world
            .check_battle_request(request)
            .map_err(anyhow::Error::msg)?;
        self.caller
            .same_token(&request.operation)
            .require("battle was prepared for another request")?;
        Ok((self.simulation, self.media))
    }
}

/// Host assets are independent of any prediction fork.
pub struct Media<A, H> {
    pub audio: Arc<A>,
    pub enemies: H,
    pub graphics: Graphics,
    pub ui: resonance_content::battle_ui::Art,
    pub game_over: Option<crate::game_over::Assets>,
    pub unison: Arc<resonance_content::battle_unison::Catalogue>,
    pub authored_cutins: BTreeMap<resonance_battle::ArteScene, resonance_content::font::UiTexture>,
    pub cutins: BTreeMap<resonance_battle::ArteScene, resonance_content::battle_scene::Texture>,
    pub characters: Vec<resonance_content::characters::Key>,
    pub music: resonance_content::music::Key,
    pub entry_seed: u64,
}

impl Entry {
    /// Select the lineup, encounter pools and seed together. Cancelling an
    /// entry leaves the field's party and random stream unchanged.
    pub fn capture(
        events: &EventRuntime,
        request: &Request,
        field: Option<resonance_content::field::document::Key>,
        data: Arc<SessionData>,
        mut snapshot: Snapshot<'static>,
        common: Option<Arc<encounter::Common>>,
    ) -> Result<Self> {
        let world = &events.world;
        world
            .check_battle_request(request)
            .map_err(anyhow::Error::msg)?;
        snapshot
            .uses_library(&data.namespace)
            .require("battle session belongs to another content namespace")?;
        let mut gameplay_random = world.gameplay_random;
        let setup = request.select(&mut snapshot, &mut gameplay_random)?;
        let options =
            encounter::PrepareOptions::capture(events, request, field, gameplay_random.next_u64())?;
        Ok(Self {
            caller: request.operation.clone(),
            snapshot,
            common,
            data,
            setup,
            options,
            gameplay_random,
            party: request.battle_party(world.party.as_ref().context("battle has no party")?),
        })
    }

    pub fn setup(&self) -> &Setup {
        &self.setup
    }
    pub fn options(&self) -> &encounter::PrepareOptions {
        &self.options
    }

    #[cfg(feature = "test-support")]
    pub fn fixture(
        world: &GameWorld,
        request: &Request,
        data: Arc<SessionData>,
        options: encounter::PrepareOptions,
    ) -> Result<Self> {
        world
            .check_battle_request(request)
            .map_err(anyhow::Error::msg)?;
        Ok(Self {
            caller: request.operation.clone(),
            snapshot: data.namespace.snapshot(),
            common: None,
            party: request.battle_party(world.party.as_ref().context("battle has no party")?),
            setup: request.setup.clone(),
            data,
            options,
            gameplay_random: world.gameplay_random,
        })
    }

    #[cfg(feature = "test-support")]
    pub fn fixture_inputs(&mut self) -> (&mut Party, &mut Arc<SessionData>) {
        (&mut self.party, &mut self.data)
    }

    /// Capture and bind against one worker snapshot, including the host's
    /// selected recordings. Never publish the auxiliary binding tables.
    pub fn prepare<A: Recordings, H>(
        self,
        diagnostics: Diagnostics,
        cancelled: resonance_content::library::Cancelled<'_>,
        cache: &mut A::Cache,
        hud: impl FnOnce(&encounter::Assets, &encounter::Prepared) -> Result<H>,
    ) -> Result<Box<Ready<A, H>>> {
        let entry_seed = self.options.random_seed;
        let mut snapshot = self.snapshot.scoped(diagnostics, cancelled)?;
        let inputs = encounter::Assets::capture(
            &mut snapshot,
            &self.data,
            self.party,
            encounter::Capture::Battle(self.setup, self.common.as_deref()),
        )?;
        let (mut assets, mut prepared, selected) = inputs.prepare_named(self.options)?;
        let audio = A::capture_named(&assets.audio, &selected, &mut snapshot, cache)?;
        prepared.install_voice_clocks(&*audio);
        // The overworld has no field toon ramp to inherit.
        snapshot.read(
            resonance_content::model_preview::document::TOON_RAMP,
            resonance_content::preparation::ASSET_LIMIT,
        )?;
        assets.files = Files::from_snapshot(snapshot)?;
        let enemies = hud(&assets, &prepared)?;
        // The view retains its diagnostic and skip policy for invalid stages.
        let scenery_models = if assets.stage.validate().is_ok() {
            super::stage::Model::load(&assets.files, &assets.stage)?
        } else {
            Default::default()
        };
        let cutins = assets.cutins();
        let event_models = prepared
            .lifecycle
            .has_events()
            .then(|| event_models::State::new(&assets.files, &mut prepared))
            .transpose()?;
        // Validate the roster and settle battle entry before any GPU resources
        // are allocated or the battle snapshot is published to the asset server.
        let candidate = results::Candidate::new(
            prepared.results,
            prepared.core.actors(),
            assets.party,
            self.gameplay_random,
            self.data,
        )?;
        prepared.lifecycle.admit(candidate);
        let seed = !entry_seed;
        let effects = prepared.programs.start(
            &prepared.feedback,
            seed,
            assets.files.diagnostics().clone(),
        )?;
        let sim = Simulation::new(
            prepared.core,
            prepared.lifecycle,
            feedback::Player::new(prepared.feedback, seed),
            effects,
            event_models,
        );
        let media = Media {
            audio,
            enemies,
            graphics: Graphics {
                files: Arc::new(assets.files),
                stage: assets.stage,
                scenery_models,
                models: prepared.models,
                accessories: prepared.accessories,
                effects: prepared.effects,
                trails: prepared.trails,
            },
            ui: assets.ui,
            game_over: assets.game_over,
            unison: assets.rules.unison,
            authored_cutins: assets.authored_cutins,
            cutins,
            characters: prepared.characters,
            music: prepared.music,
            entry_seed,
        };
        Ok(Box::new(Ready {
            caller: self.caller,
            simulation: sim,
            media,
        }))
    }
}

impl encounter::Prepared {
    #[cfg(feature = "test-support")]
    pub fn install_fixture_voice_clocks(&mut self, audio: &impl Recordings) {
        self.install_voice_clocks(audio)
    }
    fn install_voice_clocks(&mut self, audio: &impl Recordings) {
        let actors = &self.feedback.actors;
        self.core
            .extend_enemy_defeat_holds(|actor| audio.duration(actors.get(actor.index())?.defeat?));
    }
}

/// Effects of one visit, observed before shake and appearance change the drawn pose.
/// The host can consume commands but cannot mutate combat or defer a later drain.
pub struct Output<'a> {
    pub frame: &'a BattleFrame,
    pub core: &'a Battle,
    pub feedback: &'a feedback::Feedback,
    pub input_kind: command::InputKind,
    pub menu_failure: Option<anyhow::Error>,
    pub commands: Vec<command::Event>,
    pub event_audio: Vec<resonance_events::AudioCommand>,
}

/// Results and playback have the same owner. A result request can fail
/// before combat advances. The mixer receives the completed cues once.
pub trait Presentation {
    fn request(
        &mut self,
        kind: lifecycle::Request,
        results: Option<&results::Results>,
    ) -> Result<()>;
    /// Lifecycle-only hosts can omit drawing and device output.
    fn play(&mut self, _: Output<'_>) -> Result<()> {
        Ok(())
    }
}

pub struct Headless;
impl Presentation for Headless {
    fn request(&mut self, _: lifecycle::Request, _: Option<&results::Results>) -> Result<()> {
        Ok(())
    }
}

#[derive(Default)]
pub struct Prediction {
    pub frame: BattleFrame,
    pub menu: Option<Box<PredictedMenu>>,
    pub event: Option<Box<super::event::Playback>>,
    pub cover: Option<resonance_battle::TransitionFrame>,
}

pub struct PredictedMenu {
    pub command: command::Frame,
    pub editor: Option<crate::menu::script::Frame>,
}

impl Simulation {
    /// HUD markers follow the combat clock even when the displayed pose is interpolated.
    pub fn effects(&self) -> &resonance_battle::Effects {
        &self.effects
    }

    /// Sample the held pose without consuming the first update's startup cues.
    pub fn opening(&mut self) -> Result<BattleFrame> {
        let mut frame = self.core.snapshot();
        self.core
            .advance_models(&mut frame, BattleClock::Held, false)?;
        self.lifecycle.apply_view(&mut frame)?;
        self.apply_event(&mut frame)?;
        Ok(frame)
    }
    fn apply_event(&mut self, frame: &mut BattleFrame) -> Result<()> {
        if let Some(event) = self.lifecycle.event() {
            self.event_models
                .as_mut()
                .context("battle event models are not prepared")?
                .apply(event, frame)?;
        }
        Ok(())
    }

    /// Deliver one visit and replace the displayed frame only after delivery succeeds.
    pub fn step(
        &mut self,
        visit: lifecycle::Input,
        current: &mut BattleFrame,
        presentation: &mut impl Presentation,
    ) -> Result<()> {
        let voices = visit.battle.voices;
        let mut frame = self.lifecycle.step(&mut self.core, visit, presentation)?;
        let clock = frame.clock;
        let paused = clock.feedback_paused();
        let settle = clock == BattleClock::Running
            && matches!(self.core.phase(), BattlePhase::Entry | BattlePhase::Combat);
        if self.lifecycle.event().is_none() {
            self.feedback
                .resolve(&mut frame, voices, |actor| self.core.record_voice(actor));
        }
        self.core.advance_models(&mut frame, clock, settle)?;
        if self.lifecycle.event().is_some() {
            self.apply_event(&mut frame)?;
        } else {
            self.feedback.resolve_model_effects(&mut frame)?;
        }
        frame.cues.extend(self.effects.advance(&frame, paused)?);
        presentation.play(Output {
            frame: &frame,
            core: &self.core,
            feedback: &self.feedback.resources,
            input_kind: self.lifecycle.commands().input_kind(),
            menu_failure: self.lifecycle.take_menu_failure(),
            commands: self.lifecycle.take_command_events(),
            event_audio: self.lifecycle.take_event_audio(),
        })?;
        frame.particles = std::mem::take(&mut current.particles);
        self.effects.write_frames(&mut frame.particles);
        if self.lifecycle.event().is_none() {
            self.feedback
                .advance(&mut frame, paused, self.effects.actor_effect_ticks());
        }
        *current = frame;
        Ok(())
    }
    /// Run the same update with isolated operations and no access to the live host.
    pub fn predict(
        &self,
        visit: lifecycle::Input,
        sources: &mut OperationFork,
    ) -> Result<Option<Prediction>> {
        if !self.lifecycle.prediction_available() {
            return Ok(None);
        }
        let mut sim = self.fork(sources);
        let mut frame = BattleFrame::default();
        sim.step(visit, &mut frame, &mut Headless)?;
        if frame.outcome.is_some()
            || sim.lifecycle.event().is_some() != self.lifecycle.event().is_some()
        {
            return Ok(None);
        }

        let lifecycle = sim.lifecycle;
        use crate::{
            battle::command::{InputKind, View},
            menu::Page,
        };
        let menu = lifecycle
            .command_page()
            .filter(|page| {
                // Equipment previews borrow the current actor's committed loadout.
                lifecycle.commands().input_kind() == InputKind::SharedMenu
                    && (!matches!(page.frame.view, View::Editor(Page::Equip))
                        || page.candidate.editor_character()
                            == self
                                .lifecycle
                                .candidate()
                                .and_then(|current| current.editor_character()))
            })
            .map(|page| {
                Box::new(PredictedMenu {
                    command: page.frame.clone(),
                    editor: page.layers().1.cloned(),
                })
            });
        Ok(Some(Prediction {
            menu,
            event: lifecycle.into_event().map(Box::new),
            cover: frame
                .scene_cover()
                .or_else(|| sim.core.transition().cloned()),
            frame,
        }))
    }
}
