use super::*;
use crate::common::scene::Scene;
use crate::field::{
    PredictionBuffer,
    tests::{empty_program, press, timeline},
};
use crate::menu::script::UiState;
use crate::menu_fixture::{self, write};
use crate::overworld::{Portal, Position, World};
use crate::overworld::{Prepared, scripts::Programs};
use crate::overworld::{
    landmarks::tests::{
        arena, catalogue, character, definitions, formation, item, library, library_with, location,
        pool,
    },
    travel::tests::{animation_token, controls, parameters, state, tile},
};
use crate::{
    bytecode::{decode, scenario},
    commands::commands,
    scene::{checkpoints, scene, scenes},
};
use resonance_content::field::document::Key as FieldKey;
use resonance_content::overworld::{Guidepost, Interaction, Marker};
use resonance_content::overworld::{Landmarks, TerrainSurface, landmarks::LocationEvent};
use resonance_content::skit::document as skit_data;
use resonance_events::Fork;
use resonance_events::input::Button;
use resonance_events::{
    AudioCommand, NamedAudioCommand, SceneDestination, WorldTarget, WorldTransition,
    battle::{DefeatPolicy, Encounter, Outcome},
};
use serde_json::json;
use symphonia_constants::{ItemId, StoryFlag};

mod landmark_menus;

scenes! {
    player_menu_opening_failure_keeps_world_control_and_travel_audio(session) {
        start start(definitions())?;
        let broken = crate::menu::script::test_controller(
            "main", "roster::present(main_state::Mode::Commands, true);", "ui::select_character(-1);",
        )?;
        run: session.menu_scripts(Arc::new(broken)), session.world_mut().audio_commands.clear(), session.open_menu()?;
        now: session.menu.is_none() && session.player_has_control(),
            session.assets.menu.files.diagnostics().has_errors(),
            matches!(session.audio(), [AudioCommand::Sound { id, .. }]
                if *id == symphonia_constants::ServiceCue::Error.raw());
    }

    item_statistics_survives_world_menu_reopening_and_host_transfer(session) {
        setup { const STATISTICS: &str = "menu::item_state::statistics"; }
        start start(definitions())?;
        let mut memory = UiState::default();
        run: memory.retain(STATISTICS, 1), session.set_menu_memory(memory.clone()), session.open_menu()?;
        let menu = session.menu.as_mut().unwrap();
        run: assert_eq!(menu.ui.get(STATISTICS, -1), 1),
            menu.ui.retain(STATISTICS, 0), menu.ui.set("test.transient", 5), session.set_menu_memory(memory);
        let menu = session.menu.as_mut().unwrap();
        run: assert_eq!(menu.ui.get(STATISTICS, -1), 0), menu.closed = true;
        after(1): session.menu.is_none(), session.menu_memory().get(STATISTICS, -1) => 0;
        run: session.open_menu()?;
        let menu = session.menu.as_ref().unwrap();
        now: menu.ui.get(STATISTICS, -1) => 0, menu.ui.get("test.transient", -1) => -1;
    }
}

fn start(landmarks: Landmarks) -> Result<Session> {
    start_in(landmarks, &library())
}

fn start_in(
    mut landmarks: Landmarks,
    namespace: &resonance_content::library::Library,
) -> Result<Session> {
    let menu =
        crate::menu::Resources::load(menu_fixture::files(namespace)?)?.with_stock_scripts()?;
    let mut party = Party::new(&menu.session, Default::default())?;
    party.travel.saved_formation = vec![character(1)];
    landmarks.worlds[0][0].position = [3200., 3200.];
    landmarks.worlds[0][0].interaction = Interaction::Active;
    // Main ends. Landmark 1 requests field 100 at [10,20,30], heading 90.
    let entrance = commands!(ChangeField(100, 10, 20, 30, 90));
    let program = decode(scenario(&commands!(), &[(1, 1, &entrance)]))?;
    let package = super::super::package::test_package(landmarks, menu, program)?;
    package.start(
        state(Mount::Foot),
        PersistentState::new(party),
        Default::default(),
    )
}

/// Change authored collision before travel selects its actual map.
fn set_floor(
    package: &mut Prepared,
    world: World,
    groups: Vec<resonance_content::field::CollisionGroup>,
) {
    Arc::make_mut(&mut Arc::make_mut(&mut package.definition).worlds)[world.index()][0]
        .base
        .collision = collision::Mesh::new(&groups).unwrap();
}

fn staged(landmarks: Landmarks) -> Result<(Prepared, PersistentState)> {
    let source = start(landmarks)?;
    let progress = source.events.persistent_state()?;
    Ok((source.assets, progress))
}

fn skip_battle(events: &mut EventRuntime) -> Result<bool> {
    events.skip_battle_as_victory().map_err(anyhow::Error::msg)
}

impl Session {
    fn menu_scripts(&mut self, scripts: Arc<crate::menu::script::Catalog>) {
        self.assets.menu.set_scripts(scripts);
    }

    fn mount(&mut self, pose: travel::State) -> Result<()> {
        self.travel = Travel::new(pose, self.assets.movement.clone())?;
        Ok(())
    }

    fn entered(&self, package: &Prepared) -> Result<Session> {
        package.start(
            state(Mount::Foot),
            self.events.persistent_state()?,
            Default::default(),
        )
    }

    fn pose(&self) -> &travel::State {
        self.travel.state()
    }

    #[track_caller]
    fn field_request(&self) -> &resonance_events::FieldTransition {
        self.world().field_transition.as_ref().unwrap()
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

// Button edges and continuous travel axes are sampled in the same frame.
macro_rules! input {
    ($button:ident $(; $travel:expr)?) => {
        Input { $button: true, $(travel: $travel,)? ..Default::default() }
    };
    (travel: $travel:expr) => { Input { travel: $travel, ..Default::default() } };
}

fn steer(stick: [f32; 2]) -> Input {
    input!(travel: controls!(stick: stick))
}

#[track_caller]
fn predict_repeatedly(
    session: &Session,
    storage: &mut PredictionBuffer,
    input: Input,
) -> Result<Session> {
    crate::field::tests::predict_repeatedly(|| {
        storage.execute(|| {
            let mut next = session.fork(&mut Default::default());
            next.step(input)?;
            Ok(next)
        })?
    })
}

scenes! {
    forced_noishe_dismount_rejects_carried_motion_into_a_blocked_landmark(session) {
        setup {
            let (mut assets, progress) = staged(definitions())?;
            let definition = Arc::make_mut(&mut assets.definition);
            Arc::make_mut(&mut definition.landmarks).worlds[0][0].interaction = Interaction::Blocked;
            // The entrance extends to x=3330. Noishe could carry us more than one
            // maximum Foot step inside it, leaving every attempt to escape rejected.
            let previous = Position::from_map([3331., 3200., 0.])?;
            let pose = travel::State { position: previous, ..state(Mount::Noishe) };
        }
        start assets.start(pose, progress, Default::default())?;
        send(steer([-1., 0.])): session.pose().mount => Mount::Foot, session.pose().position => previous,
            !session.player_has_control(), session.prompt().is_none();
    }

    automatic_menu_close_retires_compiler_context_and_preserves_caller(session) {
        start start(definitions())?;
        let mut memory = symphonia_script::vm::Memory::default();
        let transient = symphonia_script::COMPILER_TRANSIENT_BYTE;
        run: memory.write(transient, Width::S8, 5)?, memory.write(0x20, Width::S32, 1234)?,
            memory.write(0x800, Width::S32, 789)?;
        let resources = session.events.resources().clone();
        let world = std::mem::take(&mut session.events.world);
        run: session.events = scene! {
            from world; using resources; memory: memory; linked: empty_program(); => attempt
        }?;
        let mut menu = crate::menu::Menu::new(crate::menu::Page::Main, None, false);
        run: menu.closed = true, session.menu = Some(menu);
        after(1): session.menu.is_none(), session.events.memory().read(transient, Width::S8)? => 0,
            session.read_i32(0x20) => 1234, session.read_i32(0x800) => 789;
    }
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
        let (mut assets, mut persistent) = staged(landmarks)?;
        set_floor(&mut assets, world, tile(TerrainSurface::Barrier, 0.));
        persistent.memory.write(0x40, Width::S32, 22905000)?;
        let mut state = state(Mount::Rheairds);
        state.world = world;
        state.position = Position::from_map([3200. + radius + margin + 1., 3200., 0.])?;
        let mut session = assets.start(state, persistent, Default::default())?;
        assert_eq!(session.pose().altitude, 300.);

        let strafe = |x| input!(travel: controls!(secondary: [x, 0.]));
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
        session = checkpoint.restore(&assets)?;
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
        let mut session = assets.start(state.clone(), persistent, Default::default())?;
        timeline! { 3, session.idle(), each [session.locations.visible_camps() => [expected]]; }
        let checkpoint = serde_json::to_vec(&session.checkpoint()?)?;
        let restored = serde_json::from_slice::<Checkpoint>(&checkpoint)?.restore(&assets)?;
        assert_eq!(restored.locations.visible_camps(), [expected]);
        persistent = restored.events.persistent_state()?;

        // Visiting Tethe'alla must preserve the Sylvarant camp.
        let other_state = State {
            world: World::TetheAlla,
            ..state.clone()
        };
        let other = assets.start(other_state, persistent, Default::default())?;
        assert_eq!(other.locations.visible_camps(), [expected]);
        persistent = other.events.persistent_state()?;
    }
    Ok(())
}

#[test]
fn temporary_battle_bypass_resumes_world_and_scripted_encounters_as_victories() -> Result<()> {
    let mut session = start(definitions())?;
    session.touch(94)?;
    let request = session
        .events
        .world
        .battle_request
        .as_ref()
        .unwrap()
        .clone();
    observe!(
        skip_battle(&mut session.events)?,
        request.operation.battle_outcome().map_err(anyhow::Error::msg)? => Some(Outcome::Victory),
    );
    session.idle()?;
    session.expect_item(ItemId::SoulEater.raw(), true);
    session.step(input!(confirm))?;
    assert!(session.player_has_control());
    assert!(session.battle.is_none());

    // A field script receives the same result in both native return registers,
    // then continues to its next instruction without a combat scene.
    let words = commands! {
        StartBattle(96, 5, 0, -1, 1, 2, 3, 4, 5, 0, 0, 0),
        // The resumed field caller mutes the battle transition before the
        // combat owner restores the retained track (Tower of Salvation).
        SetAudioFade(0, 0, 1)
    };
    // This callback shares its first instruction with the program entry.
    let program = decode(scenario(&[], &[(0, 0, &words)]))?;
    let mut events = scene! {
        state: input_enabled = true, party = session.world_mut().party.take();
        using session.assets.resources.clone(); linked: program;
        => attempt
    }?;
    let request = events.world.battle_request.as_ref().unwrap().clone();
    assert!(!events.player_has_control());
    events.step()?;
    observe!(
        request.is_pending(),
        skip_battle(&mut events)?,
        !skip_battle(&mut events)?
    );
    events.step()?;
    assert!(events.player_has_control());
    use AudioCommand::MusicVolume;
    let audio = events.world.audio_commands.as_slice();
    assert!(
        matches!(
            audio,
            [
                MusicVolume {
                    volume: 0,
                    duration_ticks: 1
                },
                MusicVolume {
                    volume: 127,
                    duration_ticks: 0
                }
            ]
        ),
        "a skipped battle restores music once: {audio:?}"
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
        let reward = item(ItemId::SoulEater.raw());
        assert_eq!(
            battle.reward.as_ref().unwrap().reward.as_ref(),
            Some(&reward)
        );
        let request = session.world_mut().battle_request.take().unwrap();
        assert_eq!(
            (request.setup.encounter.clone(), request.setup.arena.clone()),
            (Encounter::Formation(formation(96)), arena(5))
        );
        assert_eq!(request.setup.defeat, DefeatPolicy::GameOver);
        assert_eq!(
            session.battle.as_ref().unwrap().operation.id(),
            request.id()
        );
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
        observe!(session.battle.is_none(), session.events.tick() => tick);
        let won = outcome == Outcome::Victory;
        let party = session.party();
        assert_eq!(party.items.get(&reward).copied(), won.then_some(1));
        assert_eq!(party.found_items.contains(&reward), won);
        for flag in [
            StoryFlag::SandWormSoulEaterRewardReceived.raw(),
            StoryFlag::SoulEaterDevilsArmObtained.raw(),
        ] {
            assert_eq!(session.world().event_flags.contains(&flag), won);
        }
        if won {
            session.expect_item(ItemId::SoulEater.raw(), true);
            assert!(!session.player_has_control());
            session.idle()?;
            assert_eq!(session.party().items[&reward], 1);
            session.step(input!(confirm))?;
        }
        assert!(session.prompt().is_none());
        assert!(session.player_has_control());
        let checkpoint = session.checkpoint()?;
        observe!(checkpoint.state()? => &position, checkpoint.progress.party.gald => 345);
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
    let request = old.world_mut().battle_request.take().unwrap();
    old.events.cancel();
    assert!(request.complete(Outcome::Victory).is_err());
    assert!(request.operation.battle_outcome().is_err());
    let mut next = start(definitions())?;
    next.begin_battle(Encounter::Pool(pool(1)), arena(2), None)?;
    let fresh = next.events.world.battle_request.as_ref().unwrap().clone();
    assert_ne!(request.id(), fresh.id());
    assert!(fresh.is_pending());
    drop(next);
    assert!(fresh.complete(Outcome::Victory).is_err());
    Ok(())
}

scenes! {
    view_controls_obey_prompt_event_and_battle_ownership(session) {
        start start(definitions())?;
        let input = input!(travel: controls!(toggle_perspective: true, cycle_map: true));
        run: session.prompt = Some(Prompt::Guidepost { name: "Locked".into() });
        let before = session.pose().clone();
        send(input): session.pose() => &before;
        run: session.prompt = None, session.world_mut().input_enabled = false;
        send(input): session.pose() => &before;
        run: session.world_mut().input_enabled = true,
            session.begin_battle(Encounter::Pool(pool(1)), arena(2), None)?;
        send(input): session.pose() => &before;
    }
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
            session.mount(pose)?;
        } else if mount == Mount::Noishe {
            session.world_mut().event_flags.extend(900..=922);
            let cues = session.step(input!(travel: controls!(toggle_noishe: true)))?;
            let token = animation_token(&cues);
            session.travel.finish_animation(token);
            session.poll(
                60,
                |s| s.travel.player_has_control(),
                |s, _| s.send(Input::default()),
            );
        }
        let position = session.pose().position;
        assert!(session.encounter_symbol(position, 2).is_err());
        let accepted = session.encounter_symbol(position, 1)?;
        assert_eq!(accepted, matches!(mount, Mount::Foot | Mount::Noishe));
        if accepted {
            let request = session
                .events
                .world
                .battle_request
                .as_ref()
                .unwrap()
                .clone();
            assert_eq!(
                (request.setup.encounter.clone(), request.setup.arena.clone()),
                (Encounter::Pool(pool(1007)), arena(0))
            );
            assert!(!session.encounter_symbol(position, 0)?);
            assert_eq!(
                session.battle.as_ref().unwrap().operation.id(),
                request.id()
            );
        }
    }
    Ok(())
}

#[test]
fn field_arrivals_resolve_height_before_a_town_prompt_can_pause_travel() -> Result<()> {
    let (mut assets, progress) = staged(definitions())?;
    let town = collision::tests::rectangle(TerrainSurface::Grassland, [-400.; 2], [400.; 2], 200.);
    set_floor(&mut assets, World::Sylvarant, vec![town]);
    let mut session = assets.start(state(Mount::Foot), progress, Default::default())?;
    observe!(session.pose().position.map()[2] => 200., session.pose().altitude => 200.);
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
        let (assets, progress) = staged(landmarks)?;
        let mut flight = state(Mount::Rheairds);
        flight.world = world;
        let position = flight.position;
        let altitude = flight.altitude;
        let mut session = assets.start(flight, progress, Default::default())?;
        let cues = session.step(input!(travel: controls!(throttle: true)))?;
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
    session.mount(state(Mount::Rheairds))?;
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
    session.step(input!(cancel))?;
    session.portal_prompt()?;
    assert!(session.prompt().is_none());
    session.move_to(3501., 3200.)?;
    session.portal_prompt()?;
    session.move_to(3200., 3200.)?;
    session.portal_prompt()?;
    timeline! {
        1, session.step(input!(confirm)) => [
            session.world_destination() => None, session.portal().unwrap().fade() => 0,
            session.portal().unwrap().effect_ticks() => Some(0), !session.player_has_control(),
            session.checkpoint().is_err()
        ];
    }
    let before = session.pose().clone();
    assert!(session.portal_arrival().is_err());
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
        let portal = session.portal().unwrap();
        observe!(format_args!("portal departure {tick}");
            session.pose() => &before;
            session.menu.is_none();
            portal.fade() => (tick * 2).min(255) as u8;
            portal.effect_ticks() => (tick < 120).then_some(tick);
            session.world_destination() => (tick == 131).then_some(World::TetheAlla);
        );
        if tick == 40 {
            assert_eq!(portal.vehicle_opacity(), 255);
        } else if tick >= 55 {
            assert_eq!(portal.vehicle_opacity(), 0);
        }
    }
    assert_eq!(session.play_time.total(), start_time + 131);
    assert_eq!(session.events.tick(), start_tick + 131);
    let departure = |cmd: &&AudioCommand| matches!(cmd, AudioCommand::Sound { id, .. } if *id == PORTAL_DEPARTURE_SOUND);
    assert_eq!(session.audio().iter().filter(departure).count(), 1);
    let arrival = || crate::overworld::Entry::from_transition(&session, Some(&session));
    let mut assets = session.assets.clone();
    Arc::make_mut(&mut Arc::make_mut(&mut assets.definition).worlds)[World::TetheAlla.index()]
        .clear();
    assert!(arrival()?.start(&assets).is_err());
    assert_eq!(session.pose(), &before);
    let mut assets = session.assets.clone();
    set_floor(
        &mut assets,
        World::TetheAlla,
        tile(TerrainSurface::Barrier, 348.),
    );
    let mut arrival = arrival()?.start(&assets)?;
    observe!("arrival in Tethe'alla";
        arrival.pose().position.map() => [4000., 3500., 348.];
        arrival.pose().altitude => 348. + parameters().flight_clearance;
        arrival.pose().heading => std::f32::consts::PI;
        arrival.pose().camera_yaw => 0.;
        arrival.pose().mount => Mount::Rheairds;
        arrival.read_i32(0x50) => 1;
        arrival.portal().unwrap().fade() => 255;
        arrival.portal().unwrap().vehicle_opacity() => 255;
        arrival.portal().unwrap().effect_ticks().is_none();
        arrival.checkpoint().is_err();
    );
    let arrival_state = arrival.pose().clone();
    for tick in 1..=19 {
        arrival.step(blocked_input)?;
        observe!(format_args!("arrival tick {tick}");
            arrival.pose() => &arrival_state;
            arrival.menu.is_none();
            arrival.player_has_control() => tick == 19;
            arrival.portal().map_or(0, Portal::fade) => 255u32.saturating_sub(tick * 16) as u8;
        );
    }
    assert!(arrival.checkpoint().is_ok());
    arrival.portal_prompt()?;
    observe!(arrival.prompt().is_none(), session.world_destination() => Some(World::TetheAlla));
    Ok(())
}

#[test]
fn mounted_entrances_cancel_then_dismount_through_the_blackout_and_return_on_foot() -> Result<()> {
    for mount in [Mount::Rheairds, Mount::Noishe] {
        let flight = mount == Mount::Rheairds;
        let mut scene = start(definitions())?;
        let mut landed = scene.pose().clone();
        let mut rider = state(mount);
        if flight {
            // The first flight step must sample the slope before the zoom freezes travel.
            landed.altitude = 128.;
            landed.position = landed.position.translated([0., 0., landed.altitude])?;
            let mut slope =
                collision::tests::rectangle(TerrainSurface::Grassland, [-500.; 2], [500.; 2], 0.);
            for vertex in &mut slope.vertices {
                vertex[2] = vertex[0] + landed.altitude;
            }
            scene.terrain = Arc::new(crate::overworld::travel::tests::terrain_grid(
                &[slope],
                false,
            ));
            rider.position = landed.position.translated([0., 0., 500.])?;
            rider.altitude = 1500.;
        } else {
            let region = scene.assets.encounters.area(rider.world, rider.position);
            scene
                .world_mut()
                .event_flags
                .insert(900 + u16::from(region));
        }
        scene.mount(rider.clone())?;
        let approach = if flight {
            input!(cancel; controls!(vehicle: true))
        } else {
            Input::default()
        };
        scene.step(approach)?;
        scene.expect_entrance(1);
        assert!(scene.checkpoint().is_err());
        timeline! {
            1, scene.step(input!(cancel; controls!(vehicle: flight))) => [
                scene.prompt().is_none(), scene.world().field_transition.is_none(),
                scene.pose() => &rider, scene.field_departure_fade() => None
            ];
            1, scene.step(approach);
        }
        let cues = scene.step(input!(confirm; controls!(throttle: flight)))?;
        if !flight {
            observe!("Noishe dismount";
                cues.iter().any(|cue| matches!(cue, travel::Cue::Animation { mounting: false,.. }));
                scene.pose().mount => Mount::Foot;
            );
            landed = scene.pose().clone();
        }
        let distance = scene.travel.camera_distance();
        let angle = scene.camera.angle();
        let mut altitude = rider.altitude;
        // The entire 32-tick fade and three black updates belong to the rider.
        for tick in 0..35u8 {
            observe!(format_args!("{mount:?} departure tick {tick}");
                scene.field_departure_fade() => Some(tick.saturating_mul(8));
                scene.world().field_transition.is_none();
                !scene.player_has_control();
            );
            if !flight && tick == 32 {
                assert_ne!(scene.camera.angle(), angle);
                let distances = &scene.assets.movement.camera_distances;
                assert_eq!(
                    scene.travel.camera_distance(),
                    distances.for_view(landed.alternate_perspective)[0]
                );
            }
            if !flight && tick >= 32 {
                scene.idle()?;
                continue;
            }
            assert_eq!(scene.travel.displayed_mount(), mount);
            let input = if flight {
                controls!(throttle: true)
            } else {
                controls!(stick: [1.,0.], toggle_noishe: true)
            };
            scene.step(input!(travel: input))?;
            assert!(scene.travel.camera_distance() < distance);
            if flight {
                observe!(scene.pose().position => landed.position, scene.pose().altitude < altitude,
                    scene.travel.displayed_mount() => mount, scene.field_departure_fade() => Some((tick+1).saturating_mul(8)));
                altitude = scene.pose().altitude;
            } else {
                assert_eq!(scene.pose(), &landed);
            }
        }
        scene.expect_field();
        assert!(!scene.player_has_control());
        // High flight can still be descending when the field takes over.
        if flight {
            assert!(scene.pose().altitude > landed.altitude);
        }
        for _ in 0..2 {
            let entry = scene.field_entry()?;
            observe!(entry.persistent.story.party.unwrap().travel.overworld => Some(landed.clone()),
                scene.field_request().operation.is_pending());
        }
        if !flight {
            let target = WorldTarget::Landmark {
                key: location(1),
                direction: 0,
            };
            let returned =
                scene
                    .assets
                    .enter(&target, scene.field_entry()?.persistent, scene.play_time)?;
            assert_eq!(returned.travel.checkpoint()?.mount, Mount::Foot);
        }
    }
    Ok(())
}

scenes! {
    rheairds_stay_aloft_at_floating_and_automatic_field_entrances(session;
        (automatic, direction, lands) in [
            (false, None, false), (false, Some(0), false), (false, Some(4), true), (true, None, false),
        ]) {
        setup {
            use resonance_content::overworld::{EntryOverride, EntryPlacement};
            let mut landmarks = definitions();
            let landmark = &mut landmarks.worlds[0][0];
            landmark.automatic = automatic;
            if !automatic {
                landmark.entry_overrides.push(EntryOverride {
                    direction, mount: Some(Mount::Rheairds), heading: None, camera_yaw: None,
                    placement: EntryPlacement::LandmarkCenter { height: 500. },
                });
            }
        }
        start start(landmarks)?;
        let mut flight = state(Mount::Rheairds);
        // Approach from the east (direction 0).
        run: flight.position = flight.position.translated([20., 0., 0.])?, session.mount(flight)?;
        let altitude = session.pose().altitude;
        send(input!(cancel; controls!(vehicle: true)));
        run: if !automatic {
            assert!(matches!(session.prompt(), Some(Prompt::Enter { direction: 0, .. })));
            session.send(input!(confirm));
        };
        run: if lands {
            observe!(session.pose().mount => Mount::Foot, session.field_departure_fade().is_some());
            continue;
        };
        now: session.pose().mount => Mount::Rheairds,
            session.field_request().map => FieldKey::new("fields/test")?,
            session.field_departure_fade().is_none(), session.pose().altitude => altitude;
    }
}

#[test]
fn keyed_landmark_tasks_and_travel_music_share_the_prepared_world() -> Result<()> {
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
    let mut package = initial.assets.clone();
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
        package.menu.set_scripts(Default::default());
        package = package.with_scripts(package.menu.files.clone(), programs)?;
        let mut scene = initial.entered(&package)?;
        assert!(scene.audio().iter().any(|cmd| matches!(cmd,
            AudioCommand::Named(NamedAudioCommand::Music { music, .. }) if music.as_str() == "audio/music/camp")));
        assert!(scene.events.enter_landmark(&location(999), 6)?);
        scene.events.step()?;
        observe!(
            scene.world().script_state["camp::octant"] => (6 + bonus).into(),
            scene.events.enter_landmark(&location(1), 2)?,
        );
    }
    Ok(())
}

scenes! {
    discovery_rewards_only_once_and_checkpoint_preserves_mount_and_flags(session) {
        setup {
            let mut landmarks = definitions();
            landmarks.worlds[0][62].reward_item = Some(item(2));
            for entry in landmarks.worlds.iter_mut().flatten() { entry.required_character = None; }
            landmarks.worlds[0][62].position = [3200., 3200.];
            landmarks.worlds[0][62].marker = Marker::FieldPoint;
        }
        start start(landmarks)?;
        // Move town 1 away from the player's position to reach the discovery.
        let mut definitions = (*session.assets.landmarks).clone();
        run: definitions.worlds[0][0].position = [6000., 3200.],
            session.locations = Locations::from_test_data(definitions)?;
        send(steer([1., 0.])): session.travel.speed() => 0.,
            session.discovery().map(|(key, _)| key) => Some(&location(63));
        run: session.expect_item(2, true);
        send(input!(confirm));
        after(1): session.prompt().is_none(), session.discovery().is_none(),
            session.party().items.get(&item(2)) => Some(&1);
        let saved = session.checkpoint()?;
        let decoded = serde_json::from_str(&serde_json::to_string(&saved)?)?;
        let restored = Checkpoint::restore(decoded, &session.assets)?;
        now: restored.pose() => saved.state()?,
            restored.party().travel.visited_locations.contains(&location(63)),
            restored.play_time.total() => 3;
    }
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
        session.step(input!(confirm))?;
    }
    let mut landmarks = definitions();
    landmarks.worlds[0][0].guidepost = Some(Guidepost {
        name: "Region".into(),
        discovery_flag: std::num::NonZeroU16::new(900).unwrap(),
        unlock_flags: vec![std::num::NonZeroU16::new(901).unwrap()],
    });
    let mut session = start(landmarks)?;
    session.idle()?;
    observe!("guidepost discovery";
        session.prompt() => Some(&Prompt::Guidepost { name: "Region".into() });
        session.world().event_flags => [900, 901].into();
    );
    session.step(input!(confirm))?;
    session.idle()?;
    assert!(session.prompt().is_none());
    assert!(session.world().field_transition.is_none());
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
        let (world, memory) = persistent.into_world();
        scene! {
            from world; using session.assets.resources.clone(); memory: memory;
            main: ChangeField(3000, landmark, 123, -456, 0);
            registry: &[];
            => attempt
        }
    };
    let return_to_world = |request: &WorldTransition, progress| {
        session
            .assets
            .enter(&request.target, progress, Default::default())
    };
    let field = field_request(1, persistent)?;
    let request = field.world.world_transition.as_ref().unwrap();
    // A replacement may identify a landmark on a different continent than the active catalogue.
    let mut mismatched = session.assets.clone();
    let definitions = &mut Arc::make_mut(&mut mismatched.definition).landmarks;
    Arc::make_mut(definitions).worlds[0][0].world = World::TetheAlla;
    assert!(
        mismatched
            .enter(
                &request.target,
                field.persistent_state()?,
                Default::default()
            )
            .is_err()
    );
    let mut wrong_world = request.clone();
    wrong_world.target = WorldTarget::Landmark {
        key: location(999),
        direction: 0,
    };
    assert!(return_to_world(&wrong_world, field.persistent_state()?).is_err());
    assert!(request.operation.is_pending());
    let party = field.world.party.as_ref().unwrap();
    assert_eq!(party.travel.overworld.as_ref(), Some(&previous));
    let returned = return_to_world(request, field.persistent_state()?)?;
    assert_eq!(returned.pose().mount, Mount::Noishe);
    let point = returned.pose().position.map();
    observe!(
        point[0] => 3200. + session.assets.landmarks.worlds[0][0].radius + 100.,
        point[1] => 3200.,
        request.operation.is_pending(),
        field.world.world_transition.is_some(),
    );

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
    observe!(resumed.pose() => &resume_pose, resume.operation.is_pending());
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
    observe!(
        resume.operation.is_pending(),
        request.operation.is_pending(),
        resume_field.world.party.as_ref().unwrap().travel.overworld => Some(resume_pose),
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
    let mut session = checkpoint.clone().restore(&session.assets)?;
    assert_eq!(session.world().played_ticks, checkpoint.played_ticks);
    for _ in 0..60 * 60 {
        session.idle()?;
        assert_eq!(session.world().played_ticks, session.play_time.total());
        if session.skits.prompt(&session.events).is_some() {
            break;
        }
    }
    observe!(
        session.play_time.total() >= REQUIRED_SECONDS * 60,
        session.skits.prompt(&session.events).map(|prompt| prompt.key) => Some(&key),
    );
    let checkpoint = session.checkpoint()?;
    let restored = checkpoint.clone().restore(&session.assets)?;
    assert_eq!(restored.world().played_ticks, checkpoint.played_ticks);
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
        .world_mut()
        .queue_skit(key.clone(), true, false)
        .map_err(anyhow::Error::msg)?;
    assert!(session.pending_skit().is_some());
    let mut expected = resonance_events::GameplayRandom::new(41);
    session.world_mut().gameplay_random = expected;
    for _ in &session.party().members {
        expected.next_u32(); // Rest rerolls each member's luck.
    }
    session.activate_skit(prepared)?;
    let skit = session.active_skit.as_ref().unwrap();
    assert_eq!(skit.title, "Event scene");
    assert!(skit.events.resources().rules().is_some());
    assert!(session.checkpoint().is_err());
    let skit = session.active_skit.as_mut().unwrap();
    skit.events.set_global(16, 999)?;
    let parent_tick = session.events.tick();
    let position = session.pose().position;
    let mut storage = PredictionBuffer::new()?;
    for _ in 0..4 {
        let input = steer([1., 0.]);
        let flags = session.world().event_flags.clone();
        let next = predict_repeatedly(&session, &mut storage, input)?;
        observe!(session.world().event_flags => flags, session.events.tick() => parent_tick);
        timeline! {
            1, session.step(input) => [
                session.active_skit.is_some() => next.active_skit.is_some(),
                session.world().event_flags => next.world().event_flags,
                session.read_i32(0x40) => next.read_i32(0x40)
            ];
        }
        if session.active_skit.is_none() {
            break;
        }
    }
    assert!(session.active_skit.is_none());
    assert_eq!(session.world().played_ticks, session.play_time.total());
    assert!(session.play_time.total() > 0);
    assert_eq!(session.events.tick(), parent_tick);
    assert_eq!(session.pose().position, position);
    assert_eq!(session.read_i32(0x40), 999);
    assert!(session.world().event_flags.contains(&42));
    assert_eq!(session.world().gameplay_random, expected);
    assert_eq!(session.party().viewed_skits, [key].into());
    let mut stopped = 0;
    let mut music = Vec::new();
    for cue in session.audio() {
        match cue {
            AudioCommand::StopVoice => stopped += 1,
            AudioCommand::MusicVolume { volume, .. } => music.push(*volume),
            _ => {}
        }
    }
    assert_eq!(stopped, 1);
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
    let mut source = start_in(definitions(), &namespace)?;
    let scenes = &mut Arc::make_mut(&mut source.assets.definition)
        .visuals
        .cinematics;
    for (key, presentation) in namespace.catalogue::<Presentation>()?.iter() {
        let scene = presentation.clone().try_map(
            |_| {
                resonance_content::camera_motion::CameraMotion::from_keys(&[
                    resonance_content::CameraKey::looking_at(0., [0., -500., 300.], [0.; 3]),
                    resonance_content::CameraKey::looking_at(
                        60.,
                        [100., -500., 300.],
                        [100., 0., 0.],
                    ),
                ])
            },
            |_| Ok(Vec::new()),
        )?;
        scenes.insert(key.clone(), scene);
    }
    let saved = source.travel.checkpoint()?;
    for id in 513..=526 {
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
        let prepared = &source.assets;
        let request = issuer.world_transition.as_ref().unwrap();
        let mut movie = prepared.enter(&request.target, persistent, source.play_time)?;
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
                movie.world().played_ticks => source.play_time.total() + 60,
                movie.play_time.total() => movie.world().played_ticks,
                movie.menu.is_none(), !movie.player_has_control(),
                movie.party().travel.overworld.as_ref() => Some(&saved)
            ];
            150, movie.idle();
        }
        let operation = match id {
            516 | 518 => {
                let request = movie.world().world_transition.as_ref().unwrap();
                let target = if id == 516 {
                    assert_eq!(movie.read_i32(0x50), 1);
                    WorldTarget::Cinematic {
                        key: cinematic_key(517),
                        original: None,
                        following,
                    }
                } else {
                    let travel = movie.party().travel.overworld.as_ref().unwrap();
                    observe!(travel.mount => Mount::Rheairds, travel.position => saved.position);
                    WorldTarget::Landmark {
                        key: location(271),
                        direction: 0,
                    }
                };
                assert_eq!(request.target, target);
                &request.operation
            }
            _ => {
                movie.expect_field();
                let party = movie.field_entry()?.persistent.story.party.unwrap();
                assert_eq!(party.travel.overworld.as_ref(), Some(&saved));
                &movie.field_request().operation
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
        observe!(session.pose().position => position, session.events.world.random_state => rng);
        timeline! {
            1, session.step(input) => [
                session.pose().position => next.pose().position, session.pose().heading => next.pose().heading,
                session.events.world.random_state => next.events.world.random_state,
                session.world().event_flags => next.world().event_flags
            ];
        }
    }
    Ok(())
}
