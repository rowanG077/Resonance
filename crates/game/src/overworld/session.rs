//! World scene ownership: travel, landmark services and the shared event VM.
use super::{
    Portal, Position, World, collision,
    landmarks::{Contact, Locations, Progress, center},
    travel::{self, Cue, Mount, State, Travel, is_airborne},
};
use crate::prelude::*;
use crate::{
    clock::PlayTime,
    field::{FieldEntry, menu_sound, play_sound, service, stick_axis},
    menu::Menu,
};
use resonance_content::{
    field_audio::ServiceCue,
    items,
    overworld::{
        Landmark, Marker,
        landmarks::{AirborneContact, Key as LandmarkKey, LocationBattle},
    },
};
use resonance_events::{
    AudioCommand, MusicMode, NamedAudioCommand, PersistentState, SavedProgress, WorldTarget,
    battle, script_global,
};
use symphonia_constants::{GlobalId, MusicBankId};
use symphonia_script::Width;
use symphonia_script::scenario::known_global_address;

impl super::Prepared {
    pub(crate) fn travel_audio(&self, events: &mut EventRuntime, mount: Mount) -> Result<()> {
        let bank = script_global(events.memory(), GlobalId::WorldMusicBank.into())?;
        let music = self.story_rules.music(mount, bank, &self.resources)?;
        let audio = &mut events.world.audio_commands;
        audio.push(AudioCommand::Named(NamedAudioCommand::Music {
            music,
            mode: MusicMode::Background,
        }));
        audio.push(AudioCommand::StopSound(15));
        let sound = match mount {
            Mount::Ship => Some(25),
            Mount::Rheairds => Some(24),
            _ => None,
        };
        if let Some(id) = sound {
            audio.push(AudioCommand::RepeatSound {
                id,
                pan: 64,
                volume: 64,
                slot: 15,
            });
        }
        Ok(())
    }

    fn progress<'a>(&'a self, events: &'a EventRuntime) -> Result<Progress<'a>> {
        Progress::new(events.memory(), &events.world, self.namespace())
    }

    fn travel_context<'a>(&self, world: &'a GameWorld) -> Option<travel::Context<'a>> {
        let party = world.party.as_ref()?;
        Some(travel::Context {
            event_flags: &world.event_flags,
            rheairds_owned: self
                .rheairds_item
                .as_ref()
                .is_some_and(|item| party.items.get(item).copied().unwrap_or(0) > 0),
            landing_clear: true,
        })
    }
}

fn party_mut(party: &mut Option<Party>) -> Result<&mut Party> {
    party.as_mut().context("world party is missing")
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
        destination: World,
    },
    Enter {
        location: LandmarkKey,
        name: String,
        direction: u8,
    },
    Item {
        item: items::Key,
        received: bool,
    },
    Guidepost {
        name: String,
    },
}
resonance_events::scene_state! {
struct PendingBattle {
    operation: resonance_events::Operation = operation => fork,
    reward: Option<LocationBattle> = reward => clone,
}
fn new(operation: resonance_events::Operation, reward: Option<LocationBattle>) -> Self;
}

resonance_events::scene_state! {
struct FieldDeparture {
    destination: Option<resonance_events::FieldTransition> => fork,
    ticks: u8 => copy,
}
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
    pub fn state(&self) -> Result<&State> {
        self.progress
            .party
            .travel
            .overworld
            .as_ref()
            .context("world checkpoint has no travel state")
    }

    pub fn restore(self, package: &super::Prepared) -> Result<Session> {
        self.restore_at(package, None)
    }

    pub fn restore_at(
        self,
        package: &super::Prepared,
        calendar_time: Option<i64>,
    ) -> Result<Session> {
        let state = self.state()?.clone();
        let mut persistent = self.progress.into_state(&package.menu.session)?;
        persistent.calendar_time = calendar_time;
        package.arrive(
            state,
            persistent,
            PlayTime::resume(self.played_ticks),
            Arrival::Restore,
        )
    }
}

pub(super) enum Arrival {
    Enter,
    Portal,
    Return,
    Restore,
    Cinematic,
}

resonance_events::scene_state! {
pub struct Session {
    pub live: crate::Live = crate::Live::new(events, play_time) => fork,
    pub travel: Travel = travel => clone,
    pub camera: super::camera::Camera => clone,
    pub enemies: super::enemies::Symbols => clone,
    pub locations: Locations = map.locations => clone,
    terrain: Arc<collision::Terrain> = map.terrain => clone,
    alternates: Arc<std::collections::BTreeSet<super::TileCoordinate>> = map.alternates => clone,
    pub(super) assets: super::Prepared = assets.clone() => clone,
    pub cinematic: Option<super::cinematic::Playback> => clone,
    prompt: Option<Prompt> => clone,
    discovery: Option<(LandmarkKey, u32)> => clone,
    battle: Option<PendingBattle> => fork,
    portal: Option<Portal> => copy,
    portal_contact: bool => copy,
    landing_requested: bool => copy,
    field_departure: Option<FieldDeparture> => fork,
}
fn from_events(
    events: EventRuntime,
    travel: Travel,
    map: super::Map,
    play_time: PlayTime,
    assets: &super::Prepared,
) -> Self;
}

impl Prompt {
    fn grant(
        party: &mut Party,
        data: &resonance_content::session::SessionData,
        item: &items::Key,
    ) -> Result<Self> {
        let received = party
            .change_item(data, item, 1)
            .map_err(anyhow::Error::msg)?;
        Ok(Self::Item {
            item: item.clone(),
            received,
        })
    }
}

impl Session {
    pub fn change_language(&mut self, prepared: &super::Prepared) -> Result<()> {
        self.require_main_menu()?;
        // A replacement may reorder landmarks. Rebind the index and its
        // appearances together before committing any change to the live VM.
        let locations = Locations::new(
            prepared.landmarks.clone(),
            prepared.story_rules.clone(),
            Some(&prepared.progress(&self.events)?),
        )?;
        self.switch_language(
            prepared.program.clone(),
            prepared.resources.clone(),
            prepared.menu.clone(),
        )?;
        self.assets = prepared.clone();
        self.locations = locations;
        Ok(())
    }

    /// Only a model extension shares this entry's program. Re-entry and
    /// language changes bind a new program even within the same namespace.
    pub fn install_models(&mut self, prepared: &super::Prepared) -> Result<()> {
        Arc::ptr_eq(&self.assets.program, &prepared.program)
            .require("world artwork belongs to a different program")?;
        self.assets = prepared.clone();
        Ok(())
    }

    pub(super) fn construct(
        assets: &super::Prepared,
        map: super::Map,
        mut state: State,
        mut persistent: PersistentState,
        play_time: PlayTime,
        arrival: Arrival,
    ) -> Result<Self> {
        let cinematic = matches!(arrival, Arrival::Cinematic);
        let portal = matches!(arrival, Arrival::Portal);
        let entering = !matches!(arrival, Arrival::Restore | Arrival::Cinematic);
        (state.world == map.world).require("wrong prepared world terrain")?;
        if portal {
            let ground = map
                .terrain
                .query(state.position, assets.movement.collision.radius)?
                .flight_floor();
            state.position = state.position.translated([0., 0., ground])?;
            state.altitude = ground + assets.movement.flight_clearance;
            party_mut(&mut persistent.party)?.travel.overworld = Some(state.clone());
        }
        // Returning from a field preserves the late Tethe'alla bank. A portal
        // selects the new world's base bank before its entry hook runs.
        if portal || matches!(arrival, Arrival::Return) {
            let bank = GlobalId::WorldMusicBank;
            if portal
                || state.world == World::Sylvarant
                || script_global(&persistent.memory, bank.into())?
                    != i32::from(MusicBankId::TetheAllaLate)
            {
                persistent.memory.write(
                    known_global_address(bank),
                    Width::S32,
                    state.world.into(),
                )?;
            }
        }
        if entering {
            assets
                .story_rules
                .on_enter(state.world, &mut persistent, assets.namespace())?;
        }
        party_mut(&mut persistent.party)?.validate(&assets.menu.session)?;
        let travel = Self::prepare_travel(assets, &map, state, entering)?;
        let (mut world, memory) = persistent.into_world();
        world.played_ticks = play_time.total();
        world.current_field = None;
        world.input_enabled = true;
        // Entry camera commands configure the next field while world presentation
        // observes Travel's camera. No field actor needs to exist on the world.
        world.field_camera = Some(Default::default());
        let start = if cinematic {
            EventRuntime::suspended
        } else {
            EventRuntime::with_state
        };
        let events = start(
            assets.program.clone(),
            assets.resources.clone(),
            world,
            memory,
        )?;
        let mut session = Self::from_events(events, travel, map, play_time, assets);
        session.refresh_locations()?;
        if portal {
            session.portal_contact = true;
            session.portal = Some(Portal::Arrival { ticks: 0 });
        }
        if !cinematic {
            session.clear_flight_obstacles()?;
            session
                .assets
                .travel_audio(&mut session.live.events, session.travel.state().mount)?;
        }
        Ok(session)
    }
    pub(super) fn prepare_travel(
        assets: &super::Prepared,
        map: &super::Map,
        mut state: State,
        resolve_floor: bool,
    ) -> Result<Travel> {
        // Field exits specify a horizontal landmark position. Resolve its floor
        // before exposing the first frame or allowing a contact prompt to pause
        // movement; otherwise the player can remain buried at the supplied 0.
        if resolve_floor {
            let floor = map
                .terrain
                .query(state.position, assets.movement.collision.radius)?
                .motion(0., state.heading, travel::ground_mode(state.mount))?;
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
        calendar_time: Option<i64>,
    ) -> Result<Self> {
        let target = if field.progress.party.travel.overworld.is_some() {
            WorldTarget::Resume
        } else {
            // The positive map-Z side of Iselia.
            let village = symphonia_constants::WorldLocationId::Iselia;
            let key = prepared
                .namespace()
                .native_key::<Landmark>(village.into())?;
            WorldTarget::Landmark { key, direction: 2 }
        };
        let mut progress = field.progress.into_state(&prepared.menu.session)?;
        progress.calendar_time = calendar_time;
        prepared.enter(&target, progress, PlayTime::resume(field.played_ticks))
    }

    pub fn prompt(&self) -> Option<&Prompt> {
        self.prompt.as_ref()
    }
    /// Keep the discovered chest visible while its one-shot opening is shown.
    pub fn discovery(&self) -> Option<(&LandmarkKey, u32)> {
        self.discovery.as_ref().map(|(key, tick)| (key, *tick))
    }
    /// Advance only the view, also used by stationary renderer observations.
    pub fn update_camera(&mut self) -> Result<()> {
        let state = self.travel.state();
        let bound = self
            .locations
            .camera_angle_bound(state.world, state.position, state.mount);
        self.camera.step(&self.travel, &self.terrain, bound)
    }
    /// Ground placement for cosmetic travel effects.
    pub fn ground_surface(&self, position: Position) -> Result<Option<collision::Surface>> {
        Ok(self
            .terrain
            .query(position, self.assets.movement.collision.radius)?
            .surface(collision::Mode::Ground))
    }
    /// The contacting symbol selects the region/formation variant while the
    /// player's floor selects terrain. Flying and sailing suppress encounters.
    pub fn encounter_symbol(&mut self, position: Position, variant: u8) -> Result<bool> {
        (variant < 2).require("invalid world enemy variant")?;
        if !self.player_has_control()
            || !matches!(self.travel.state().mount, Mount::Foot | Mount::Noishe)
        {
            return Ok(false);
        }
        let state = self.travel.state();
        let story = script_global(self.live.events.memory(), GlobalId::Story.into())?;
        let lookup = |position, variant| {
            self.assets.encounters.lookup(
                state.world,
                position,
                self.travel.surface(),
                variant,
                story,
            )
        };
        let Some(encounter) = lookup(position, variant) else {
            return Ok(false);
        };
        let mut additional = Vec::new();
        let party = self.live.events.world.party.as_ref().unwrap();
        if party.settings.preferences.combined_battles {
            for (p, v) in self.enemies.neighbors(state.position, position, variant) {
                if let Some(neighbor) = lookup(p, v) {
                    additional.push(neighbor.group);
                }
            }
        }
        self.begin_battle(
            battle::Encounter::Pool(encounter.group),
            encounter.arena,
            None,
        )?
        .additional_pools = additional;
        Ok(true)
    }
    fn begin_battle(
        &mut self,
        encounter: battle::Encounter,
        arena: resonance_content::battle_stage::document::Key,
        reward: Option<LocationBattle>,
    ) -> Result<&mut battle::Request> {
        self.battle.is_none().require("nested world encounter")?;
        let state = self.travel.checkpoint()?;
        let world = &mut self.live.events.world;
        let setup = battle::Setup {
            encounter,
            arena,
            defeat: battle::DefeatPolicy::GameOver,
            music: None,
            route: [0; 5],
        };
        let operation = world
            .request_battle(setup)
            .map_err(anyhow::Error::msg)?
            .operation
            .clone();
        world.party.as_mut().unwrap().travel.overworld = Some(state);
        self.battle = Some(PendingBattle::new(operation, reward));
        Ok(world.battle_request.as_mut().unwrap())
    }
    fn poll_battle(&mut self) -> Result<()> {
        let battle = self.battle.as_ref().context("missing world encounter")?;
        let Some(outcome) = battle
            .operation
            .battle_outcome()
            .map_err(anyhow::Error::msg)?
        else {
            return Ok(());
        };
        let world = &mut self.live.events.world;
        if outcome == battle::Outcome::Victory
            && let Some(reward) = &battle.reward
        {
            if let Some(item) = &reward.reward {
                let data = &self.assets.menu.session;
                self.prompt = Some(Prompt::grant(party_mut(&mut world.party)?, data, item)?);
            }
            world.event_flags.extend(&reward.flags);
        }
        world
            .battle_request
            .take_if(|r| r.operation.same_token(&battle.operation));
        self.battle = None;
        self.enemies = Default::default();
        self.refresh_locations()?;
        self.assets
            .travel_audio(&mut self.live.events, self.travel.state().mount)
    }
    pub fn world_destination(&self) -> Option<World> {
        self.portal.as_ref().and_then(Portal::destination)
    }
    pub fn portal(&self) -> Option<&Portal> {
        self.portal.as_ref()
    }
    /// The worker needs only the new pose, without the source VM or its operation.
    pub(super) fn portal_arrival(&self) -> Result<State> {
        let world = self
            .world_destination()
            .context("no world portal request")?;
        let portal = self
            .locations
            .portal(world)
            .context("missing destination world portal")?;
        Ok(State {
            world,
            position: center(portal, 0.)?,
            heading: std::f32::consts::PI,
            camera_yaw: 0.,
            ..self.travel.checkpoint()?
        })
    }

    pub fn field_departure_fade(&self) -> Option<u8> {
        self.field_departure
            .as_ref()
            .map(|departure| departure.ticks.saturating_mul(FIELD_FADE_STEP))
    }

    pub fn player_has_control(&self) -> bool {
        self.cinematic.is_none()
            && self.control_available()
            && self.prompt.is_none()
            && self.battle.is_none()
            && self.portal.is_none()
            && self.field_departure.is_none()
            && !crate::field::transitioning(&self.live.events.world)
            && self.travel.player_has_control()
    }
    pub fn ship_action(&self) -> Option<travel::ShipAction> {
        if !self.player_has_control() {
            return None;
        }
        let context = self.assets.travel_context(&self.live.events.world)?;
        self.travel
            .ship_action(&context, &self.assets.encounters)
            .map(|(action, _)| action)
    }

    pub fn checkpoint(&self) -> Result<Checkpoint> {
        self.player_has_control()
            .require("cannot save while a world service owns control")?;
        self.menu_checkpoint()
    }

    // A landmark task can edit the party while it owns control. Its menu
    // receives the current position but cannot save a suspended event.
    fn menu_checkpoint(&self) -> Result<Checkpoint> {
        let state = self.travel.checkpoint()?;
        let mut progress = self.live.events.save_progress()?;
        progress.party.travel.overworld = Some(state);
        Ok(Checkpoint {
            progress,
            played_ticks: self.live.play_time.total(),
        })
    }
    fn new_menu(&self, checkpoint: Checkpoint, can_save: bool) -> Menu {
        self.build_menu(
            crate::menu::Page::Main,
            crate::Checkpoint::World(checkpoint),
            Some(self.assets.menu.clone()),
            can_save,
        )
    }

    fn open_menu(&mut self) -> Result<()> {
        let menu = self.new_menu(self.checkpoint()?, true);
        self.player_menu(menu)
    }

    fn event_menu(&self, target: &resonance_events::menu::Target) -> Result<Menu> {
        use resonance_events::menu::Target;
        self.live.menu.is_none().require("nested world menu")?;
        matches!(target, Target::Script { .. } | Target::Main)
            .require_with(|| format!("menu service {target:?} is unavailable on the world map"))?;
        let mut menu = self.new_menu(self.menu_checkpoint()?, false);
        menu.prepare_event(target)?;
        Ok(menu)
    }

    /// Destination preparation receives a copy. It can fail without retiring the
    /// source VM, consuming its operation, or losing the saved world position.
    pub fn field_entry(&self) -> Result<FieldEntry> {
        let destination = &self.live.events.world.field_transition;
        let request = destination
            .as_ref()
            .context("world has no field destination")?;
        let mut entry = FieldEntry::from_transition(&self.live, request)?;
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
            party_mut(&mut entry.persistent.party)?.travel.overworld = Some(return_state);
        }
        Ok(entry)
    }
    pub fn step(&mut self, input: Input) -> Result<Vec<Cue>> {
        input.travel.validate()?;
        if self.suspended() {
            return Ok(Vec::new());
        }
        if self.battle.is_some() {
            self.poll_battle()?;
            return Ok(Vec::new());
        }
        if crate::field::transitioning(&self.live.events.world)
            || self.world_destination().is_some()
        {
            return Ok(Vec::new());
        }
        self.advance_clock();
        if let Some(departure) = &mut self.field_departure {
            let world = &mut self.live.events.world;
            world.tick = world.tick.checked_add(1).context("clock overflow")?;
            departure.ticks += 1;
            if departure.ticks == FIELD_DEPARTURE_TICKS {
                world.field_transition = departure.destination.take();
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
            self.live.events.step()?;
            self.update_camera()?;
            return Ok(Vec::new());
        }
        if self.cinematic.is_some() {
            self.step_cinematic()?;
            return Ok(Vec::new());
        }
        if let Some(request) = self.live.events.world.menu_request.take() {
            if request.operation.is_pending() {
                let menu = self.event_menu(&request.target);
                self.scripted_menu(request, menu)?;
            } else {
                self.live.events.cancel_screen(&request.operation);
            }
            return Ok(Vec::new());
        }
        if self.menu.is_some() {
            self.live.step_menu(
                input.menu,
                service::Host::World(&self.assets, self.travel.state().mount),
            )?;
            return Ok(Vec::new());
        }
        if input.menu.pressed(resonance_events::input::Button::Menu) && self.player_has_control() {
            self.open_menu()?;
            return Ok(Vec::new());
        }
        if self.skit_active() {
            if self.step_skit(crate::skit::Input {
                confirm: input.confirm,
                cancel: input.cancel,
                direction: -stick_axis(input.travel.stick[1]),
                accelerate: input.accelerate_dialogue,
                skip_dialogue: false,
                skip: input.skip_skit,
            })? {
                self.refresh_locations()?;
            }
            return Ok(Vec::new());
        }
        let state = self.travel.state();
        let encounters = &self.assets.encounters;
        let area = encounters.area(state.world, state.position);
        let terrain = self
            .travel
            .surface()
            .and_then(|s| encounters.terrain(state.world, s));
        self.live.skits.step(
            &self.live.events,
            None,
            self.player_has_control(),
            Some((area, terrain)),
        )?;
        if input.skit && self.player_has_control() && self.open_skit()? {
            return Ok(Vec::new());
        }
        self.refresh_locations()?;
        let mut cues = if let Some(prompt) = self.prompt.take() {
            self.travel.stop();
            if input.confirm || input.cancel {
                self.discovery = None;
                if input.confirm {
                    self.accept_prompt(prompt)?;
                }
            } else {
                self.prompt = Some(prompt);
            }
            Vec::new()
        } else if self.live.events.player_has_control() {
            self.roam(input.travel)?
        } else {
            Vec::new()
        };
        self.step_enemies()?;
        self.portal_prompt()?;
        self.clear_flight_obstacles()?;
        self.update_camera()?;
        for cue in &cues {
            match *cue {
                Cue::Started {
                    to: Mount::Rheairds | Mount::Ship,
                    ..
                } => self
                    .assets
                    .travel_audio(&mut self.live.events, self.travel.state().mount)?,
                Cue::Finished(Mount::Foot) => self
                    .assets
                    .travel_audio(&mut self.live.events, Mount::Foot)?,
                Cue::Denied => play_sound(
                    &mut self.live.events.world.audio_commands,
                    ServiceCue::Error as i16,
                ),
                _ => {}
            }
        }
        if matches!(self.travel.displayed_mount(), Mount::Ship | Mount::Rheairds) {
            self.live
                .events
                .world
                .audio_commands
                .push(AudioCommand::SoundVolume {
                    slot: 15,
                    volume: 64 + (63. * self.travel.speed_fraction()) as u8,
                });
        }
        if self.battle.is_none() {
            self.live.events.step()?;
            if self.live.events.world.field_transition.is_some()
                && self.travel.dismount_at_field(
                    self.landing_requested,
                    &self.terrain,
                    &mut cues,
                )?
            {
                self.field_departure = Some(FieldDeparture {
                    destination: self.live.events.world.field_transition.take(),
                    ticks: 0,
                });
            }
            if self.live.events.player_has_control() {
                // A landmark's story condition can return without entering a field.
                self.landing_requested = false;
            }
        }
        Ok(cues)
    }
    fn accept_prompt(&mut self, prompt: Prompt) -> Result<()> {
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
                // A floating destination keeps the party on its Rheairds.
                let landmark = self.locations.definition(&location).unwrap();
                self.landing_requested = self.travel.state().mount == Mount::Rheairds
                    && landmark
                        .entry_override(direction.into())
                        .and_then(|e| e.mount)
                        != Some(Mount::Rheairds);
            }
            Prompt::ChangeWorld { destination } => {
                self.portal = Some(Portal::Departure {
                    destination,
                    ticks: 0,
                });
                menu_sound(&mut self.live.events, Some(ServiceCue::Confirm as i16))?;
                play_sound(
                    &mut self.live.events.world.audio_commands,
                    PORTAL_DEPARTURE_SOUND,
                );
            }
            Prompt::Item { .. } | Prompt::Guidepost { .. } => {}
        }
        Ok(())
    }

    fn roam(&mut self, input: travel::Input) -> Result<Vec<Cue>> {
        let state = self.travel.state();
        let previous = state.position;
        // Test a landing as a ground contact, still suppressing short-range points.
        if input.vehicle
            && state.mount == Mount::Rheairds
            && self.travel.player_has_control()
            && let Some(contact) =
                self.locations
                    .contact(state.world, previous, Mount::Noishe, state.altitude)
        {
            self.contact(contact, false)?;
            return Ok(Vec::new());
        }

        let mut cues = self.step_travel(input)?;
        let state = self.travel.state();
        let free = self.travel.player_has_control();
        // A forced Noishe dismount carries one ground motion. Reject a step
        // inside an entrance even though the clip has already taken control.
        let dismount = Cue::Started {
            from: Mount::Noishe,
            to: Mount::Foot,
        };
        if !free && (state.position == previous || !cues.contains(&dismount)) {
            return Ok(cues);
        }
        if let Some(contact) =
            self.locations
                .contact(state.world, state.position, state.mount, state.altitude)
        {
            let airborne = is_airborne(state.mount);
            if airborne
                && let Some(landmark) = self.locations.definition(&contact.key)
                && matches!(landmark.airborne, Some(AirborneContact::Always))
            {
                let [dx, dz] = center(landmark, 0.)?.displacement_to(state.position);
                let [x, z, _] = previous.map();
                cues.push(Cue::Barrier {
                    position: Position::from_map([x, z, state.altitude])?,
                    heading: dx.atan2(-dz),
                });
            }
            self.travel.reject_displacement(previous);
            if free {
                self.contact(contact, airborne)?;
            }
        }
        if self.player_has_control()
            && let Some((position, variant)) = self.enemies.contact(self.travel.state().position)
        {
            self.travel.reject_displacement(previous);
            self.encounter_symbol(position, variant)?;
        }
        Ok(cues)
    }

    fn step_travel(&mut self, input: travel::Input) -> Result<Vec<Cue>> {
        let context = self
            .assets
            .travel_context(&self.live.events.world)
            .context("world party is missing")?;
        self.travel
            .step(input, &context, &self.terrain, &self.assets.encounters)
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
        let party = self.live.events.world.story.party.as_mut().unwrap();
        let rate = party.encounter_modifier.as_ref().map_or(0, |m| m.rate);
        self.enemies.step(
            super::enemies::Context {
                world: state.world,
                position: state.position,
                mount: state.mount,
                speed: self.travel.speed(),
                modifier: rate,
                terrain: &self.terrain,
                locations: &self.locations,
                parameters: &self.assets.movement,
            },
            &mut self.live.events.world.story.random_state,
        )?;
        if self.travel.speed() != 0. {
            party.step_encounter_modifier(self.live.events.world.tick);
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
        let Some(portal) = self.locations.portal(state.world) else {
            return Ok(());
        };
        if self
            .locations
            .appearance(&portal.key)
            .is_none_or(|a| a.marker == Marker::None)
        {
            return Ok(());
        }
        let destination = portal.portal_to.context("portal destination missing")?;
        let target = center(portal, state.position.map()[2])?;
        let distance = state.position.distance_to(target);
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
    pub fn skit_prompt(&self) -> Option<crate::field::SkitPrompt<'_>> {
        self.live.skits.prompt(&self.live.events)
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
        self.locations
            .refresh(&self.assets.progress(&self.live.events)?)
    }

    /// The entry hook can change which tiles are visible. Reuse the collision
    /// mesh unless the post-entry rules actually select different variants.
    pub fn presentation_terrain(
        &self,
    ) -> Result<(
        Arc<collision::Terrain>,
        std::collections::BTreeSet<super::TileCoordinate>,
    )> {
        let world = self.travel.state().world;
        let progress = self.assets.progress(&self.events)?;
        let tiles = self
            .assets
            .story_rules
            .terrain_variants(&self.locations, &progress, world)?;
        let terrain = if tiles == *self.alternates {
            self.terrain.clone()
        } else {
            Arc::new(self.assets.terrain(world, &tiles)?)
        };
        Ok((terrain, tiles))
    }
    fn contact(&mut self, contact: Contact, airborne: bool) -> Result<()> {
        self.travel.stop();
        if contact.blocked && !airborne {
            return Ok(());
        }
        let definition = self
            .locations
            .definition(&contact.key)
            .context("unknown contacted landmark")?;
        if !airborne {
            let world = &mut self.live.events.world;
            if let Some(item) = &definition.reward_item {
                let party = party_mut(&mut world.party)?;
                let prompt = Prompt::grant(party, &self.assets.menu.session, item)?;
                if matches!(prompt, Prompt::Item { received: true, .. }) {
                    party.travel.visited_locations.insert(contact.key.clone());
                    self.discovery = Some((contact.key, world.tick));
                }
                self.prompt = Some(prompt);
                return self.refresh_locations();
            }
            if let Some(battle) = &definition.battle {
                let encounter = battle::Encounter::Formation(battle.formation.clone());
                self.begin_battle(encounter, battle.arena.clone(), Some(battle.clone()))?;
                return self.record_visit(contact.key);
            }
            if let Some(post) = &definition.guidepost
                && !world.event_flags.contains(&post.discovery_flag.get())
            {
                world.event_flags.extend(post.flags());
                self.prompt = Some(Prompt::Guidepost {
                    name: post.name.clone(),
                });
                return self.refresh_locations();
            }
        }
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
    fn record_visit(&mut self, key: LandmarkKey) -> Result<()> {
        let party = party_mut(&mut self.live.events.world.party)?;
        party.travel.visited_locations.insert(key);
        Ok(())
    }

    fn start_event(&mut self, Contact { key, direction, .. }: Contact) -> Result<()> {
        self.live
            .events
            .enter_landmark(&key, direction)?
            .require("world landmark event is unavailable")?;
        if self
            .assets
            .story_rules
            .records_visit(&key, self.assets.namespace())?
        {
            self.record_visit(key)?;
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests;
