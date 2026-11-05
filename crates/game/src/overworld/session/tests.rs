use super::*;
use crate::field::{
    PredictionBuffer,
    tests::{callback, decode_program, empty_program, native, press, script, timeline},
};
use crate::menu_fixture::{self, write};
use crate::overworld::{Portal, Position, World};
use crate::overworld::{
    landmarks::tests::{
        arena, catalogue, character, definitions, formation, item, library, library_with, location,
        pool,
    },
    travel::tests::{
        animation_token, controls, parameters, state, terrain, terrain_at_height, terrain_grid,
    },
};
use resonance_content::field::document::Key as FieldKey;
use resonance_content::overworld::TerrainSurface;
use resonance_content::skit::document as skit_data;
use resonance_content::{
    overworld::{Guidepost, Interaction, Marker},
    session::SessionData,
};
use resonance_events::input::Button;
use resonance_events::{
    AudioCommand, NamedAudioCommand, SceneDestination, WorldTarget, WorldTransition,
    battle::{DefeatPolicy, Encounter, Outcome},
};
use serde_json::json;
use symphonia_constants::{ItemId, StoryFlag};
use symphonia_script::NativeCall;

mod landmark_menus;

#[test]
fn player_menu_opening_failure_keeps_world_control_and_travel_audio() -> Result<()> {
    let mut session = start(definitions())?;
    let broken = crate::menu::script::test_controller(
        "main",
        "roster::present(main_state::Mode::Commands, true);",
        "ui::select_character(-1);",
    )?;
    Arc::make_mut(&mut session.assets).menu_scripts = Some(Arc::new(broken));
    session.events.world.audio_commands.clear();
    session.open_menu()?;
    assert!(session.menu.is_none() && session.player_has_control());
    assert!(session.assets.files.diagnostics().has_errors());
    assert!(matches!(
        session.events.world.audio_commands.as_slice(),
        [AudioCommand::Sound { id, .. }]
            if *id == symphonia_constants::ServiceCue::Error.raw()
    ));

    Ok(())
}

#[test]
fn item_statistics_survives_world_menu_reopening_and_host_transfer() -> Result<()> {
    const STATISTICS: &str = "menu::item_state::statistics";
    let mut session = start(definitions())?;
    let mut memory = UiState::default();
    memory.retain(STATISTICS, 1);
    session.set_menu_memory(memory.clone());
    session.open_menu()?;
    let menu = session.menu.as_mut().unwrap();
    assert_eq!(menu.ui.get(STATISTICS, -1), 1);
    menu.ui.retain(STATISTICS, 0);
    menu.ui.set("test.transient", 5);
    session.set_menu_memory(memory);
    let menu = session.menu.as_mut().unwrap();
    assert_eq!(menu.ui.get(STATISTICS, -1), 0);
    menu.closed = true;
    session.idle()?;
    assert!(session.menu.is_none());
    assert_eq!(session.menu_memory().get(STATISTICS, -1), 0);
    session.open_menu()?;
    let menu = session.menu.as_ref().unwrap();
    assert_eq!(menu.ui.get(STATISTICS, -1), 0);
    assert_eq!(menu.ui.get("test.transient", -1), -1);
    Ok(())
}

fn start(landmarks: Landmarks) -> Result<Session> {
    start_in(landmarks, &library())
}

fn start_in(
    mut landmarks: Landmarks,
    namespace: &resonance_content::library::Library,
) -> Result<Session> {
    let files = menu_fixture::files(namespace)?;
    let data = Arc::new(SessionData::load(&files)?);
    let mut party = Party::new(&data, Default::default())?;
    party.travel.saved_formation = vec![character(1)];
    landmarks.worlds[0][0].position = [3200., 3200.];
    landmarks.worlds[0][0].interaction = Interaction::Active;
    // Main ends. Landmark 1 requests field 100 at [10,20,30], heading 90.
    let entrance = script! { ChangeField(100, 10, 20, 30, 90); };
    let program = decode_program(callback(1, 1, &script!(), &entrance))?;
    let resources = Arc::new(ResourceLibrary {
        library: Some(namespace.clone()),
        menu_data: data.rules.clone(),
        skits: Some(Arc::new(skit_data::read(&files)?)),
        session_data: Some(data),
        fields: namespace
            .catalogue()?
            .select([FieldKey::new("fields/test")?])?,
        ..Default::default()
    });
    let assets = Arc::new(Assets {
        files,
        world: World::Sylvarant,
        terrain: Arc::new(terrain(TerrainSurface::Grassland)),
        rules: Arc::new(Rules::new(crate::overworld::tests::tables())?),
        movement: parameters(),
        landmarks: Arc::new(landmarks),
        program,
        story_rules: crate::overworld::scripts::fixture(),
        resources,
        menu_scripts: Some(crate::menu::script::Catalog::stock()?),
        rheairds_item: None,
    });
    enter(
        assets,
        state(Mount::Foot),
        PersistentState {
            party: Some(party),
            ..Default::default()
        },
    )
}

fn enter(
    assets: impl Into<Arc<Assets>>,
    state: travel::State,
    progress: PersistentState,
) -> Result<Session> {
    Session::enter(assets.into(), state, progress, Default::default())
}

fn skip_battle(events: &mut EventRuntime) -> Result<bool> {
    events.skip_battle_as_victory().map_err(anyhow::Error::msg)
}

impl Session {
    fn pose(&self) -> &travel::State {
        self.travel.state()
    }

    #[track_caller]
    fn party(&self) -> &Party {
        self.events.world.party.as_ref().unwrap()
    }

    #[track_caller]
    fn party_mut(&mut self) -> &mut Party {
        self.events.world.party.as_mut().unwrap()
    }

    fn audio(&self) -> &[AudioCommand] {
        &self.events.world.audio_commands
    }

    #[track_caller]
    fn field_request(&self) -> &resonance_events::FieldTransition {
        self.events.world.field_transition.as_ref().unwrap()
    }

    #[track_caller]
    fn expect_entrance(&self, id: u16) {
        let Some(Prompt::Enter { location: key, .. }) = self.prompt() else {
            panic!("expected an entrance, got {:?}", self.prompt());
        };
        assert_eq!(key, &location(id));
    }

    #[track_caller]
    fn expect_item(&self, id: u16, received: bool) {
        assert_eq!(
            self.prompt(),
            Some(&Prompt::Item {
                item: item(id),
                received
            })
        );
    }

    fn touch(&mut self, id: u16) -> Result<()> {
        self.contact(
            Contact {
                key: location(id),
                direction: 0,
                blocked: false,
            },
            false,
        )
    }

    fn idle(&mut self) -> Result<()> {
        self.step(Input::default()).map(drop)
    }

    fn move_to(&mut self, x: f32, y: f32) -> Result<()> {
        self.travel
            .reject_displacement(Position::from_map([x, y, 0.])?);
        Ok(())
    }

    #[track_caller]
    fn expect_field(&self) {
        let request = self.field_request();
        assert_eq!(request.map.as_str(), "fields/test");
        assert_eq!(request.position, [10., 20., 30.]);
        assert_eq!(request.heading, 90.);
    }
}

fn confirm() -> Input {
    Input {
        confirm: true,
        ..Default::default()
    }
}

fn travel_input(travel: travel::Input) -> Input {
    Input {
        travel,
        ..Default::default()
    }
}

fn steer(stick: [f32; 2]) -> Input {
    travel_input(controls!(stick: stick))
}

fn cancel() -> Input {
    Input {
        cancel: true,
        ..Default::default()
    }
}

fn vehicle_button() -> Input {
    Input {
        cancel: true,
        ..travel_input(controls!(vehicle: true))
    }
}

#[track_caller]
fn predict_repeatedly(
    session: &Session,
    storage: &mut PredictionBuffer,
    input: Input,
) -> Result<Session> {
    let counts = crate::simulation_memory::system_calls();
    let mut predicted = None;
    for _ in 0..4 {
        drop(predicted.take());
        predicted = Some(storage.execute(|| {
            let mut next = session.fork_for_prediction(&mut Default::default());
            next.step(input)?;
            Ok::<_, anyhow::Error>(next)
        })??);
    }
    assert_eq!(counts, crate::simulation_memory::system_calls());
    Ok(predicted.unwrap())
}

fn restore(assets: Arc<Assets>, checkpoint: Checkpoint) -> Result<Session> {
    checkpoint.restore(&assets.resources, |_, _| Ok(assets.clone()))
}

#[test]
fn forced_noishe_dismount_rejects_carried_motion_into_a_blocked_landmark() -> Result<()> {
    let initial = start(definitions())?;
    let mut assets = (*initial.assets).clone();
    Arc::make_mut(&mut assets.landmarks).worlds[0][0].interaction = Interaction::Blocked;
    let mut state = state(Mount::Noishe);
    // The entrance extends to x=3330. Noishe could carry us more than one
    // maximum Foot step inside it, leaving every attempt to escape rejected.
    state.position = Position::from_map([3331., 3200., 0.])?;
    let previous = state.position;
    let mut session = enter(assets, state, initial.events.persistent_state()?)?;
    session.step(steer([-1., 0.]))?;
    assert_eq!(session.pose().mount, Mount::Foot);
    assert_eq!(
        session.pose().position,
        previous,
        "the dismount must retain ordinary landmark collision rejection"
    );
    assert!(!session.player_has_control());
    assert!(session.prompt().is_none());
    Ok(())
}

#[test]
fn automatic_menu_close_retires_compiler_context_and_preserves_caller() -> Result<()> {
    let mut session = start(definitions())?;
    let mut memory = symphonia_script::vm::Memory::default();
    let transient = symphonia_script::COMPILER_TRANSIENT_BYTE;
    memory.write(transient, Width::S8, 5)?;
    memory.write(0x20, Width::S32, 1234)?;
    memory.write(0x800, Width::S32, 789)?;
    let resources = Arc::new(session.events.resources().clone());
    let world = std::mem::take(&mut session.events.world);
    session.events = EventRuntime::with_state(empty_program(), resources, world, memory)?;
    let mut menu = crate::menu::Menu::new(crate::menu::Page::Main, None, false);
    menu.closed = true;
    session.menu = Some(menu);
    timeline! {
        1, session.idle() => [
            session.menu.is_none(), session.events.memory().read(transient, Width::S8)? => 0,
            session.events.memory().read(0x20, Width::S32)? => 1234,
            session.events.memory().read(0x800, Width::S32)? => 789
        ];
    }
    Ok(())
}

#[test]
fn flying_clears_landmarks_on_entry_movement_and_restore() -> Result<()> {
    for (world, id, radius, margin, floor) in [
        (World::Sylvarant, 25, 300., 50., 1000.),
        (World::TetheAlla, 266, 1000., 300., 500.),
    ] {
        let mut landmarks = definitions();
        let landmark = &mut landmarks.worlds[world.index()][id % 256 - 1];
        landmark.position = [3200., 3200.];
        landmark.radius = radius;
        landmark.interaction = Interaction::Active;
        landmark.flight_floor = Some(resonance_content::overworld::FlightFloor {
            margin,
            height: floor,
            active_only: true,
        });
        let initial = start(landmarks)?;
        let mut assets = (*initial.assets).clone();
        assets.world = world;
        assets.terrain = Arc::new(terrain(TerrainSurface::Barrier));
        let assets = Arc::new(assets);
        let mut persistent = initial.events.persistent_state()?;
        persistent.memory.write(0x40, Width::S32, 22905000)?;
        let mut state = state(Mount::Rheairds);
        state.world = world;
        state.position = Position::from_map([3200. + radius + margin + 1., 3200., 0.])?;
        let mut session = enter(assets.clone(), state, persistent)?;
        assert_eq!(session.pose().altitude, 300.);

        let strafe = |x| travel_input(controls!(secondary: [x, 0.]));
        // Nose-down input cannot penetrate the obstacle while hovering.
        timeline! {
            1, session.step(strafe(-1.)) => [
                session.pose().position.map()[2] => floor, session.pose().altitude => floor + 300.
            ];
            1, session.step(steer([0., 1.])) => [session.pose().altitude => floor + 300.];
        }

        let mut checkpoint = session.checkpoint()?;
        let travel = &mut checkpoint.progress.party.travel;
        travel.overworld.as_mut().unwrap().altitude = 300.;
        session = restore(assets, checkpoint)?;
        assert_eq!(session.pose().altitude, floor + 300.);
        timeline! {
            1, session.step(strafe(1.)) => [
                session.pose().position.map()[2] => 0., session.pose().altitude => floor + 300.
            ];
        }
    }
    Ok(())
}

#[test]
fn roaming_caravan_moves_on_world_entry_but_not_refresh_or_restore() -> Result<()> {
    let initial = start(definitions())?;
    let assets = initial.assets.clone();
    let mut state = initial.pose().clone();
    state.mount = Mount::Rheairds;
    state.altitude = 600.;
    let mut persistent = initial.events.persistent_state()?;
    // Entry before the roaming flag leaves the script's default stop unchanged.
    assert!(persistent.script_state.is_empty());
    persistent.event_flags.insert(1152);
    for expected in [55, 57, 58, 60, 54, 55] {
        let mut session = enter(assets.clone(), state.clone(), persistent)?;
        timeline! { 3, session.idle(), each [session.locations.visible_camps() => [expected]]; }
        let checkpoint = serde_json::to_vec(&session.checkpoint()?)?;
        let restored = restore(assets.clone(), serde_json::from_slice(&checkpoint)?)?;
        assert_eq!(restored.locations.visible_camps(), [expected]);
        persistent = restored.events.persistent_state()?;

        // Visiting Tethe'alla must preserve the Sylvarant camp.
        let mut other_assets = (*assets).clone();
        other_assets.world = World::TetheAlla;
        let mut other_state = state.clone();
        other_state.world = other_assets.world;
        let other = enter(other_assets, other_state, persistent)?;
        assert_eq!(other.locations.visible_camps(), [expected]);
        persistent = other.events.persistent_state()?;
    }
    Ok(())
}

#[test]
fn temporary_battle_bypass_resumes_world_and_scripted_encounters_as_victories() -> Result<()> {
    let mut session = start(definitions())?;
    session.touch(94)?;
    let request = session.battle_request().unwrap().clone();
    assert!(skip_battle(&mut session.events)?);
    assert_eq!(
        request.result().map_err(anyhow::Error::msg)?,
        Some(Outcome::Victory)
    );
    session.idle()?;
    session.expect_item(ItemId::SoulEater.raw(), true);
    session.step(confirm())?;
    assert!(session.player_has_control());
    assert!(session.battle_request().is_none());

    // A field script receives the same result in both native return registers,
    // then continues to its next instruction without a combat scene.
    let mut words = vec![10u16, 0, 0, 1, 0, 0, 0, 0, 0, 0];
    native(
        &mut words,
        NativeCall::StartBattle,
        &[96, 5, 0, -1, 1, 2, 3, 4, 5, 0, 0, 0],
    );
    // The resumed field caller mutes the battle transition before the combat
    // owner restores the retained track (the Tower of Salvation route).
    native(&mut words, NativeCall::SetAudioFade, &[0, 0, 1]);
    words.push(0x20ff);
    let program = decode_program(words)?;
    let mut world = resonance_events::GameWorld::default();
    world.input_enabled = true;
    world.party = session.events.world.party.take();
    let mut events = resonance_events::EventRuntime::with_state(
        program,
        session.assets.resources.clone(),
        world,
        Default::default(),
    )?;
    let request = events.world.battle_request.as_ref().unwrap().clone();
    assert!(!events.player_has_control());
    events.step()?;
    assert!(request.is_pending());
    assert!(skip_battle(&mut events)?);
    assert!(!skip_battle(&mut events)?);
    events.step()?;
    assert!(events.player_has_control());
    assert!(
        matches!(
            events.world.audio_commands.as_slice(),
            [
                AudioCommand::MusicVolume {
                    volume: 0,
                    duration_ticks: 1
                },
                AudioCommand::MusicVolume {
                    volume: 127,
                    duration_ticks: 0
                }
            ]
        ),
        "a skipped battle restores music once: {:?}",
        events.world.audio_commands
    );
    for address in [0x20, 0x24] {
        assert_eq!(
            events.memory().read(address, Width::S32)?,
            Outcome::Victory as i32
        );
    }
    Ok(())
}

#[test]
fn sandworm_handoff_freezes_the_source_and_resumes_once_after_results() -> Result<()> {
    for outcome in [Outcome::Victory, Outcome::Escaped] {
        let mut session = start(definitions())?;
        let position = session.pose().clone();
        session.touch(94)?;
        let battle = session.battle.as_ref().unwrap();
        let reward = battle.reward.as_ref().unwrap();
        assert_eq!(reward.reward, Some(item(ItemId::SoulEater.raw())));
        let request = session.events.world.battle_request.take().unwrap();
        assert_eq!(
            (request.setup.encounter.clone(), request.setup.arena.clone()),
            (Encounter::Formation(formation(96)), arena(5))
        );
        assert_eq!(request.setup.defeat, DefeatPolicy::GameOver);
        assert_eq!(session.battle_request().unwrap().id(), request.id());
        assert!(session.checkpoint().is_err());
        assert!(request.complete(Outcome::Defeat).is_err());
        let tick = session.events.tick();
        let clock = session.play_time.total();
        timeline! {
            120, session.step(steer([1., 0.])) => [
                request.is_pending(), session.events.tick() => tick,
                session.play_time.total() => clock, session.pose() => &position
            ];
        }
        // The combat owner writes back party results before completing the token.
        session.party_mut().gald = 345;
        request.complete(outcome).map_err(anyhow::Error::msg)?;
        assert!(request.complete(outcome).is_err());
        session.idle()?;
        assert!(session.battle_request().is_none());
        assert_eq!(session.events.tick(), tick);
        let won = outcome == Outcome::Victory;
        let party = session.party();
        let reward = item(ItemId::SoulEater.raw());
        assert_eq!(party.items.get(&reward).copied(), won.then_some(1));
        assert_eq!(party.found_items.contains(&reward), won);
        for flag in [
            StoryFlag::SandWormSoulEaterRewardReceived.raw(),
            StoryFlag::SoulEaterDevilsArmObtained.raw(),
        ] {
            assert_eq!(session.events.world.event_flags.contains(&flag), won);
        }
        if won {
            session.expect_item(ItemId::SoulEater.raw(), true);
            assert!(!session.player_has_control());
            session.idle()?;
            assert_eq!(session.party().items[&reward], 1);
            session.step(confirm())?;
        }
        assert!(session.prompt().is_none());
        assert!(session.player_has_control());
        let checkpoint = session.checkpoint()?;
        assert_eq!(checkpoint.state()?, &position);
        assert_eq!(checkpoint.progress.party.gald, 345);
        let travel = &checkpoint.progress.party.travel;
        assert!(travel.visited_locations.contains(&location(94)));
        assert_eq!(travel.overworld, Some(position));
    }
    Ok(())
}

#[test]
fn world_encounter_callbacks_retire_with_the_scene_and_cannot_resume_a_new_one() -> Result<()> {
    let mut old = start(definitions())?;
    old.begin_battle(
        Encounter::Formation(formation(96)),
        arena(5),
        definitions().worlds[0][93].battle.clone(),
    )?;
    let request = old.events.world.battle_request.take().unwrap();
    old.events.cancel();
    assert!(request.complete(Outcome::Victory).is_err());
    assert!(request.result().is_err());
    let mut next = start(definitions())?;
    next.begin_battle(Encounter::Pool(pool(1)), arena(2), None)?;
    assert_ne!(request.id(), next.battle_request().unwrap().id());
    assert!(next.battle_request().unwrap().is_pending());
    let request = next.battle_request().unwrap().clone();
    drop(next);
    assert!(request.complete(Outcome::Victory).is_err());
    Ok(())
}

#[test]
fn view_controls_obey_prompt_event_and_battle_ownership() -> Result<()> {
    let mut session = start(definitions())?;
    let input = travel_input(controls!(toggle_perspective: true, cycle_map: true));
    session.prompt = Some(Prompt::Guidepost {
        name: "Locked".into(),
    });
    let before = session.pose().clone();
    session.step(input)?;
    assert_eq!(session.pose(), &before);
    session.prompt = None;
    session.events.world.input_enabled = false;
    session.step(input)?;
    assert_eq!(session.pose(), &before);
    session.events.world.input_enabled = true;
    session.begin_battle(Encounter::Pool(pool(1)), arena(2), None)?;
    session.step(input)?;
    assert_eq!(session.pose(), &before);
    Ok(())
}

#[test]
fn symbol_handoffs_observe_mount_surface_and_existing_control_owners() -> Result<()> {
    for mount in [Mount::Foot, Mount::Noishe, Mount::Rheairds, Mount::Ship] {
        let mut session = start(definitions())?;
        // Populate the current response through the ordinary ground controller.
        session.move_to(4000., 3200.)?;
        session.idle()?;
        let mut pose = session.pose().clone();
        pose.mount = mount;
        if matches!(mount, Mount::Rheairds | Mount::Ship) {
            session.travel = Travel::new(pose, parameters())?;
        } else if mount == Mount::Noishe {
            session.events.world.event_flags.extend(900..=922);
            let cues = session.step(travel_input(controls!(toggle_noishe: true)))?;
            let token = animation_token(&cues);
            session.travel.finish_animation(token);
            for _ in 0..60 {
                if session.travel.player_has_control() {
                    break;
                }
                session.idle()?;
            }
        }
        let position = session.pose().position;
        assert!(session.encounter_symbol(position, 2).is_err());
        let accepted = session.encounter_symbol(position, 1)?;
        assert_eq!(accepted, matches!(mount, Mount::Foot | Mount::Noishe));
        if accepted {
            let request = session.battle_request().unwrap().clone();
            assert_eq!(
                (request.setup.encounter.clone(), request.setup.arena.clone()),
                (Encounter::Pool(pool(1007)), arena(0))
            );
            assert!(!session.encounter_symbol(position, 0)?);
            assert_eq!(session.battle_request().unwrap().id(), request.id());
        }
    }
    Ok(())
}

#[test]
fn field_arrivals_resolve_height_before_a_town_prompt_can_pause_travel() -> Result<()> {
    let original = start(definitions())?;
    let mut assets = (*original.assets).clone();
    let town = collision::tests::rectangle(TerrainSurface::Grassland, [-400.; 2], [400.; 2], 200.);
    assets.terrain = Arc::new(terrain_grid(&[town], true));
    let mut session = enter(
        assets,
        state(Mount::Foot),
        original.events.persistent_state()?,
    )?;
    assert_eq!(session.pose().position.map()[2], 200.);
    assert_eq!(session.pose().altitude, 200.);
    session.idle()?;
    session.expect_entrance(1);
    assert_eq!(session.pose().position.map()[2], 200.);
    Ok(())
}

#[test]
fn flying_into_either_tower_emits_a_barrier_at_the_rejected_position() -> Result<()> {
    for world in [World::Sylvarant, World::TetheAlla] {
        let mut landmarks = definitions();
        let tower = &mut landmarks.worlds[world.index()][23];
        tower.position = [3200., 3100.];
        tower.radius = 800.;
        tower.interaction = Interaction::Active;
        let original = start(landmarks)?;
        let mut assets = (*original.assets).clone();
        assets.world = world;
        let mut flight = state(Mount::Rheairds);
        flight.world = world;
        let position = flight.position;
        let altitude = flight.altitude;
        let mut session = enter(assets, flight, original.events.persistent_state()?)?;
        let cues = session.step(travel_input(controls!(throttle: true)))?;
        assert_eq!(session.pose().position, position);
        assert!(cues.iter().any(|cue| matches!(cue,
            travel::Cue::Barrier { position: impact, heading }
            if impact.map() == [position.map()[0], position.map()[1], altitude]
                && heading.abs() < 0.001
        )));
        assert!(session.prompt().is_none());
    }
    let mut on_foot = start(definitions())?;
    assert!(
        !on_foot
            .step(Input::default())?
            .iter()
            .any(|cue| matches!(cue, travel::Cue::Barrier { .. }))
    );
    Ok(())
}

#[test]
fn rheaird_portals_require_progress_and_latch_until_leaving_the_gate() -> Result<()> {
    let mut landmarks = definitions();
    landmarks.worlds[0][14].position = [3200., 3200.];
    landmarks.worlds[1][14].position = [4000., 3500.];
    let mut session = start(landmarks)?;
    session.travel = Travel::new(state(Mount::Rheairds), parameters())?;
    session.portal_prompt()?;
    assert!(session.prompt().is_none());
    session.events.set_global(16, 13_503_000)?;
    session.refresh_locations()?;
    session.portal_prompt()?;
    assert_eq!(
        session.prompt(),
        Some(&Prompt::ChangeWorld {
            destination: World::TetheAlla
        })
    );
    session.step(cancel())?;
    session.portal_prompt()?;
    assert!(session.prompt().is_none());
    session.move_to(3501., 3200.)?;
    session.portal_prompt()?;
    session.move_to(3200., 3200.)?;
    session.portal_prompt()?;
    timeline! {
        1, session.step(confirm()) => [
            session.world_destination() => None, session.portal().unwrap().fade() => 0,
            session.portal().unwrap().effect_ticks() => Some(0), !session.player_has_control(),
            session.checkpoint().is_err()
        ];
    }
    let before = session.pose().clone();
    assert!(session.change_world(session.assets.clone()).is_err());
    let blocked_input = Input {
        travel: controls!(stick: [1., 1.], throttle: true, vehicle: true, toggle_perspective: true),
        menu: press(Button::Menu),
        confirm: true,
        cancel: true,
        ..Default::default()
    };
    let start_time = session.play_time.total();
    let start_tick = session.events.tick();
    for tick in 1..=131 {
        session.step(blocked_input)?;
        assert_eq!(session.pose(), &before);
        assert!(session.menu.is_none());
        let portal = session.portal().unwrap();
        assert_eq!(portal.fade(), (tick * 2).min(255) as u8);
        assert_eq!(portal.effect_ticks(), (tick < 120).then_some(tick));
        if tick == 40 {
            assert_eq!(portal.vehicle_opacity(), 255);
        } else if tick >= 55 {
            assert_eq!(portal.vehicle_opacity(), 0);
        }
        assert_eq!(
            session.world_destination(),
            (tick == 131).then_some(World::TetheAlla)
        );
    }
    assert_eq!(session.play_time.total(), start_time + 131);
    assert_eq!(session.events.tick(), start_tick + 131);
    let departure = |cmd: &&AudioCommand| {
        matches!(
            cmd,
            AudioCommand::Sound {
                id: PORTAL_DEPARTURE_SOUND,
                ..
            }
        )
    };
    assert_eq!(session.audio().iter().filter(departure).count(), 1);
    assert!(session.change_world(session.assets.clone()).is_err());
    assert_eq!(session.pose(), &before);
    let mut assets = (*session.assets).clone();
    assets.world = World::TetheAlla;
    assets.terrain = Arc::new(terrain_at_height(TerrainSurface::Barrier, 348.));
    let mut arrival = session.change_world(Arc::new(assets))?;
    assert_eq!(arrival.pose().position.map(), [4000., 3500., 348.]);
    assert_eq!(
        arrival.pose().altitude,
        348. + parameters().flight_clearance
    );
    assert_eq!(arrival.pose().heading, std::f32::consts::PI);
    assert_eq!(arrival.pose().camera_yaw, 0.);
    assert_eq!(arrival.pose().mount, Mount::Rheairds);
    assert_eq!(arrival.events.memory().read(0x50, Width::S32)?, 1);
    assert_eq!(arrival.portal().unwrap().fade(), 255);
    assert_eq!(arrival.portal().unwrap().vehicle_opacity(), 255);
    assert!(arrival.portal().unwrap().effect_ticks().is_none());
    assert!(arrival.checkpoint().is_err());
    let arrival_state = arrival.pose().clone();
    for tick in 1..=19 {
        arrival.step(blocked_input)?;
        assert_eq!(arrival.pose(), &arrival_state);
        assert!(arrival.menu.is_none());
        assert_eq!(arrival.player_has_control(), tick == 19);
        assert_eq!(
            arrival.portal().map_or(0, Portal::fade),
            255u32.saturating_sub(tick * 16) as u8
        );
    }
    assert!(arrival.checkpoint().is_ok());
    arrival.portal_prompt()?;
    assert!(arrival.prompt().is_none());
    assert_eq!(session.world_destination(), Some(World::TetheAlla));
    Ok(())
}

#[test]
fn rheairds_descend_and_zoom_during_field_entry_and_save_a_grounded_return() -> Result<()> {
    let mut session = start(definitions())?;
    let mut on_foot = session.pose().clone();
    on_foot.altitude = 128.;
    on_foot.position = on_foot.position.translated([0., 0., on_foot.altitude])?;
    let mut slope =
        collision::tests::rectangle(TerrainSurface::Grassland, [-500.; 2], [500.; 2], 0.);
    for vertex in &mut slope.vertices {
        vertex[2] = vertex[0] + on_foot.altitude;
    }
    Arc::make_mut(&mut session.assets).terrain = Arc::new(terrain_grid(&[slope], false));
    let mut flight = on_foot.clone();
    flight.mount = Mount::Rheairds;
    flight.position = on_foot.position.translated([0., 0., 500.])?;
    flight.altitude = 1500.;
    session.travel = Travel::new(flight.clone(), session.assets.movement.clone())?;
    let vehicle = vehicle_button();
    session.step(vehicle)?;
    session.expect_entrance(1);
    assert!(session.checkpoint().is_err());
    let throttle = controls!(throttle: true);
    let enter = Input {
        travel: throttle,
        ..confirm()
    };
    timeline! {
        1, session.step(vehicle) => [
            session.prompt().is_none(), session.events.world.field_transition.is_none(),
            session.pose() => &flight, session.field_departure_fade() => None
        ];
        1, session.step(vehicle);
        1, session.step(enter);
    }
    let mut previous_altitude = flight.altitude;
    let mounted_distance = session.travel.camera_distance();
    for tick in 1..=FIELD_DEPARTURE_TICKS {
        assert!(session.events.world.field_transition.is_none());
        assert!(!session.player_has_control());
        session.step(travel_input(throttle))?;
        assert_eq!(session.pose().position, on_foot.position);
        assert_eq!(session.travel.displayed_mount(), Mount::Rheairds);
        assert!(session.pose().altitude < previous_altitude);
        previous_altitude = session.pose().altitude;
        assert!(session.travel.camera_distance() < mounted_distance);
        assert_eq!(
            session.field_departure_fade(),
            Some(tick.saturating_mul(FIELD_FADE_STEP))
        );
    }
    session.expect_field();
    let request = session.field_request();
    for _ in 0..2 {
        let entry = session.field_entry()?;
        assert_eq!(
            entry.persistent.party.unwrap().travel.overworld,
            Some(on_foot.clone())
        );
        assert!(request.operation.is_pending());
    }
    // High flight can still be descending when the field takes over.
    assert!(session.pose().altitude > on_foot.altitude);
    assert!(!session.player_has_control());
    Ok(())
}

#[test]
fn rheairds_stay_aloft_at_floating_and_automatic_field_entrances() -> Result<()> {
    use resonance_content::overworld::{EntryOverride, EntryPlacement};

    // Approach from the east (direction 0).
    for (automatic, direction, lands) in [
        (false, None, false),
        (false, Some(0), false),
        (false, Some(4), true),
        (true, None, false),
    ] {
        let mut landmarks = definitions();
        let landmark = &mut landmarks.worlds[0][0];
        landmark.automatic = automatic;
        if !automatic {
            landmark.entry_overrides.push(EntryOverride {
                direction,
                mount: Some(Mount::Rheairds),
                placement: EntryPlacement::LandmarkCenter { height: 500. },
                heading: None,
                camera_yaw: None,
            });
        }
        let mut session = start(landmarks)?;
        let mut flight = state(Mount::Rheairds);
        flight.position = flight.position.translated([20., 0., 0.])?;
        session.travel = Travel::new(flight, parameters())?;
        let altitude = session.pose().altitude;
        session.step(vehicle_button())?;
        if !automatic {
            assert!(matches!(
                session.prompt(),
                Some(Prompt::Enter { direction: 0, .. })
            ));
            session.step(confirm())?;
        }
        if lands {
            assert_eq!(session.pose().mount, Mount::Foot);
            assert!(session.field_departure_fade().is_some());
            continue;
        }
        assert_eq!(session.pose().mount, Mount::Rheairds);
        assert_eq!(session.field_request().map, FieldKey::new("fields/test")?);
        assert!(session.field_departure_fade().is_none());
        assert_eq!(session.pose().altitude, altitude);
    }
    Ok(())
}

#[test]
fn entering_a_field_on_noishe_dismounts_during_the_fade_and_returns_on_foot() -> Result<()> {
    let mut session = start(definitions())?;
    let mut rider = session.pose().clone();
    rider.mount = Mount::Noishe;
    let region = session.assets.rules.area(rider.world, rider.position);
    session
        .events
        .world
        .event_flags
        .insert(900 + u16::from(region));
    session.travel = Travel::new(rider, session.assets.movement.clone())?;

    session.idle()?;
    session.expect_entrance(1);
    timeline! {
        1, session.step(cancel()) => [session.pose().mount => Mount::Noishe, session.field_departure_fade() => None];
        1, session.idle();
    }
    let cues = session.step(confirm())?;
    assert!(cues.iter().any(|cue| matches!(
        cue,
        travel::Cue::Animation {
            mounting: false,
            ..
        }
    )));
    assert_eq!(session.pose().mount, Mount::Foot);
    let mounted_distance = session.travel.camera_distance();
    let initial_angle = session.camera.angle();
    let on_foot = session.pose().clone();
    for fade in (0..=248).step_by(8) {
        assert_eq!(session.field_departure_fade(), Some(fade));
        assert!(session.events.world.field_transition.is_none());
        assert!(!session.player_has_control());
        assert_eq!(session.travel.displayed_mount(), Mount::Noishe);
        session.step(travel_input(
            controls!(stick: [1., 0.], toggle_noishe: true),
        ))?;
        assert_eq!(session.pose(), &on_foot);
        assert!(session.travel.camera_distance() < mounted_distance);
    }
    assert_ne!(session.camera.angle(), initial_angle);
    let distances = &session.assets.movement.camera_distances;
    assert_eq!(
        session.travel.camera_distance(),
        distances.for_view(on_foot.alternate_perspective)[0]
    );
    for _ in 0..3 {
        assert_eq!(session.field_departure_fade(), Some(255));
        assert!(session.events.world.field_transition.is_none());
        session.idle()?;
    }
    let request = session.field_request();
    assert_eq!(request.map, FieldKey::new("fields/test")?);
    let returned = Session::return_from_field(
        session.assets.clone(),
        &WorldTransition {
            target: WorldTarget::Landmark {
                key: location(1),
                direction: 0,
            },
            operation: request.operation.clone(),
        },
        session.field_entry()?.persistent,
        session.play_time,
    )?;
    assert_eq!(returned.travel.checkpoint()?.mount, Mount::Foot);
    Ok(())
}

#[test]
fn keyed_landmark_tasks_and_travel_music_share_the_prepared_world() -> Result<()> {
    use crate::overworld::{Prepared, scripts::Programs};
    use resonance_content::overworld::landmarks::LocationEvent;

    let mut data = definitions();
    let mut camp = data.worlds[0][0].clone();
    camp.key = location(999);
    camp.event = Some(LocationEvent::Task {
        function: "camp::enter".into(),
    });
    let (_root, library) = library_with(|root| {
        write(root, &camp.key.entry_path(), &camp.definition)?;
        let song = json!({"file":"audio/music/camp/theme.flac"});
        write(root, "audio/music/camp/music.jsonc", &song)
    })?;
    data.worlds[0].push(camp);
    let initial = start_in(data, &library)?;
    let mut package = super::super::package::test_prepared(&initial.assets)?;
    let rules = r#"script field;
        use game::world; use game::audio; use game::native;
        asset Theme: audio::Music = "audio/music/camp";
        pub fn music(mount: i32, bank: i32) -> audio::Music {
            if mount == 0 { return Theme; }
            return native::world::music(2);
        }
        pub fn refresh() {}
        pub fn on_enter(world: i32) {}
        pub fn records_visit(location: world::Location) -> bool { return false; }
        pub fn terrain_variants(world: i32) {}
    "#;
    for bonus in [0, 10] {
        let task = format!(
            r#"script field;
            use game::world;
            state octant: i32 = 0;
            pub task enter(location: world::Location, direction: i32) {{ octant = direction + {bonus}; }}
        "#
        );
        let sources = std::collections::BTreeMap::from([
            ("world::rules".into(), rules.into()),
            ("camp".into(), task),
        ]);
        let native = (*initial.assets.program).clone();
        let programs = Programs::prepare(native, &package.definition.landmarks, &sources)?;
        package = Prepared::with_scripts(
            package.definition,
            package.files,
            package.resources,
            programs,
            Default::default(),
        )?;
        let persistent = initial.events.persistent_state()?;
        let assets = package.assets(initial.assets.world, &persistent)?;
        let mut scene = enter(assets, state(Mount::Foot), persistent)?;
        let commands = &scene.events.world.audio_commands;
        assert!(commands.iter().any(|cmd| matches!(cmd,
            AudioCommand::Named(NamedAudioCommand::Music { music, .. }) if music.as_str() == "audio/music/camp")));
        assert!(scene.events.enter_landmark(&location(999), 6)?);
        scene.events.step()?;
        assert_eq!(
            scene.events.world.script_state["camp::octant"],
            (6 + bonus).into()
        );
        assert!(scene.events.enter_landmark(&location(1), 2)?);
    }
    Ok(())
}

#[test]
fn discovery_rewards_only_once_and_checkpoint_preserves_mount_and_flags() -> Result<()> {
    let mut landmarks = definitions();
    landmarks.worlds[0][62].reward_item = Some(item(2));
    for entry in landmarks.worlds.iter_mut().flatten() {
        entry.required_character = None;
    }
    landmarks.worlds[0][62].position = [3200., 3200.];
    landmarks.worlds[0][62].marker = Marker::FieldPoint;
    let mut session = start(landmarks)?;
    // Move town 1 away from the player's position to reach the discovery.
    let mut definitions = (*session.assets.landmarks).clone();
    definitions.worlds[0][0].position = [6000., 3200.];
    session.locations = Locations::from_test_data(definitions)?;
    session.step(steer([1., 0.]))?;
    assert_eq!(session.travel.speed(), 0.);
    assert_eq!(session.discovery().map(|(key, _)| key), Some(&location(63)));
    session.expect_item(2, true);
    timeline! {
        1, session.step(confirm());
        1, session.idle() => [
            session.prompt().is_none(), session.discovery().is_none(),
            session.party().items.get(&item(2)) => Some(&1)
        ];
    }
    let saved = session.checkpoint()?;
    let encoded = serde_json::to_string(&saved)?;
    let decoded = serde_json::from_str(&encoded)?;
    let restored = restore(session.assets.clone(), decoded)?;
    assert_eq!(restored.pose(), saved.state()?);
    let visited = &restored.party().travel.visited_locations;
    assert!(visited.contains(&location(63)));
    assert_eq!(restored.play_time.total(), 3);
    Ok(())
}

#[test]
fn guidepost_sets_all_regional_flags_and_full_inventory_retains_discovery() -> Result<()> {
    let mut data = definitions();
    data.worlds[0][0].reward_item = Some(item(2));
    let mut session = start(data)?;
    Arc::make_mut(&mut session.locations.definitions).worlds[0][0].interaction =
        Interaction::Blocked;
    session.idle()?;
    assert!(session.prompt().is_none());
    Arc::make_mut(&mut session.locations.definitions).worlds[0][0].interaction =
        Interaction::Active;
    for (count, received) in [(20, false), (19, true)] {
        let party = session.party_mut();
        party.items.insert(item(2), count);
        session.idle()?;
        session.expect_item(2, received);
        let party = session.party();
        assert_eq!(
            party.travel.visited_locations.contains(&location(1)),
            received
        );
        let appearance = session.locations.appearance_at(1);
        assert_eq!(appearance.interaction == Interaction::Disabled, received);
        session.step(confirm())?;
    }
    let mut landmarks = definitions();
    landmarks.worlds[0][0].guidepost = Some(Guidepost {
        name: "Region".into(),
        discovery_flag: std::num::NonZeroU16::new(900).unwrap(),
        unlock_flags: vec![std::num::NonZeroU16::new(901).unwrap()],
    });
    let mut session = start(landmarks)?;
    session.idle()?;
    assert_eq!(
        session.prompt(),
        Some(&Prompt::Guidepost {
            name: "Region".into()
        })
    );
    assert_eq!(session.events.world.event_flags, [900, 901].into());
    session.step(confirm())?;
    session.idle()?;
    assert!(session.prompt().is_none());
    assert!(session.events.world.field_transition.is_none());
    Ok(())
}

#[test]
fn field_return_is_prepared_without_consuming_the_fields_pending_operation() -> Result<()> {
    let session = start(definitions())?;
    let mut persistent = session.events.persistent_state()?;
    let mut previous = session.pose().clone();
    previous.mount = Mount::Noishe;
    persistent.party.as_mut().unwrap().travel.overworld = Some(previous.clone());
    let field_request = |landmark: i32, persistent: PersistentState| -> Result<EventRuntime> {
        let program = decode_program(script! { ChangeField(3000, landmark, 123, -456, 0); })?;
        let (world, memory) = persistent.into_world();
        EventRuntime::with_state(program, session.assets.resources.clone(), world, memory)
    };
    let return_to_world = |request: &WorldTransition, progress| {
        Session::return_from_field(
            session.assets.clone(),
            request,
            progress,
            Default::default(),
        )
    };
    let field = field_request(1, persistent)?;
    let request = field.world.world_transition.as_ref().unwrap();
    let mut wrong_world = request.clone();
    wrong_world.target = WorldTarget::Landmark {
        key: location(257),
        direction: 0,
    };
    assert!(return_to_world(&wrong_world, field.persistent_state()?).is_err());
    assert!(request.operation.is_pending());
    let party = field.world.party.as_ref().unwrap();
    assert_eq!(party.travel.overworld.as_ref(), Some(&previous));
    let returned = return_to_world(request, field.persistent_state()?)?;
    assert_eq!(returned.pose().mount, Mount::Noishe);
    let point = returned.pose().position.map();
    assert_eq!(
        point[0],
        3200. + session.assets.landmarks.worlds[0][0].radius + 100.
    );
    assert_eq!(point[1], 3200.);
    assert!(request.operation.is_pending());
    assert!(field.world.world_transition.is_some());

    let mut resume_pose = previous.clone();
    resume_pose.position = Position::from_map([4500., 4500., 0.])?;
    resume_pose.heading = 0.75;
    resume_pose.camera_yaw = 1.25;
    let mut persistent = field.persistent_state()?;
    persistent.party.as_mut().unwrap().travel.overworld = Some(resume_pose.clone());
    let resume_field = field_request(0, persistent)?;
    let resume = resume_field.world.world_transition.as_ref().unwrap();
    assert_eq!(resume.target, WorldTarget::Resume);
    let resumed = return_to_world(resume, resume_field.persistent_state()?)?;
    assert_eq!(resumed.pose(), &resume_pose);
    assert!(resume.operation.is_pending());
    let mut missing_return = resume_field.persistent_state()?;
    missing_return.party.as_mut().unwrap().travel.overworld = None;
    let error = return_to_world(resume, missing_return)
        .err()
        .expect("resume without saved travel must fail");
    assert!(
        error
            .to_string()
            .contains("world resume has no saved location"),
        "{error:#}"
    );
    assert!(resume.operation.is_pending());
    assert!(request.operation.is_pending());
    assert_eq!(
        resume_field.world.party.as_ref().unwrap().travel.overworld,
        Some(resume_pose)
    );
    Ok(())
}

#[test]
fn restored_play_time_unlocks_overworld_skits_as_exploration_continues() -> Result<()> {
    const REQUIRED_SECONDS: u64 = 18 * 60 * 60;
    let key = skit_data::Key::new("skits/time-to-talk")?;
    let (_source, namespace) = library_with(|root| {
        write(
            root,
            &key.entry_path(),
            &json!({
                "title":"Time to talk", "script":"skits/time-to-talk/scenario.sym",
                "notification":{"trigger":"exploration","condition":{"range":{
                    "value":"played_seconds","min":REQUIRED_SECONDS
                }}}
            }),
        )?;
        write(root, skit_data::BINDINGS, &json!({"788":key}))
    })?;
    let mut session = start_in(definitions(), &namespace)?;
    session.move_to(4000., 4000.)?;
    let mut checkpoint = session.checkpoint()?;
    checkpoint.played_ticks = (REQUIRED_SECONDS - 1) * 60;
    let mut session = restore(session.assets.clone(), checkpoint.clone())?;
    assert_eq!(session.events.world.played_ticks, checkpoint.played_ticks);
    for _ in 0..60 * 60 {
        session.idle()?;
        assert_eq!(session.events.world.played_ticks, session.play_time.total());
        if session.skits.prompt().is_some() {
            break;
        }
    }
    assert!(session.play_time.total() >= REQUIRED_SECONDS * 60);
    assert_eq!(session.skits.prompt().map(|prompt| prompt.key), Some(&key));
    let checkpoint = session.checkpoint()?;
    let restored = restore(session.assets.clone(), checkpoint.clone())?;
    assert_eq!(restored.events.world.played_ticks, checkpoint.played_ticks);
    Ok(())
}

#[test]
fn event_only_skit_suspends_world_and_returns_progress_once() -> Result<()> {
    let key = skit_data::Key::new("skits/event-scene")?;
    let source = "script scenario;
        events { entry entry; }
        pub task entry() {
            native::set_event_bit(42);
            native::adjust_party_vitals(0);
            native::yield_command(0, 2);
            end;
        }";
    let (_source, namespace) = library_with(|root| {
        write(
            root,
            &key.entry_path(),
            &json!({
                "title":"Event scene", "script":"skits/event-scene/scenario.sym", "allow_skip":true
            }),
        )?;
        write(root, skit_data::BINDINGS, &json!({"450":key}))?;
        crate::skit::tests::write_script(root, "skits/event-scene/scenario.sym", source)
    })?;
    let mut session = start_in(definitions(), &namespace)?;
    let prepared =
        crate::skit::tests::load_selected(&namespace, session.events.resources(), &key, None)?;
    let settings = &mut session.party_mut().settings.preferences;
    settings.event_voiceover = false;
    settings.volumes.music = 80;
    session
        .events
        .world
        .queue_skit(key.clone(), true, false)
        .map_err(anyhow::Error::msg)?;
    assert!(session.pending_skit().is_some());
    let mut expected = resonance_events::GameplayRandom::new(41);
    session.events.world.gameplay_random = expected;
    for _ in &session.party().members {
        expected.next_u32(); // Rest rerolls each member's luck.
    }
    session.activate_skit(prepared)?;
    let skit = session.active_skit.as_ref().unwrap();
    assert_eq!(skit.title, "Event scene");
    assert!(skit.events.resources().menu_data.is_some());
    assert!(session.checkpoint().is_err());
    let skit = session.active_skit.as_mut().unwrap();
    skit.events.set_global(16, 999)?;
    let parent_tick = session.events.tick();
    let position = session.pose().position;
    let mut storage = PredictionBuffer::new()?;
    for _ in 0..4 {
        let input = steer([1., 0.]);
        let flags = session.events.world.event_flags.clone();
        let next = predict_repeatedly(&session, &mut storage, input)?;
        assert_eq!(session.events.world.event_flags, flags);
        assert_eq!(session.events.tick(), parent_tick);
        timeline! {
            1, session.step(input) => [
                session.active_skit.is_some() => next.active_skit.is_some(),
                session.events.world.event_flags => next.events.world.event_flags,
                session.events.memory().read(0x40, Width::S32)? => next.events.memory().read(0x40, Width::S32)?
            ];
        }
        if session.active_skit.is_none() {
            break;
        }
    }
    assert!(session.active_skit.is_none());
    assert_eq!(session.events.world.played_ticks, session.play_time.total());
    assert!(session.play_time.total() > 0);
    assert_eq!(session.events.tick(), parent_tick);
    assert_eq!(session.pose().position, position);
    assert_eq!(session.events.memory().read(0x40, Width::S32)?, 999);
    assert!(session.events.world.event_flags.contains(&42));
    assert_eq!(session.events.world.gameplay_random, expected);
    assert_eq!(session.party().viewed_skits, [key].into());
    let stops = session
        .audio()
        .iter()
        .filter(|command| matches!(command, AudioCommand::StopVoice));
    assert_eq!(stops.count(), 1);
    let music: Vec<_> = session
        .audio()
        .iter()
        .filter_map(|command| match command {
            AudioCommand::MusicVolume { volume, .. } => Some(*volume),
            _ => None,
        })
        .collect();
    assert_eq!(music, [40, 127]);
    assert!(session.checkpoint().is_ok());
    Ok(())
}

#[test]
fn cinematic_completion_preserves_return_pose_and_publishes_each_destination_once() -> Result<()> {
    use resonance_content::overworld::document::cinematics::{
        Completion, CompletionEffect, Key, Presentation,
    };
    let cinematic_key = |id| Key::new(format!("world/cinematics/test-{id}")).unwrap();
    let completion = |id| Completion {
        effects: match id {
            516 => vec![CompletionEffect::SetGlobal {
                index: 20,
                value: 1,
            }],
            518 => vec![CompletionEffect::SetReturnMount {
                mount: Mount::Rheairds,
            }],
            _ => vec![],
        },
        next: (id == 516).then(|| cinematic_key(517)),
    };
    let (_source, namespace) = library_with(|root| {
        let scenes = (513..=526).map(|id| {
            let scene = json!({
                "world":"sylvarant", "camera":"world/test-camera.glb",
                "presentation":{"fade":{"white":false,"end_rate":8},"actors":{}},
                "actors":{"1":super::super::landmarks::tests::marker(0, 1)},
                "completion":completion(id)
            });
            (id, cinematic_key(id), scene)
        });
        catalogue(
            root,
            resonance_content::overworld::document::cinematics::BINDINGS,
            scenes,
        )
    })?;
    for id in 513..=526 {
        let source = start_in(definitions(), &namespace)?;
        let saved = source.travel.checkpoint()?;
        let mut persistent = source.events.persistent_state()?;
        persistent.party.as_mut().unwrap().travel.overworld = Some(saved.clone());
        let following = if id == 518 {
            SceneDestination::Landmark {
                key: location(271),
                direction: 0,
            }
        } else {
            SceneDestination::Field {
                field: FieldKey::new("fields/test")?,
                position: [10., 20., 30.],
                heading: 90.,
            }
        };
        let mut issuer = resonance_events::GameWorld::default();
        issuer
            .request_world_target(
                WorldTarget::Cinematic {
                    key: cinematic_key(id),
                    original: Some(id),
                    following: following.clone(),
                },
                &source.assets.resources,
            )
            .map_err(anyhow::Error::msg)?;
        let source_scene = namespace
            .catalogue::<Presentation>()?
            .get(&cinematic_key(id))?;
        let definition = Arc::new(resonance_content::overworld::Cinematic {
            world: source_scene.world,
            return_state: source_scene.return_state.clone(),
            sky: source_scene.sky,
            camera_shake: source_scene.camera_shake,
            completion: source_scene.completion.clone(),
            presentation: source_scene.presentation.clone(),
            camera: resonance_content::camera_motion::CameraMotion::from_keys(&[
                resonance_content::CameraKey::looking_at(0., [0., -500., 300.], [0.; 3]),
                resonance_content::CameraKey::looking_at(60., [100., -500., 300.], [100., 0., 0.]),
            ])?,
            actors: Default::default(),
            dialogue: source_scene.dialogue.clone(),
        });
        let prepared = super::super::package::test_prepared(&source.assets)?;
        let mut movie = Session::play_cinematic(
            &prepared,
            issuer.world_transition.as_ref().unwrap(),
            definition,
            persistent,
            source.play_time,
        )?;
        assert!(movie.checkpoint().is_err());
        let interrupt = Input {
            travel: controls!(stick: [1., 1.], toggle_noishe: true, toggle_perspective: true, cycle_map: true),
            confirm: true,
            menu: press(Button::Menu),
            ..Default::default()
        };
        timeline! {
            60, movie.step(interrupt) => [
                movie.cinematic.as_ref().unwrap().camera().position[0] => 50.,
                movie.events.world.played_ticks => source.play_time.total() + 60,
                movie.play_time.total() => movie.events.world.played_ticks,
                movie.menu.is_none(), !movie.player_has_control(),
                movie.party().travel.overworld.as_ref() => Some(&saved)
            ];
            150, movie.idle();
        }
        let operation = match id {
            516 => {
                let request = movie.events.world.world_transition.as_ref().unwrap();
                assert_eq!(
                    request.target,
                    WorldTarget::Cinematic {
                        key: cinematic_key(517),
                        original: None,
                        following
                    }
                );
                assert_eq!(movie.events.memory().read(0x50, Width::S32)?, 1);
                &request.operation
            }
            518 => {
                let request = movie.events.world.world_transition.as_ref().unwrap();
                assert_eq!(
                    request.target,
                    WorldTarget::Landmark {
                        key: location(271),
                        direction: 0
                    }
                );
                let state = movie.party().travel.overworld.as_ref().unwrap();
                assert_eq!(state.mount, Mount::Rheairds);
                assert_eq!(state.position, saved.position);
                &request.operation
            }
            _ => {
                movie.expect_field();
                let request = movie.field_request();
                let party = movie.field_entry()?.persistent.party.unwrap();
                assert_eq!(party.travel.overworld.as_ref(), Some(&saved));
                &request.operation
            }
        }
        .clone();
        let tick = movie.events.tick();
        timeline! { 120, movie.idle() => [movie.events.tick() => tick, operation.is_pending()]; }
        movie.events.cancel();
        assert_eq!(
            operation.progress().outcome,
            Some(resonance_events::Outcome::Cancelled)
        );
    }
    Ok(())
}

#[test]
fn speculative_world_updates_reuse_slots_and_leave_motion_rng_and_menus_committed() -> Result<()> {
    let mut session = start(definitions())?;
    let mut storage = PredictionBuffer::new()?;
    for tick in 0..120 {
        let input = steer([if tick % 40 < 20 { 0.25 } else { -0.25 }, 0.]);
        let position = session.pose().position;
        let rng = session.events.world.random_state;
        let next = predict_repeatedly(&session, &mut storage, input)?;
        assert_eq!(session.pose().position, position);
        assert_eq!(session.events.world.random_state, rng);
        timeline! {
            1, session.step(input) => [
                session.pose().position => next.pose().position, session.pose().heading => next.pose().heading,
                session.events.world.random_state => next.events.world.random_state,
                session.events.world.event_flags => next.events.world.event_flags
            ];
        }
    }
    Ok(())
}
