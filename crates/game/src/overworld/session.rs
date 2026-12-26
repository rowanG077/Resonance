//! World scene ownership: travel, landmark services and the shared event VM.
use super::travel::is_airborne;
use super::{
    Rules, collision,
    landmarks::{Contact, Locations, Progress},
    travel::{self, Mount, Travel},
};
use crate::field::menu_sound;
use crate::menu::script::{Catalog, UiState};
use crate::menu::{Menu, Resources};
use anyhow::{Context, Result, ensure};
use resonance_content::overworld::{Landmarks, MovementParameters};
use resonance_content::prepared::Files;
use resonance_events::{EventRuntime, PersistentState, ResourceLibrary, SavedProgress};
use std::sync::Arc;
use symphonia_constants::{GlobalId, MusicBankId};
use symphonia_script::scenario::known_global_address;
use symphonia_script::{Program, Width};

/// Prepared immutable dependencies. Construction performs no runtime file reads.
#[derive(Clone)]
pub struct Assets {
    pub files: Arc<Files>,
    pub world: super::World,
    pub terrain: Arc<collision::Terrain>,
    pub rules: Arc<Rules>,
    pub movement: Arc<MovementParameters>,
    pub landmarks: Arc<Landmarks>,
    pub program: Arc<Program>,
    pub story_rules: Arc<super::scripts::Rules>,
    pub resources: Arc<ResourceLibrary>,
    pub menu_scripts: Option<Arc<Catalog>>,
    pub rheairds_item: Option<resonance_content::items::Key>,
}

#[derive(Debug, Default, Clone, Copy, PartialEq)]
pub struct Input {
    pub travel: travel::Input,
    pub menu: crate::field::FieldInput,
    pub confirm: bool,
    pub cancel: bool,
    pub skit: bool,
    pub skip_skit: bool,
    pub accelerate_dialogue: bool,
}
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Prompt {
    ChangeWorld {
        destination: super::World,
    },
    Enter {
        location: resonance_content::overworld::landmarks::Key,
        name: String,
        direction: u8,
    },
    Item {
        item: resonance_content::items::Key,
        received: bool,
    },
    Guidepost {
        name: String,
    },
}
struct PendingBattle {
    request: resonance_events::battle::Request,
    reward: Option<resonance_content::overworld::landmarks::LocationBattle>,
}

struct FieldDeparture {
    destination: Option<resonance_events::FieldTransition>,
    ticks: u8,
}

const FIELD_FADE_STEP: u8 = 8;
// Keep the world black for three updates after the rider fades out.
const FIELD_DEPARTURE_TICKS: u8 = u8::MAX.div_ceil(FIELD_FADE_STEP) + 3;

const PORTAL_DEPARTURE_SOUND: i16 = 26;

#[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Checkpoint {
    pub progress: SavedProgress,
    pub played_ticks: u64,
}

impl Checkpoint {
    pub fn state(&self) -> Result<&travel::State> {
        self.progress
            .party
            .travel
            .overworld
            .as_ref()
            .context("world checkpoint has no travel state")
    }

    pub fn restore(
        self,
        resources: &ResourceLibrary,
        prepare: impl FnOnce(super::World, &PersistentState) -> Result<Arc<Assets>>,
    ) -> Result<Session> {
        let data = resources
            .session_data
            .as_ref()
            .context("world session definitions are missing")?;
        let state = self.state()?.clone();
        let persistent = self.progress.into_state(data)?;
        let assets = prepare(state.world, &persistent)?;
        Session::construct(
            assets,
            state,
            persistent,
            crate::clock::PlayTime::resume(self.played_ticks),
            false,
            false,
        )
    }
}

pub struct Session {
    pub events: EventRuntime,
    pub travel: Travel,
    pub camera: super::camera::Camera,
    pub enemies: super::enemies::Symbols,
    pub locations: Locations,
    pub play_time: crate::clock::PlayTime,
    pub active_skit: Option<crate::skit::Playback>,
    pub menu: Option<Menu>,
    menu_caller: Option<resonance_events::menu::Request>,
    menu_memory: UiState,
    skits: crate::field::skit::Skits,
    pub(super) assets: Arc<Assets>,
    pub cinematic: Option<super::cinematic::Playback>,
    prompt: Option<Prompt>,
    discovery: Option<(resonance_content::overworld::landmarks::Key, u32)>,
    battle: Option<PendingBattle>,
    portal: Option<super::Portal>,
    portal_contact: bool,
    landing_requested: bool,
    field_departure: Option<FieldDeparture>,
}

fn menu_resources(
    resources: &ResourceLibrary,
    files: &Arc<Files>,
    scripts: &Option<Arc<Catalog>>,
) -> Result<Arc<Resources>> {
    let session = resources.session_data.clone();
    let data = resources.menu_data.clone();
    Ok(Arc::new(Resources {
        session: session.context("world party data missing")?,
        data: data.context("world menu data missing")?,
        files: files.clone(),
        scripts: scripts.clone(),
    }))
}

impl Session {
    pub fn change_language(&mut self, prepared: &super::Prepared) -> Result<()> {
        ensure!(
            self.menu.as_ref().is_none_or(Menu::can_change_language),
            "cannot change language until the menu closes or returns to the main screen"
        );
        let resources = &prepared.resources;
        let menu = menu_resources(resources, &prepared.files, &prepared.menu_scripts)?;
        self.events
            .change_language(prepared.program.clone(), resources.clone())?;
        let assets = Arc::make_mut(&mut self.assets);
        assets.files = prepared.files.clone();
        assets.resources = resources.clone();
        assets.menu_scripts = prepared.menu_scripts.clone();
        assets.program = prepared.program.clone();
        assets.story_rules = prepared.story_rules.clone();
        assets.landmarks = Arc::new(prepared.definition.landmarks.clone());
        self.locations.definitions = assets.landmarks.clone();
        self.locations.story_rules = assets.story_rules.clone();
        self.skits.change_language(resources.skits.clone());
        if let Some(active) = &mut self.menu {
            active.change_language(menu);
        }
        Ok(())
    }

    pub fn fork_for_prediction(&self, fork: &mut resonance_events::OperationFork) -> Self {
        Self {
            events: self.events.fork_for_prediction(fork),
            travel: self.travel.clone(),
            camera: self.camera.clone(),
            enemies: self.enemies.clone(),
            locations: self.locations.clone(),
            play_time: self.play_time,
            active_skit: self
                .active_skit
                .as_ref()
                .map(|s| s.fork_for_prediction(fork)),
            menu: self.menu.clone(),
            menu_caller: self
                .menu_caller
                .as_ref()
                .map(|request| request.fork_for_prediction(fork)),
            menu_memory: self.menu_memory.clone(),
            skits: self.skits.clone(),
            assets: self.assets.clone(),
            cinematic: self.cinematic.clone(),
            prompt: self.prompt.clone(),
            discovery: self.discovery.clone(),
            battle: self.battle.as_ref().map(|b| {
                let request = b.request.fork_for_prediction(fork);
                PendingBattle {
                    request,
                    reward: b.reward.clone(),
                }
            }),
            portal: self.portal,
            portal_contact: self.portal_contact,
            landing_requested: self.landing_requested,
            field_departure: self
                .field_departure
                .as_ref()
                .map(|departure| FieldDeparture {
                    destination: departure.destination.as_ref().map(|destination| {
                        resonance_events::FieldTransition {
                            operation: fork.fork(&destination.operation),
                            ..destination.clone()
                        }
                    }),
                    ticks: departure.ticks,
                }),
        }
    }
    /// Retire the previous capture after selected artwork changes in this live world.
    pub fn install_prepared_sources(&mut self, prepared: &super::Prepared) -> Result<()> {
        anyhow::ensure!(
            self.assets
                .files
                .library()
                .context("world namespace missing")?
                .same_namespace(
                    prepared
                        .files
                        .library()
                        .context("prepared world namespace missing")?
                ),
            "world sources changed namespace"
        );
        let assets = Arc::make_mut(&mut self.assets);
        assets.files = prepared.files.clone();
        assets.resources = prepared.resources.clone();
        assets.menu_scripts = prepared.menu_scripts.clone();
        Ok(())
    }

    pub fn enter(
        assets: Arc<Assets>,
        state: travel::State,
        mut persistent: PersistentState,
        play_time: crate::clock::PlayTime,
    ) -> Result<Self> {
        assets.story_rules.on_enter(
            state.world,
            &mut persistent,
            assets
                .files
                .library()
                .context("world entry namespace missing")?,
        )?;
        Self::construct(assets, state, persistent, play_time, true, false)
    }
    pub(super) fn construct(
        assets: Arc<Assets>,
        state: travel::State,
        persistent: PersistentState,
        play_time: crate::clock::PlayTime,
        resolve_floor: bool,
        cinematic: bool,
    ) -> Result<Self> {
        ensure!(state.world == assets.world, "wrong prepared world terrain");
        let data = assets
            .resources
            .session_data
            .as_ref()
            .context("world session definitions are missing")?;
        persistent
            .party
            .as_ref()
            .context("world party is missing")?
            .validate(data)?;
        let travel = Self::prepare_travel(&assets, state, resolve_floor)?;
        let locations = Locations::new(assets.landmarks.clone(), assets.story_rules.clone())?;
        let (mut world, memory) = persistent.into_world();
        world.played_ticks = play_time.total();
        world.current_field = None;
        world.input_enabled = true;
        // Entry camera commands configure the next field while world presentation
        // observes Travel's camera. No field actor needs to exist on the world.
        world.field_camera = Some(Default::default());
        let events = if cinematic {
            EventRuntime::suspended(
                assets.program.clone(),
                assets.resources.clone(),
                world,
                memory,
            )?
        } else {
            EventRuntime::with_state(
                assets.program.clone(),
                assets.resources.clone(),
                world,
                memory,
            )?
        };
        let mut session = Self {
            events,
            travel,
            camera: Default::default(),
            enemies: Default::default(),
            locations,
            skits: crate::field::skit::Skits::new(assets.resources.skits.clone()),
            active_skit: None,
            cinematic: None,
            menu: None,
            menu_caller: None,
            menu_memory: UiState::default(),
            assets,
            play_time,
            prompt: None,
            discovery: None,
            battle: None,
            portal: None,
            landing_requested: false,
            field_departure: None,
            portal_contact: false,
        };
        session.refresh_locations()?;
        if !cinematic {
            session.clear_flight_obstacles()?;
            session.travel_audio(session.travel.state().mount)?;
        }
        Ok(session)
    }
    pub(super) fn prepare_travel(
        assets: &Assets,
        mut state: travel::State,
        resolve_floor: bool,
    ) -> Result<Travel> {
        ensure!(state.world == assets.world, "wrong prepared world terrain");
        // Field exits specify a horizontal landmark position. Resolve its floor
        // before exposing the first frame or allowing a contact prompt to pause
        // movement; otherwise the player can remain buried at the supplied 0.
        if resolve_floor {
            let floor = assets
                .terrain
                .query(state.position, assets.movement.collision.radius)?
                .motion(
                    0.,
                    state.heading,
                    if state.mount == Mount::Ship {
                        collision::Mode::Ship
                    } else {
                        collision::Mode::Ground
                    },
                )?;
            state.position = state.position.translated([0., 0., floor.delta[2]])?;
            if !is_airborne(state.mount) {
                state.altitude = state.position.map()[2];
            }
        }
        Travel::new(state, assets.movement.clone())
    }
    /// Reuse normal field-exit placement when a saved room no longer exists.
    /// Before the first world visit, use the starting village's perimeter.
    pub fn recover_field(
        field: crate::field::FieldCheckpoint,
        prepared: &super::Prepared,
    ) -> Result<Self> {
        let data = prepared
            .resources
            .session_data
            .as_ref()
            .context("missing world definitions")?;
        let (world, target) = match &field.progress.party.travel.overworld {
            Some(state) => (state.world, resonance_events::WorldTarget::Resume),
            None => {
                let library = prepared.resources.namespace().map_err(anyhow::Error::msg)?;
                let key = library.native_key::<resonance_content::overworld::Landmark>(
                    symphonia_constants::WorldLocationId::Iselia.into(),
                )?;
                let world = library
                    .catalogue::<resonance_content::overworld::Landmark>()?
                    .get(&key)?
                    .world;
                // Direction 2 places the party on the positive map-Z side of Iselia.
                const ISELIA_EXIT_DIRECTION: i16 = 2;
                (
                    world,
                    resonance_events::WorldTarget::Landmark {
                        key,
                        direction: ISELIA_EXIT_DIRECTION,
                    },
                )
            }
        };
        let persistent = field.progress.into_state(data)?;
        Self::return_to_target(
            prepared.assets(world, &persistent)?,
            &target,
            persistent,
            crate::clock::PlayTime::resume(field.played_ticks),
        )
    }

    /// The field owner keeps its live VM until this prepared return succeeds.
    pub fn return_from_field(
        assets: Arc<Assets>,
        request: &resonance_events::WorldTransition,
        persistent: PersistentState,
        play_time: crate::clock::PlayTime,
    ) -> Result<Self> {
        Self::return_to_target(assets, &request.target, persistent, play_time)
    }

    fn return_to_target(
        assets: Arc<Assets>,
        target: &resonance_events::WorldTarget,
        mut persistent: PersistentState,
        play_time: crate::clock::PlayTime,
    ) -> Result<Self> {
        let mut locations = Locations::new(assets.landmarks.clone(), assets.story_rules.clone())?;
        let party = persistent
            .party
            .as_ref()
            .context("world return party is missing")?;
        locations.refresh(&Progress::new(
            &persistent.memory,
            party,
            &persistent.event_flags,
            &persistent.script_state,
            assets.resources.namespace().map_err(anyhow::Error::msg)?,
        ))?;
        let mut state = match target {
            resonance_events::WorldTarget::Resume => party
                .travel
                .overworld
                .clone()
                .context("world resume has no saved location")?,
            resonance_events::WorldTarget::Landmark { key, direction } => super::entry::resolve(
                &locations,
                &assets.movement,
                party.travel.overworld.as_ref(),
                key,
                *direction,
            )?,
            resonance_events::WorldTarget::Cinematic { .. } => {
                anyhow::bail!("cinematic requires selected preparation")
            }
        };
        state.position = locations.push_out(state.world, state.position, state.mount)?;
        // Script global 4 selects the base world/music bank. Preserve the late
        // Tethe'alla bank when returning from a field.
        let bank = if state.world == super::World::Sylvarant {
            MusicBankId::Sylvarant
        } else if resonance_events::script_global(
            &persistent.memory,
            GlobalId::WorldMusicBank.into(),
        )? == i32::from(MusicBankId::TetheAllaLate)
        {
            MusicBankId::TetheAllaLate
        } else {
            MusicBankId::TetheAlla
        };
        persistent.memory.write(
            known_global_address(GlobalId::WorldMusicBank),
            Width::S32,
            bank.into(),
        )?;
        Self::enter(assets, state, persistent, play_time)
    }
    pub fn prompt(&self) -> Option<&Prompt> {
        self.prompt.as_ref()
    }
    /// Keep the discovered chest visible while its one-shot opening is shown.
    pub fn discovery(&self) -> Option<(&resonance_content::overworld::landmarks::Key, u32)> {
        self.discovery.as_ref().map(|(key, tick)| (key, *tick))
    }
    /// Advance only the view, also used by stationary renderer observations.
    pub fn update_camera(&mut self) -> Result<()> {
        let state = self.travel.state();
        let bound = self
            .locations
            .camera_angle_bound(state.world, state.position, state.mount);
        self.camera.step(&self.travel, &self.assets.terrain, bound)
    }
    pub fn battle_request(&self) -> Option<&resonance_events::battle::Request> {
        self.battle.as_ref().map(|battle| &battle.request)
    }
    /// Ground placement for cosmetic travel effects.
    pub fn ground_surface(&self, position: super::Position) -> Result<Option<collision::Surface>> {
        Ok(self
            .assets
            .terrain
            .query(position, self.assets.movement.collision.radius)?
            .surface(collision::Mode::Ground))
    }
    /// The contacting symbol selects the region/formation variant while the
    /// player's floor selects terrain. Flying and sailing suppress encounters.
    pub fn encounter_symbol(&mut self, position: super::Position, variant: u8) -> Result<bool> {
        ensure!(variant < 2, "invalid world enemy variant");
        if !self.player_has_control()
            || !matches!(self.travel.state().mount, Mount::Foot | Mount::Noishe)
        {
            return Ok(false);
        }
        let Some(encounter) = self.assets.rules.lookup(
            self.travel.state().world,
            position,
            self.travel.surface(),
            variant,
            self.events
                .memory()
                .read(known_global_address(GlobalId::Story), Width::S32)?,
        ) else {
            return Ok(false);
        };
        let mut additional = Vec::new();
        if self
            .events
            .world
            .party
            .as_ref()
            .unwrap()
            .settings
            .preferences
            .combined_battles
        {
            for (position, variant) in
                self.enemies
                    .neighbors(self.travel.state().position, position, variant)
            {
                if let Some(neighbor) = self.assets.rules.lookup(
                    self.travel.state().world,
                    position,
                    self.travel.surface(),
                    variant,
                    self.events
                        .memory()
                        .read(known_global_address(GlobalId::Story), Width::S32)?,
                ) {
                    additional.push(resonance_events::battle::Encounter::Pool(neighbor.group));
                }
            }
        }
        self.begin_battle(
            resonance_events::battle::Encounter::Pool(encounter.group),
            encounter.arena,
            None,
        )?;
        let request = &mut self.battle.as_mut().unwrap().request;
        request.additional_encounters = additional;
        self.events.world.battle_request = Some(request.clone());
        Ok(true)
    }
    fn begin_battle(
        &mut self,
        encounter: resonance_events::battle::Encounter,
        arena: resonance_content::battle_stage::document::Key,
        reward: Option<resonance_content::overworld::landmarks::LocationBattle>,
    ) -> Result<()> {
        ensure!(self.battle.is_none(), "nested world encounter");
        let state = self.travel.checkpoint()?;
        let request = self
            .events
            .world
            .request_battle(resonance_events::battle::Setup {
                encounter,
                arena,
                defeat: resonance_events::battle::DefeatPolicy::GameOver,
                music: None,
                route: [0; 5],
            })
            .map_err(anyhow::Error::msg)?;
        self.events.world.party.as_mut().unwrap().travel.overworld = Some(state);
        self.battle = Some(PendingBattle { request, reward });
        Ok(())
    }
    fn poll_battle(&mut self) -> Result<()> {
        let battle = self.battle.as_ref().context("missing world encounter")?;
        let Some(outcome) = battle.request.result().map_err(anyhow::Error::msg)? else {
            return Ok(());
        };
        if outcome == resonance_events::battle::Outcome::Victory
            && let Some(reward) = &battle.reward
        {
            if let Some(item) = &reward.reward {
                let data = self
                    .assets
                    .resources
                    .session_data
                    .as_ref()
                    .context("world session definitions are missing")?;
                let received = self
                    .events
                    .world
                    .party
                    .as_mut()
                    .context("world party is missing")?
                    .change_item(data, item, 1)
                    .map_err(anyhow::Error::msg)?;
                self.prompt = Some(Prompt::Item {
                    item: item.clone(),
                    received,
                });
            }
            self.events.world.event_flags.extend(&reward.flags);
        }
        if self
            .events
            .world
            .battle_request
            .as_ref()
            .is_some_and(|request| request.id() == battle.request.id())
        {
            self.events.world.battle_request = None;
        }
        self.battle = None;
        self.enemies = Default::default();
        self.refresh_locations()?;
        self.travel_audio(self.travel.state().mount)
    }
    pub fn world_destination(&self) -> Option<super::World> {
        self.portal.as_ref().and_then(super::Portal::destination)
    }
    pub fn portal(&self) -> Option<&super::Portal> {
        self.portal.as_ref()
    }
    /// Prepare a portal arrival without consuming the current scene. The owner
    /// retires it only after the destination's terrain and presentation succeed.
    pub fn change_world(&self, assets: Arc<Assets>) -> Result<Self> {
        let destination = self
            .world_destination()
            .context("no world portal request")?;
        ensure!(
            assets.world == destination,
            "wrong portal destination terrain"
        );
        let portal = self.locations.definitions.worlds[destination.index()]
            .iter()
            .find(|location| location.portal_to.is_some())
            .context("missing destination world portal")?;
        let mut state = self.travel.checkpoint()?;
        state.world = destination;
        state.position = super::Position::from_map([portal.position[0], portal.position[1], 0.])?;
        state.heading = std::f32::consts::PI;
        state.camera_yaw = 0.;
        let ground = assets
            .terrain
            .query(state.position, assets.movement.collision.radius)?
            .flight_floor();
        state.position =
            super::Position::from_map([portal.position[0], portal.position[1], ground])?;
        state.altitude = ground + assets.movement.flight_clearance;
        let mut persistent = self.events.persistent_state()?;
        persistent.memory.write(
            known_global_address(GlobalId::WorldMusicBank),
            Width::S32,
            i32::from(destination),
        )?;
        persistent
            .party
            .as_mut()
            .context("world party is missing")?
            .travel
            .overworld = Some(state.clone());
        let mut session = Self::enter(assets, state, persistent, self.play_time)?;
        session.portal_contact = true;
        session.portal = Some(super::Portal::Arrival { ticks: 0 });
        Ok(session)
    }
    pub fn field_departure_fade(&self) -> Option<u8> {
        self.field_departure
            .as_ref()
            .map(|departure| departure.ticks.saturating_mul(FIELD_FADE_STEP))
    }

    pub fn player_has_control(&self) -> bool {
        self.cinematic.is_none()
            && self.menu.is_none()
            && self.events.world.menu_request.is_none()
            && self.prompt.is_none()
            && self.active_skit.is_none()
            && self.battle.is_none()
            && self.portal.is_none()
            && self.field_departure.is_none()
            && self.events.world.skit_request.is_none()
            && self.events.world.field_transition.is_none()
            && self.events.world.world_transition.is_none()
            && self.events.player_has_control()
            && self.travel.player_has_control()
    }
    pub fn ship_action(&self) -> Option<travel::ShipAction> {
        if !self.player_has_control() {
            return None;
        }
        let party = self.events.world.party.as_ref()?;
        self.travel
            .ship_action(
                &travel::Context {
                    event_flags: &self.events.world.event_flags,
                    rheairds_owned: self
                        .assets
                        .rheairds_item
                        .as_ref()
                        .is_some_and(|item| party.items.get(item).copied().unwrap_or(0) > 0),
                    landing_clear: true,
                },
                &self.assets.rules,
            )
            .map(|(action, _)| action)
    }

    pub fn checkpoint(&self) -> Result<Checkpoint> {
        ensure!(
            self.player_has_control(),
            "cannot save while a world service owns control"
        );
        self.menu_checkpoint()
    }

    // A landmark task can edit the party while it owns control. Its menu
    // receives the current position but cannot save a suspended event.
    fn menu_checkpoint(&self) -> Result<Checkpoint> {
        let state = self.travel.checkpoint()?;
        let mut progress = self.events.save_progress()?;
        progress.party.travel.overworld = Some(state);
        Ok(Checkpoint {
            progress,
            played_ticks: self.play_time.total(),
        })
    }
    pub fn set_menu_memory(&mut self, memory: UiState) {
        if self.menu.is_none() {
            self.menu_memory = memory;
        }
    }

    pub fn menu_memory(&self) -> &UiState {
        &self.menu_memory
    }

    fn new_menu(&self, checkpoint: Checkpoint, can_save: bool) -> Result<Menu> {
        let assets = &self.assets;
        let resources = menu_resources(&assets.resources, &assets.files, &assets.menu_scripts)?;
        let mut menu = Menu::new(
            crate::menu::Page::Main,
            Some(crate::Checkpoint::World(checkpoint)),
            can_save,
        );
        menu.resources = Some(resources);
        menu.ui = self.menu_memory.clone();
        menu.set_play_time(self.play_time);
        menu.begin_opening();
        Ok(menu)
    }

    fn open_menu(&mut self) -> Result<()> {
        let (menu, cue) = self
            .new_menu(self.checkpoint()?, true)?
            .prime_player_menu()?;
        if let Some(menu) = menu {
            self.show_menu(menu);
            self.events.world.input_enabled = false;
        }
        menu_sound(&mut self.events, Some(cue))
    }

    fn event_menu(&self, target: &resonance_events::menu::Target) -> Result<Menu> {
        use resonance_events::menu::Target;
        ensure!(self.menu.is_none(), "nested world menu");
        ensure!(
            matches!(target, Target::Script { .. } | Target::Main),
            "menu service {target:?} is unavailable on the world map"
        );
        let mut menu = self.new_menu(self.menu_checkpoint()?, false)?;
        menu.prepare_event(target)?;
        Ok(menu)
    }

    fn show_menu(&mut self, menu: Menu) {
        self.menu = Some(menu);
        self.events
            .world
            .audio_commands
            .push(resonance_events::AudioCommand::StopSound(15));
    }

    fn step_menu(&mut self, input: crate::field::FieldInput) -> Result<()> {
        let menu = self.menu.as_mut().unwrap();
        menu.set_play_time(self.play_time);
        let cue = menu.step_with_caller(input, self.menu_caller.as_ref())?;
        self.menu_memory = menu.ui.retained();
        if let Some((party, random)) = menu.take_party_changes() {
            self.events.world.party = Some(party);
            self.events.world.gameplay_random = random;
        }
        if menu.closed {
            let menu = self.menu.take().unwrap();
            self.events.finish_script_scene()?;
            self.travel_audio(self.travel.state().mount)?;
            if let Some(request) = &self.menu_caller {
                menu.finish_caller(&mut self.events, request)?;
                self.menu_caller = None;
            } else {
                self.events.world.input_enabled = true;
            }
        }
        menu_sound(&mut self.events, cue)
    }

    /// Destination preparation receives a copy. It can fail without retiring the
    /// source VM, consuming its operation, or losing the saved world position.
    pub fn field_entry(&self) -> Result<crate::field::FieldEntry> {
        let request = self
            .events
            .world
            .field_transition
            .as_ref()
            .context("world has no field destination")?;
        let mut persistent = self.events.persistent_state()?;
        if self.cinematic.is_none() {
            // The rider is on foot when the blackout interrupts the dismount animation.
            let mut return_state = if self.field_departure.is_some() {
                self.travel.state().clone()
            } else {
                self.travel.checkpoint()?
            };
            if self.field_departure.is_some() || is_airborne(return_state.mount) {
                return_state.mount = Mount::Foot;
                return_state.altitude = return_state.position.map()[2];
            }
            persistent
                .party
                .as_mut()
                .context("world party is missing")?
                .travel
                .overworld = Some(return_state);
        }
        Ok(crate::field::FieldEntry {
            persistent,
            play_time: self.play_time,
            data: self.assets.resources.session_data.clone(),
            menu_data: self.assets.resources.menu_data.clone(),
            skits: self.assets.resources.skits.clone(),
            text: self.assets.resources.text.clone(),
            available_fields: self.assets.resources.fields.clone(),
            position: request.position,
            heading: request.heading,
            // The overworld VM has no field actor (its controlled ID is zero).
            // Rebind the next-field follow camera to that field's party leader.
            camera: request
                .camera
                .clone()
                .map(crate::field::CameraEntry::Entrance),
            ..Default::default()
        })
    }
    pub fn step(&mut self, input: Input) -> Result<Vec<travel::Cue>> {
        input.travel.validate()?;
        if self
            .events
            .world
            .skit_request
            .as_ref()
            .is_some_and(|request| !request.operation.is_pending())
        {
            self.events.world.skit_request = None;
        }
        if self.pending_skit().is_some() {
            return Ok(Vec::new());
        }
        if self.events.world.screen_request.is_some() {
            return Ok(Vec::new());
        }
        if self.battle.is_some() {
            self.poll_battle()?;
            return Ok(Vec::new());
        }
        if self.events.world.field_transition.is_some()
            || self.events.world.world_transition.is_some()
            || self.world_destination().is_some()
        {
            return Ok(Vec::new());
        }
        self.play_time.advance();
        self.events.world.played_ticks = self.play_time.total();
        if let Some(departure) = &mut self.field_departure {
            self.events.world.tick = self
                .events
                .world
                .tick
                .checked_add(1)
                .context("clock overflow")?;
            departure.ticks += 1;
            if departure.ticks == FIELD_DEPARTURE_TICKS {
                self.events.world.field_transition = departure.destination.take();
            }
            // Sample the entrance surface once. The rider stays on that spot
            // until the dismount ends and ordinary ground correction resumes.
            let cues = if departure.ticks > 1 && !self.travel.player_has_control() {
                let mut cues = Vec::new();
                self.travel.step_mount_transition(&mut cues);
                cues
            } else {
                self.step_travel(travel::Input::default())?
            };
            self.update_camera()?;
            return Ok(cues);
        }
        if let Some(portal) = &mut self.portal {
            if portal.step() {
                self.portal = None;
            }
            self.events.step()?;
            self.update_camera()?;
            return Ok(Vec::new());
        }
        if self.cinematic.is_some() {
            self.step_cinematic()?;
            return Ok(Vec::new());
        }
        if let Some(request) = self.events.world.menu_request.take() {
            if request.operation.is_pending() {
                let menu = self
                    .event_menu(&request.target)
                    .inspect_err(|_| self.events.cancel_screen(&request.operation))?;
                self.show_menu(menu);
                self.menu_caller = Some(request);
            } else {
                self.events.cancel_screen(&request.operation);
            }
            return Ok(Vec::new());
        }
        if self.menu.is_some() {
            self.step_menu(input.menu).inspect_err(|_| {
                if let Some(request) = self.menu_caller.take() {
                    self.events.cancel_screen(&request.operation);
                    self.menu = None;
                }
            })?;
            return Ok(Vec::new());
        }
        if input.menu.pressed(resonance_events::input::Button::Menu) && self.player_has_control() {
            self.open_menu()?;
            return Ok(Vec::new());
        }
        if let Some(skit) = &mut self.active_skit {
            if skit.step(
                &mut self.events,
                crate::skit::Input {
                    confirm: input.confirm,
                    cancel: input.cancel,
                    direction: if input.travel.stick[1] > 0.5 {
                        -1
                    } else if input.travel.stick[1] < -0.5 {
                        1
                    } else {
                        0
                    },
                    accelerate: input.accelerate_dialogue,
                    skip_dialogue: false,
                    skip: input.skip_skit,
                },
            )? {
                self.active_skit = None;
                self.skits.reset();
                self.refresh_locations()?;
            }
            return Ok(Vec::new());
        }
        let state = self.travel.state();
        let area = self.assets.rules.area(state.world, state.position);
        let terrain = self
            .assets
            .rules
            .terrain(state.world, self.travel.surface());
        self.skits.step(
            &self.events,
            None,
            self.player_has_control(),
            Some((area, terrain)),
        )?;
        if input.skit && self.player_has_control() && self.skits.open(&mut self.events.world)? {
            return Ok(Vec::new());
        }
        self.refresh_locations()?;
        let mut cues = Vec::new();
        if let Some(prompt) = self.prompt.clone() {
            self.travel.stop();
            if input.confirm || input.cancel {
                self.prompt = None;
                self.discovery = None;
                if input.confirm {
                    match prompt {
                        Prompt::Enter {
                            location,
                            direction,
                            ..
                        } => {
                            self.start_event(Contact {
                                key: location.clone(),
                                direction,
                                blocked: false,
                            })?;
                            let landmark = self.locations.definition(&location).unwrap();
                            // A floating destination keeps the party on its Rheairds.
                            self.landing_requested = self.travel.state().mount == Mount::Rheairds
                                && landmark
                                    .entry_override(i16::from(direction))
                                    .and_then(|entry| entry.mount)
                                    != Some(Mount::Rheairds);
                        }
                        Prompt::ChangeWorld { destination } => {
                            self.portal = Some(super::Portal::Departure {
                                destination,
                                ticks: 0,
                            });
                            menu_sound(
                                &mut self.events,
                                Some(resonance_content::field_audio::ServiceCue::Confirm as i16),
                            )?;
                            self.events.world.audio_commands.push(
                                resonance_events::AudioCommand::Sound {
                                    id: PORTAL_DEPARTURE_SOUND,
                                    pan: 64,
                                    volume: 127,
                                    slot: None,
                                },
                            );
                        }
                        _ => {}
                    }
                }
            }
        } else if self.events.player_has_control() {
            let state = self.travel.state();
            let previous = state.position;
            // Landing uses the ordinary ground landmark check before requesting
            // descent. Long-range mode still suppresses field-point discoveries.
            let landing = if input.travel.vehicle
                && state.mount == Mount::Rheairds
                && self.travel.player_has_control()
            {
                self.locations
                    .contact(state.world, state.position, Mount::Noishe, state.altitude)
            } else {
                None
            };
            if let Some(contact) = landing {
                self.contact(contact, false)?;
            } else {
                cues = self.step_travel(input.travel)?;
                let travel_has_control = self.travel.player_has_control();
                // A forced Noishe dismount carries one selected ground motion
                // before taking control. It still needs landmark rejection so
                // the player cannot stop inside an entrance during the clip.
                let carried_dismount = self.travel.state().position != previous
                    && cues.contains(&travel::Cue::Started {
                        from: Mount::Noishe,
                        to: Mount::Foot,
                    });
                if travel_has_control || carried_dismount {
                    let state = self.travel.state();
                    if let Some(contact) = self.locations.contact(
                        state.world,
                        state.position,
                        state.mount,
                        state.altitude,
                    ) {
                        let airborne = is_airborne(state.mount);
                        if airborne && self.locations.definition(&contact.key).is_some_and(|location| matches!(location.airborne, Some(resonance_content::overworld::landmarks::AirborneContact::Always))) {
                            let landmark = self.locations.definition(&contact.key).unwrap();
                            let center = super::Position::from_map([
                                landmark.position[0],
                                landmark.position[1],
                                0.,
                            ])?;
                            let [dx, dz] = center.displacement_to(state.position);
                            cues.push(travel::Cue::Barrier {
                                position: super::Position::from_map([
                                    previous.map()[0],
                                    previous.map()[1],
                                    state.altitude,
                                ])?,
                                heading: dx.atan2(-dz),
                            });
                        }
                        self.travel.reject_displacement(previous);
                        if travel_has_control {
                            self.contact(contact, airborne)?;
                        }
                    }
                    if self.player_has_control()
                        && let Some((position, variant)) =
                            self.enemies.contact(self.travel.state().position)
                    {
                        self.travel.reject_displacement(previous);
                        self.encounter_symbol(position, variant)?;
                    }
                }
            }
        }
        self.step_enemies()?;
        self.portal_prompt()?;
        self.clear_flight_obstacles()?;
        self.update_camera()?;
        for cue in &cues {
            match *cue {
                travel::Cue::Started {
                    to: Mount::Rheairds | Mount::Ship,
                    ..
                } => self.travel_audio(self.travel.state().mount)?,
                travel::Cue::Finished(Mount::Foot) => self.travel_audio(Mount::Foot)?,
                travel::Cue::Denied => {
                    self.events
                        .world
                        .audio_commands
                        .push(resonance_events::AudioCommand::Sound {
                            id: resonance_content::field_audio::ServiceCue::Error as i16,
                            pan: 64,
                            volume: 127,
                            slot: None,
                        })
                }
                _ => {}
            }
        }
        if matches!(self.travel.displayed_mount(), Mount::Ship | Mount::Rheairds) {
            self.events
                .world
                .audio_commands
                .push(resonance_events::AudioCommand::SoundVolume {
                    slot: 15,
                    volume: 64 + (63. * self.travel.speed_fraction()) as u8,
                });
        }
        if self.battle.is_none() {
            self.events.step()?;
            if self.events.world.field_transition.is_some()
                && self.travel.dismount_at_field(
                    self.landing_requested,
                    &self.assets.terrain,
                    &mut cues,
                )?
            {
                self.field_departure = Some(FieldDeparture {
                    destination: self.events.world.field_transition.take(),
                    ticks: 0,
                });
            }
            if self.events.player_has_control() {
                // A landmark's story condition can return without entering a field.
                self.landing_requested = false;
            }
        }
        Ok(cues)
    }
    fn step_travel(&mut self, input: travel::Input) -> Result<Vec<travel::Cue>> {
        let party = self
            .events
            .world
            .party
            .as_ref()
            .context("world party is missing")?;
        let context = travel::Context {
            event_flags: &self.events.world.event_flags,
            rheairds_owned: self
                .assets
                .rheairds_item
                .as_ref()
                .is_some_and(|item| party.items.get(item).copied().unwrap_or(0) > 0),
            landing_clear: true,
        };
        self.travel
            .step(input, &context, &self.assets.terrain, &self.assets.rules)
    }
    fn step_enemies(&mut self) -> Result<()> {
        let state = self.travel.state();
        if !matches!(state.mount, Mount::Foot | Mount::Noishe) {
            self.enemies.clear();
            return Ok(());
        }
        if !self.player_has_control() {
            return Ok(());
        }
        let rate = self
            .events
            .world
            .party
            .as_mut()
            .unwrap()
            .encounter_modifier
            .as_ref()
            .map_or(0, |m| m.rate);
        self.enemies.step(
            super::enemies::Context {
                world: state.world,
                position: state.position,
                mount: state.mount,
                speed: self.travel.speed(),
                modifier: rate,
                terrain: &self.assets.terrain,
                locations: &self.locations,
                parameters: &self.assets.movement,
            },
            &mut self.events.world.random_state,
        )?;
        if self.travel.speed() != 0. {
            self.events
                .world
                .party
                .as_mut()
                .unwrap()
                .step_encounter_modifier(self.events.world.tick);
        }
        if let Some((position, variant)) = self.enemies.contact(self.travel.state().position) {
            self.encounter_symbol(position, variant)?;
        }
        Ok(())
    }
    fn portal_prompt(&mut self) -> Result<()> {
        let state = self.travel.state();
        if state.mount != Mount::Rheairds {
            return Ok(());
        }
        let Some(portal) = self.locations.definitions.worlds[state.world.index()]
            .iter()
            .find(|location| location.portal_to.is_some())
        else {
            return Ok(());
        };
        if self
            .locations
            .appearance(&portal.key)
            .is_none_or(|appearance| {
                appearance.marker == resonance_content::overworld::Marker::None
            })
        {
            return Ok(());
        }
        let destination = portal.portal_to.context("portal destination missing")?;
        let target = super::Position::from_map([
            portal.position[0],
            portal.position[1],
            state.position.map()[2],
        ])?;
        let delta = state.position.displacement_to(target);
        let distance = delta[0].hypot(delta[1]);
        // Gate contact latches at 250 and rearms beyond 300, preventing a
        // dismissed prompt or an arrival from immediately opening it again.
        if distance > 300. {
            self.portal_contact = false;
        }
        if distance <= 250. && !self.portal_contact && self.player_has_control() {
            self.portal_contact = true;
            self.prompt = Some(Prompt::ChangeWorld { destination });
        }
        Ok(())
    }
    fn travel_audio(&mut self, mount: Mount) -> Result<()> {
        use resonance_events::AudioCommand;
        let bank = self
            .events
            .memory()
            .read(known_global_address(GlobalId::WorldMusicBank), Width::S32)?;
        let music = self
            .assets
            .story_rules
            .music(mount, bank, &self.assets.resources)?;
        self.events.world.audio_commands.push(AudioCommand::Named(
            resonance_events::NamedAudioCommand::Music {
                music,
                mode: resonance_events::MusicMode::Background,
            },
        ));
        self.events
            .world
            .audio_commands
            .push(AudioCommand::StopSound(15));
        let sound = match mount {
            Mount::Ship => Some(25),
            Mount::Rheairds => Some(24),
            _ => None,
        };
        if let Some(id) = sound {
            self.events
                .world
                .audio_commands
                .push(AudioCommand::RepeatSound {
                    id,
                    pan: 64,
                    volume: 64,
                    slot: 15,
                });
        }
        Ok(())
    }

    pub fn skit_prompt(&self) -> Option<crate::field::SkitPrompt<'_>> {
        let mut prompt = self.skits.prompt()?;
        prompt.title_visible = self
            .events
            .world
            .party
            .as_ref()
            .is_none_or(|p| p.settings.preferences.skit_notifications);
        Some(prompt)
    }
    pub fn pending_skit(&self) -> Option<&resonance_events::skit::Request> {
        self.events
            .world
            .skit_request
            .as_ref()
            .filter(|request| request.operation.is_pending())
    }
    pub fn activate_skit(&mut self, prepared: crate::skit::Prepared) -> Result<()> {
        ensure!(self.active_skit.is_none(), "another skit is active");
        self.active_skit = Some(crate::skit::Playback::start_pending(
            &prepared,
            &mut self.events,
        )?);
        Ok(())
    }
    fn clear_flight_obstacles(&mut self) -> Result<()> {
        let state = self.travel.state();
        if is_airborne(state.mount) {
            let floor = self.locations.flight_floor(
                state.world,
                state.position,
                self.assets.movement.flight_zones.get(state.world),
            )?;
            self.travel.clear_flight_obstacle(floor)?;
        }
        Ok(())
    }
    fn refresh_locations(&mut self) -> Result<()> {
        let party = self
            .events
            .world
            .party
            .as_ref()
            .context("world party is missing")?;
        self.locations.refresh(&Progress::new(
            self.events.memory(),
            party,
            &self.events.world.event_flags,
            &self.events.world.script_state,
            self.assets
                .resources
                .namespace()
                .map_err(anyhow::Error::msg)?,
        ))?;
        Ok(())
    }
    fn contact(&mut self, contact: Contact, airborne: bool) -> Result<()> {
        self.travel.stop();
        if !airborne {
            if contact.blocked {
                return Ok(());
            }
            if let Some(item) = self.locations.reward(&contact.key) {
                let party = self
                    .events
                    .world
                    .party
                    .as_mut()
                    .context("world party is missing")?;
                let data = self
                    .assets
                    .resources
                    .session_data
                    .as_ref()
                    .context("world session definitions are missing")?;
                let received = party
                    .change_item(data, item, 1)
                    .map_err(anyhow::Error::msg)?;
                if received {
                    party.travel.visited_locations.insert(contact.key.clone());
                    self.discovery = Some((contact.key.clone(), self.events.tick()));
                }
                self.prompt = Some(Prompt::Item {
                    item: item.clone(),
                    received,
                });
                self.refresh_locations()?;
                return Ok(());
            }
            if let Some(battle) = self
                .locations
                .definition(&contact.key)
                .and_then(|location| location.battle.clone())
            {
                self.begin_battle(
                    resonance_events::battle::Encounter::Formation(battle.formation.clone()),
                    battle.arena.clone(),
                    Some(battle),
                )?;
                self.events
                    .world
                    .party
                    .as_mut()
                    .context("world party is missing")?
                    .travel
                    .visited_locations
                    .insert(contact.key);
                return Ok(());
            }
            if let Some(post) = self.locations.guidepost(&contact.key)
                && !self
                    .events
                    .world
                    .event_flags
                    .contains(&post.discovery_flag.get())
            {
                self.events.world.event_flags.extend(post.flags());
                self.prompt = Some(Prompt::Guidepost {
                    name: post.name.clone(),
                });
                self.refresh_locations()?;
                return Ok(());
            }
        }
        let definition = self
            .locations
            .definition(&contact.key)
            .context("unknown contacted landmark")?;
        if definition.automatic {
            self.start_event(contact)?;
        } else if !airborne {
            self.prompt = Some(Prompt::Enter {
                location: contact.key,
                name: definition.name.clone(),
                direction: contact.direction,
            });
        }
        Ok(())
    }
    fn start_event(&mut self, contact: Contact) -> Result<()> {
        ensure!(
            self.events
                .enter_landmark(&contact.key, contact.direction)?,
            "world landmark event is unavailable"
        );
        if self.assets.story_rules.records_visit(
            &contact.key,
            self.assets
                .resources
                .namespace()
                .map_err(anyhow::Error::msg)?,
        )? {
            self.events
                .world
                .party
                .as_mut()
                .context("world party is missing")?
                .travel
                .visited_locations
                .insert(contact.key);
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests;
