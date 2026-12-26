use super::*;
use crate::menu_fixture;
use crate::overworld::{
    landmarks::tests::{
        arena, character, definitions, formation, item, library, library_with, location, pool,
    },
    travel::tests::{parameters, state, terrain, terrain_at_height},
};
use resonance_content::overworld::TerrainSurface;
use resonance_content::{
    overworld::{Guidepost, Interaction, Marker},
    session::SessionData,
};
use resonance_events::input::Button;
use resonance_events::party::Party;
use symphonia_constants::{ItemId, StoryFlag};

mod landmark_menus;

#[test]
fn player_menu_opening_failure_keeps_world_control_and_travel_audio() -> Result<()> {
    let mut session = start(definitions(), vec![])?;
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
        [resonance_events::AudioCommand::Sound { id, .. }]
            if *id == symphonia_constants::ServiceCue::Error.raw()
    ));

    Ok(())
}

#[test]
fn item_statistics_survives_world_menu_reopening_and_host_transfer() -> Result<()> {
    const STATISTICS: &str = "menu::item_state::statistics";
    let mut session = start(definitions(), vec![])?;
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
    session.step(Default::default())?;
    assert!(session.menu.is_none());
    assert_eq!(session.menu_memory().get(STATISTICS, -1), 0);
    session.open_menu()?;
    let menu = session.menu.as_ref().unwrap();
    assert_eq!(menu.ui.get(STATISTICS, -1), 0);
    assert_eq!(menu.ui.get("test.transient", -1), -1);
    Ok(())
}

fn start(landmarks: Landmarks, guideposts: Vec<(u16, Guidepost)>) -> Result<Session> {
    start_in(landmarks, guideposts, &library())
}
fn start_in(
    mut landmarks: Landmarks,
    guideposts: Vec<(u16, Guidepost)>,
    namespace: &resonance_content::library::Library,
) -> Result<Session> {
    for (id, post) in guideposts {
        landmarks
            .worlds
            .iter_mut()
            .flatten()
            .find(|entry| entry.key == location(id))
            .unwrap()
            .guidepost = Some(post);
    }
    let files = menu_fixture::files(namespace)?;
    let data = Arc::new(SessionData::load(&files)?);
    let mut party = Party::new(&data, Default::default())?;
    party.travel.saved_formation = vec![character(1)];
    landmarks.worlds[0][0].position = [3200., 3200.];
    landmarks.worlds[0][0].interaction = Interaction::Active;
    // Main ends. Landmark 1 requests field 100 at [10,20,30], heading 90.
    let mut code = vec![0x20ffu16];
    for value in [100, 10, 20, 30, 90] {
        code.extend([value, 0x3000, 0x4000]);
    }
    code.extend([0x2040, 0x20ff]);
    let mut words = vec![10, 0, 0, 1, 0, 1, 0, 1, 0, 1];
    words.extend(code);
    let program = Arc::new(Program::decode(
        &words
            .into_iter()
            .flat_map(u16::to_be_bytes)
            .collect::<Vec<_>>(),
    )?);
    let resources = Arc::new(ResourceLibrary {
        library: Some(namespace.clone()),
        menu_data: data.rules.clone(),
        skits: Some(Arc::new(resonance_content::skit::document::read(&files)?)),
        session_data: Some(data),
        fields: namespace
            .catalogue()?
            .select([resonance_content::field::document::Key::new("fields/test")?])?,
        ..Default::default()
    });
    let assets = Arc::new(Assets {
        files,
        world: crate::overworld::World::Sylvarant,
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
    Session::enter(
        assets,
        state(Mount::Foot),
        PersistentState {
            party: Some(party),
            ..Default::default()
        },
        Default::default(),
    )
}

fn restore(assets: Arc<Assets>, checkpoint: Checkpoint) -> Result<Session> {
    checkpoint.restore(&assets.resources, |_, _| Ok(assets.clone()))
}

fn visible_camps(session: &Session) -> Vec<u16> {
    let keys: std::collections::BTreeSet<_> = session
        .locations
        .visible(crate::overworld::World::Sylvarant)
        .map(|(location, _)| location.key.clone())
        .collect();
    [53, 54, 55, 57, 58, 60]
        .into_iter()
        .filter(|id| keys.contains(&location(*id)))
        .collect()
}

#[test]
fn forced_noishe_dismount_rejects_carried_motion_into_a_blocked_landmark() -> Result<()> {
    let initial = start(definitions(), vec![])?;
    let mut assets = (*initial.assets).clone();
    Arc::make_mut(&mut assets.landmarks).worlds[0][0].interaction = Interaction::Blocked;
    let mut state = state(Mount::Noishe);
    // The entrance extends to x=3330. Noishe could carry us more than one
    // maximum Foot step inside it, leaving every attempt to escape rejected.
    state.position = crate::overworld::Position::from_map([3331., 3200., 0.])?;
    let previous = state.position;
    let mut session = Session::enter(
        Arc::new(assets),
        state,
        initial.events.persistent_state()?,
        Default::default(),
    )?;
    session.step(Input {
        travel: travel::Input {
            stick: [-1., 0.],
            ..Default::default()
        },
        ..Default::default()
    })?;
    assert_eq!(session.travel.state().mount, Mount::Foot);
    assert_eq!(
        session.travel.state().position,
        previous,
        "the dismount must retain ordinary landmark collision rejection"
    );
    assert!(!session.player_has_control());
    assert!(session.prompt().is_none());
    Ok(())
}

#[test]
fn automatic_menu_close_retires_compiler_context_and_preserves_caller() -> Result<()> {
    let mut session = start(definitions(), vec![])?;
    let mut memory = symphonia_script_vm::Memory::default();
    memory.write(symphonia_script::COMPILER_TRANSIENT_BYTE, Width::S8, 5)?;
    memory.write(0x20, Width::S32, 1234)?;
    memory.write(0x800, Width::S32, 789)?;
    let program = Arc::new(Program::decode(&[0, 4, 0, 0, 0, 0, 0, 0, 0x20, 0xff])?);
    let resources = Arc::new(session.events.resources().clone());
    let world = std::mem::take(&mut session.events.world);
    session.events = EventRuntime::with_state(program, resources, world, memory)?;
    let mut menu = crate::menu::Menu::new(crate::menu::Page::Main, None, false);
    menu.closed = true;
    session.menu = Some(menu);
    session.step(Default::default())?;
    assert!(session.menu.is_none());
    assert_eq!(
        session
            .events
            .memory()
            .read(symphonia_script::COMPILER_TRANSIENT_BYTE, Width::S8)?,
        0
    );
    assert_eq!(session.events.memory().read(0x20, Width::S32)?, 1234);
    assert_eq!(session.events.memory().read(0x800, Width::S32)?, 789);
    Ok(())
}

#[test]
fn flying_clears_landmarks_on_entry_movement_and_restore() -> Result<()> {
    use crate::overworld::{Position, World};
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
        let initial = start(landmarks, vec![])?;
        let mut assets = (*initial.assets).clone();
        assets.world = world;
        assets.terrain = Arc::new(terrain(TerrainSurface::Barrier));
        let assets = Arc::new(assets);
        let mut persistent = initial.events.persistent_state()?;
        persistent.memory.write(0x40, Width::S32, 22905000)?;
        let mut state = state(Mount::Rheairds);
        state.world = world;
        state.position = Position::from_map([3200. + radius + margin + 1., 3200., 0.])?;
        let mut session = Session::enter(assets.clone(), state, persistent, Default::default())?;
        assert_eq!(session.travel.state().altitude, 300.);

        let mut input = Input::default();
        input.travel.secondary = [-1., 0.];
        session.step(input)?;
        assert_eq!(session.travel.state().position.map()[2], floor);
        assert_eq!(session.travel.state().altitude, floor + 300.);
        // Nose-down input cannot penetrate the obstacle while hovering.
        input.travel.secondary = [0., 0.];
        input.travel.stick = [0., 1.];
        session.step(input)?;
        assert_eq!(session.travel.state().altitude, floor + 300.);

        let mut checkpoint = session.checkpoint()?;
        checkpoint
            .progress
            .party
            .travel
            .overworld
            .as_mut()
            .unwrap()
            .altitude = 300.;
        session = restore(assets, checkpoint)?;
        assert_eq!(session.travel.state().altitude, floor + 300.);
        input.travel.stick = [0., 0.];
        input.travel.secondary = [1., 0.];
        session.step(input)?;
        assert_eq!(session.travel.state().position.map()[2], 0.);
        assert_eq!(session.travel.state().altitude, floor + 300.);
    }
    Ok(())
}

#[test]
fn roaming_caravan_moves_on_world_entry_but_not_refresh_or_restore() -> Result<()> {
    let initial = start(definitions(), vec![])?;
    let assets = initial.assets.clone();
    let mut state = initial.travel.state().clone();
    state.mount = Mount::Rheairds;
    state.altitude = 600.;
    let mut persistent = initial.events.persistent_state()?;
    // Entry before the roaming flag leaves the script's default stop unchanged.
    assert!(persistent.script_state.is_empty());
    persistent.event_flags.insert(1152);
    for expected in [55, 57, 58, 60, 54, 55] {
        let mut session = Session::enter(
            assets.clone(),
            state.clone(),
            persistent,
            Default::default(),
        )?;
        for _ in 0..3 {
            session.step(Input::default())?;
            assert_eq!(visible_camps(&session), [expected]);
        }
        let checkpoint = serde_json::to_vec(&session.checkpoint()?)?;
        let restored = restore(assets.clone(), serde_json::from_slice(&checkpoint)?)?;
        assert_eq!(visible_camps(&restored), [expected]);
        persistent = restored.events.persistent_state()?;

        // Visiting Tethe'alla must preserve the Sylvarant camp.
        let mut other_assets = (*assets).clone();
        other_assets.world = crate::overworld::World::TetheAlla;
        let mut other_state = state.clone();
        other_state.world = other_assets.world;
        let other = Session::enter(
            Arc::new(other_assets),
            other_state,
            persistent,
            Default::default(),
        )?;
        assert_eq!(visible_camps(&other), [expected]);
        persistent = other.events.persistent_state()?;
    }
    Ok(())
}

#[test]
fn temporary_battle_bypass_resumes_world_and_scripted_encounters_as_victories() -> Result<()> {
    use resonance_events::battle::Outcome;
    let mut session = start(definitions(), vec![])?;
    session.contact(
        Contact {
            key: location(94),
            direction: 0,
            blocked: false,
        },
        false,
    )?;
    let request = session.battle_request().unwrap().clone();
    assert!(
        session
            .events
            .skip_battle_as_victory()
            .map_err(anyhow::Error::msg)?
    );
    assert_eq!(
        request.result().map_err(anyhow::Error::msg)?,
        Some(Outcome::Victory)
    );
    session.step(Input::default())?;
    assert_eq!(
        session.prompt(),
        Some(&Prompt::Item {
            item: item(ItemId::SoulEater.raw()),
            received: true
        })
    );
    session.step(Input {
        confirm: true,
        ..Default::default()
    })?;
    assert!(session.player_has_control());
    assert!(session.battle_request().is_none());

    // A field script receives the same result in both native return registers,
    // then continues to its next instruction without a combat scene.
    let mut words = vec![10u16, 0, 0, 1, 0, 0, 0, 0, 0, 0];
    for value in [96i32, 5, 0, -1, 1, 2, 3, 4, 5, 0, 0, 0] {
        words.extend([
            0x0200,
            value as u16,
            (value as u32 >> 16) as u16,
            0x3000,
            0x4000,
        ]);
    }
    words.push(0x20cd);
    // The resumed field caller mutes the battle transition before the combat
    // owner restores the retained track (the Tower of Salvation route).
    for value in [0_i32, 0, 1] {
        words.extend([0x0200, value as u16, 0, 0x3000, 0x4000]);
    }
    words.extend([
        0x2000 | symphonia_script::NativeCall::SetAudioFade as u16,
        0x20ff,
    ]);
    let program = Arc::new(Program::decode(
        &words
            .into_iter()
            .flat_map(u16::to_be_bytes)
            .collect::<Vec<_>>(),
    )?);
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
    assert!(
        events
            .skip_battle_as_victory()
            .map_err(anyhow::Error::msg)?
    );
    assert!(
        !events
            .skip_battle_as_victory()
            .map_err(anyhow::Error::msg)?
    );
    events.step()?;
    assert!(events.player_has_control());
    assert!(
        matches!(
            events.world.audio_commands.as_slice(),
            [
                resonance_events::AudioCommand::MusicVolume {
                    volume: 0,
                    duration_ticks: 1
                },
                resonance_events::AudioCommand::MusicVolume {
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
    use resonance_events::battle::{DefeatPolicy, Outcome};
    for outcome in [Outcome::Victory, Outcome::Escaped] {
        let mut session = start(definitions(), vec![])?;
        let position = session.travel.state().clone();
        session.contact(
            Contact {
                key: location(94),
                direction: 0,
                blocked: false,
            },
            false,
        )?;
        assert_eq!(
            session
                .battle
                .as_ref()
                .unwrap()
                .reward
                .as_ref()
                .unwrap()
                .reward,
            Some(item(ItemId::SoulEater.raw()))
        );
        let request = session.events.world.battle_request.take().unwrap();
        assert_eq!(
            (request.setup.encounter.clone(), request.setup.arena.clone()),
            (
                resonance_events::battle::Encounter::Formation(formation(96)),
                arena(5)
            )
        );
        assert_eq!(request.setup.defeat, DefeatPolicy::GameOver);
        assert_eq!(session.battle_request().unwrap().id(), request.id());
        assert!(session.checkpoint().is_err());
        assert!(request.complete(Outcome::Defeat).is_err());
        let tick = session.events.tick();
        let clock = session.play_time.total();
        for _ in 0..120 {
            session.step(Input {
                travel: travel::Input {
                    stick: [1., 0.],
                    ..Default::default()
                },
                ..Default::default()
            })?;
        }
        assert!(request.is_pending());
        assert_eq!(session.events.tick(), tick);
        assert_eq!(session.play_time.total(), clock);
        assert_eq!(session.travel.state(), &position);
        // The combat owner writes back party results before completing the token.
        session.events.world.party.as_mut().unwrap().gald = 345;
        request.complete(outcome).map_err(anyhow::Error::msg)?;
        assert!(request.complete(outcome).is_err());
        session.step(Input::default())?;
        assert!(session.battle_request().is_none());
        assert_eq!(session.events.tick(), tick);
        let won = outcome == Outcome::Victory;
        let party = session.events.world.party.as_ref().unwrap();
        assert_eq!(
            party.items.get(&item(ItemId::SoulEater.raw())).copied(),
            won.then_some(1)
        );
        assert_eq!(
            party.found_items.contains(&item(ItemId::SoulEater.raw())),
            won
        );
        for flag in [
            StoryFlag::SandWormSoulEaterRewardReceived.raw(),
            StoryFlag::SoulEaterDevilsArmObtained.raw(),
        ] {
            assert_eq!(session.events.world.event_flags.contains(&flag), won);
        }
        if won {
            assert_eq!(
                session.prompt(),
                Some(&Prompt::Item {
                    item: item(ItemId::SoulEater.raw()),
                    received: true
                })
            );
            assert!(!session.player_has_control());
            session.step(Input::default())?;
            assert_eq!(
                session.events.world.party.as_ref().unwrap().items[&item(ItemId::SoulEater.raw())],
                1
            );
            session.step(Input {
                confirm: true,
                ..Default::default()
            })?;
        }
        assert!(session.prompt().is_none());
        assert!(session.player_has_control());
        let checkpoint = session.checkpoint()?;
        assert_eq!(checkpoint.state()?, &position);
        assert_eq!(checkpoint.progress.party.gald, 345);
        assert!(
            checkpoint
                .progress
                .party
                .travel
                .visited_locations
                .contains(&location(94))
        );
        assert_eq!(checkpoint.progress.party.travel.overworld, Some(position));
    }
    Ok(())
}

#[test]
fn world_encounter_callbacks_retire_with_the_scene_and_cannot_resume_a_new_one() -> Result<()> {
    use resonance_events::battle::Outcome;
    let mut old = start(definitions(), vec![])?;
    old.begin_battle(
        resonance_events::battle::Encounter::Formation(formation(96)),
        arena(5),
        definitions().worlds[0][93].battle.clone(),
    )?;
    let request = old.events.world.battle_request.take().unwrap();
    old.events.cancel();
    assert!(request.complete(Outcome::Victory).is_err());
    assert!(request.result().is_err());
    let mut next = start(definitions(), vec![])?;
    next.begin_battle(
        resonance_events::battle::Encounter::Pool(pool(1)),
        arena(2),
        None,
    )?;
    assert_ne!(request.id(), next.battle_request().unwrap().id());
    assert!(next.battle_request().unwrap().is_pending());
    let request = next.battle_request().unwrap().clone();
    drop(next);
    assert!(request.complete(Outcome::Victory).is_err());
    Ok(())
}

#[test]
fn view_controls_obey_prompt_event_and_battle_ownership() -> Result<()> {
    let mut session = start(definitions(), vec![])?;
    let input = Input {
        travel: travel::Input {
            toggle_perspective: true,
            cycle_map: true,
            ..Default::default()
        },
        ..Default::default()
    };
    session.prompt = Some(Prompt::Guidepost {
        name: "Locked".into(),
    });
    let before = session.travel.state().clone();
    session.step(input)?;
    assert_eq!(session.travel.state(), &before);
    session.prompt = None;
    session.events.world.input_enabled = false;
    session.step(input)?;
    assert_eq!(session.travel.state(), &before);
    session.events.world.input_enabled = true;
    session.begin_battle(
        resonance_events::battle::Encounter::Pool(pool(1)),
        arena(2),
        None,
    )?;
    session.step(input)?;
    assert_eq!(session.travel.state(), &before);
    Ok(())
}

#[test]
fn symbol_handoffs_observe_mount_surface_and_existing_control_owners() -> Result<()> {
    for mount in [Mount::Foot, Mount::Noishe, Mount::Rheairds, Mount::Ship] {
        let mut session = start(definitions(), vec![])?;
        // Populate the current response through the ordinary ground controller.
        session
            .travel
            .reject_displacement(super::super::Position::from_map([4000., 3200., 0.])?);
        session.step(Input::default())?;
        let mut pose = session.travel.state().clone();
        pose.mount = mount;
        if matches!(mount, Mount::Rheairds | Mount::Ship) {
            session.travel = Travel::new(pose, parameters())?;
        } else if mount == Mount::Noishe {
            session.events.world.event_flags.extend(900..=922);
            let cues = session.step(Input {
                travel: travel::Input {
                    toggle_noishe: true,
                    ..Default::default()
                },
                ..Default::default()
            })?;
            let token = cues
                .iter()
                .find_map(|cue| match cue {
                    travel::Cue::Animation { token, .. } => Some(*token),
                    _ => None,
                })
                .unwrap();
            session.travel.finish_animation(token);
            for _ in 0..60 {
                if session.travel.player_has_control() {
                    break;
                }
                session.step(Input::default())?;
            }
        }
        let position = session.travel.state().position;
        assert!(session.encounter_symbol(position, 2).is_err());
        let accepted = session.encounter_symbol(position, 1)?;
        assert_eq!(accepted, matches!(mount, Mount::Foot | Mount::Noishe));
        if accepted {
            let request = session.battle_request().unwrap().clone();
            assert_eq!(
                (request.setup.encounter.clone(), request.setup.arena.clone()),
                (
                    resonance_events::battle::Encounter::Pool(pool(1007)),
                    arena(0)
                )
            );
            assert!(!session.encounter_symbol(position, 0)?);
            assert_eq!(session.battle_request().unwrap().id(), request.id());
        }
    }
    Ok(())
}

#[test]
fn field_arrivals_resolve_height_before_a_town_prompt_can_pause_travel() -> Result<()> {
    use crate::overworld::{TileCoordinate, collision};
    let original = start(definitions(), vec![])?;
    let mut assets = (*original.assets).clone();
    let center = TileCoordinate::new(0, 0)?;
    assets.terrain = Arc::new(collision::Terrain::new(
        (-1..=1)
            .flat_map(|x| (-1..=1).map(move |y| [x, y]))
            .map(|offset| {
                Ok((
                    center.neighbor(offset),
                    collision::Mesh::new(&[collision::tests::rectangle(
                        TerrainSurface::Grassland,
                        [-400.; 2],
                        [400.; 2],
                        200.,
                    )])?,
                ))
            })
            .collect::<Result<Vec<_>>>()?,
        collision::tests::tables(),
    )?);
    let mut session = Session::enter(
        Arc::new(assets),
        state(Mount::Foot),
        original.events.persistent_state()?,
        Default::default(),
    )?;
    assert_eq!(session.travel.state().position.map()[2], 200.);
    assert_eq!(session.travel.state().altitude, 200.);
    session.step(Input::default())?;
    assert!(matches!(
        session.prompt(),
        Some(Prompt::Enter { location: key, .. }) if key == &location(1)
    ));
    assert_eq!(session.travel.state().position.map()[2], 200.);
    Ok(())
}

#[test]
fn flying_into_either_tower_emits_a_barrier_at_the_rejected_position() -> Result<()> {
    use crate::overworld::World;
    for world in [World::Sylvarant, World::TetheAlla] {
        let mut landmarks = definitions();
        let tower = &mut landmarks.worlds[world.index()][23];
        tower.position = [3200., 3100.];
        tower.radius = 800.;
        tower.interaction = Interaction::Active;
        let original = start(landmarks, vec![])?;
        let mut assets = (*original.assets).clone();
        assets.world = world;
        let mut flight = state(Mount::Rheairds);
        flight.world = world;
        let position = flight.position;
        let altitude = flight.altitude;
        let mut session = Session::enter(
            Arc::new(assets),
            flight,
            original.events.persistent_state()?,
            Default::default(),
        )?;
        let cues = session.step(Input {
            travel: travel::Input {
                throttle: true,
                ..Default::default()
            },
            ..Default::default()
        })?;
        assert_eq!(session.travel.state().position, position);
        assert!(cues.iter().any(|cue| matches!(cue,
            travel::Cue::Barrier { position: impact, heading }
            if impact.map() == [position.map()[0], position.map()[1], altitude]
                && heading.abs() < 0.001
        )));
        assert!(session.prompt().is_none());
    }
    let mut on_foot = start(definitions(), vec![])?;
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
    use crate::overworld::{Position, World};
    let mut landmarks = definitions();
    landmarks.worlds[0][14].position = [3200., 3200.];
    landmarks.worlds[1][14].position = [4000., 3500.];
    let mut session = start(landmarks, vec![])?;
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
    session.step(Input {
        cancel: true,
        ..Default::default()
    })?;
    session.portal_prompt()?;
    assert!(session.prompt().is_none());
    session
        .travel
        .reject_displacement(Position::from_map([3501., 3200., 0.])?);
    session.portal_prompt()?;
    session
        .travel
        .reject_displacement(Position::from_map([3200., 3200., 0.])?);
    session.portal_prompt()?;
    session.step(Input {
        confirm: true,
        ..Default::default()
    })?;
    assert_eq!(session.world_destination(), None);
    assert_eq!(session.portal().unwrap().fade(), 0);
    assert_eq!(session.portal().unwrap().effect_ticks(), Some(0));
    assert!(!session.player_has_control());
    assert!(session.checkpoint().is_err());
    let before = session.travel.state().clone();
    assert!(session.change_world(session.assets.clone()).is_err());
    let blocked_input = Input {
        travel: travel::Input {
            stick: [1., 1.],
            throttle: true,
            vehicle: true,
            toggle_perspective: true,
            ..Default::default()
        },
        menu: crate::field::FieldInput {
            pressed_buttons: [Button::Menu].into(),
            ..Default::default()
        },
        confirm: true,
        cancel: true,
        ..Default::default()
    };
    let start_time = session.play_time.total();
    let start_tick = session.events.tick();
    for tick in 1..=131 {
        session.step(blocked_input)?;
        assert_eq!(session.travel.state(), &before);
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
    assert_eq!(
        session
            .events
            .world
            .audio_commands
            .iter()
            .filter(|command| {
                matches!(
                    command,
                    resonance_events::AudioCommand::Sound {
                        id: PORTAL_DEPARTURE_SOUND,
                        ..
                    }
                )
            })
            .count(),
        1
    );
    assert!(session.change_world(session.assets.clone()).is_err());
    assert_eq!(session.travel.state(), &before);
    let mut assets = (*session.assets).clone();
    assets.world = World::TetheAlla;
    assets.terrain = Arc::new(terrain_at_height(TerrainSurface::Barrier, 348.));
    let mut arrival = session.change_world(Arc::new(assets))?;
    assert_eq!(arrival.travel.state().position.map(), [4000., 3500., 348.]);
    assert_eq!(
        arrival.travel.state().altitude,
        348. + parameters().flight_clearance
    );
    assert_eq!(arrival.travel.state().heading, std::f32::consts::PI);
    assert_eq!(arrival.travel.state().camera_yaw, 0.);
    assert_eq!(arrival.travel.state().mount, Mount::Rheairds);
    assert_eq!(arrival.events.memory().read(0x50, Width::S32)?, 1);
    assert_eq!(arrival.portal().unwrap().fade(), 255);
    assert_eq!(arrival.portal().unwrap().vehicle_opacity(), 255);
    assert!(arrival.portal().unwrap().effect_ticks().is_none());
    assert!(arrival.checkpoint().is_err());
    let arrival_state = arrival.travel.state().clone();
    for tick in 1..=19 {
        arrival.step(blocked_input)?;
        assert_eq!(arrival.travel.state(), &arrival_state);
        assert!(arrival.menu.is_none());
        assert_eq!(arrival.player_has_control(), tick == 19);
        assert_eq!(
            arrival.portal().map_or(0, super::super::Portal::fade),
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
    let mut session = start(definitions(), vec![])?;
    let mut on_foot = session.travel.state().clone();
    on_foot.altitude = 128.;
    on_foot.position = on_foot.position.translated([0., 0., on_foot.altitude])?;
    let mut slope =
        collision::tests::rectangle(TerrainSurface::Grassland, [-500.; 2], [500.; 2], 0.);
    for vertex in &mut slope.vertices {
        vertex[2] = vertex[0] + on_foot.altitude;
    }
    Arc::make_mut(&mut session.assets).terrain = Arc::new(collision::Terrain::new(
        [(on_foot.position.tile(), collision::Mesh::new(&[slope])?)],
        collision::tests::tables(),
    )?);
    let mut flight = on_foot.clone();
    flight.mount = Mount::Rheairds;
    flight.position = on_foot.position.translated([0., 0., 500.])?;
    flight.altitude = 1500.;
    session.travel = Travel::new(flight.clone(), session.assets.movement.clone())?;
    let vehicle = Input {
        cancel: true,
        travel: travel::Input {
            vehicle: true,
            ..Default::default()
        },
        ..Default::default()
    };
    session.step(vehicle)?;
    assert!(matches!(
        session.prompt(),
        Some(Prompt::Enter { location: key, .. }) if key == &location(1)
    ));
    assert!(session.checkpoint().is_err());
    session.step(vehicle)?;
    assert!(session.prompt().is_none());
    assert!(session.events.world.field_transition.is_none());
    assert_eq!(session.travel.state(), &flight);
    assert_eq!(session.field_departure_fade(), None);
    session.step(vehicle)?;
    let throttle = travel::Input {
        throttle: true,
        ..Default::default()
    };
    session.step(Input {
        travel: throttle,
        confirm: true,
        ..Default::default()
    })?;
    let mut previous_altitude = flight.altitude;
    let mounted_distance = session.travel.camera_distance();
    for tick in 1..=FIELD_DEPARTURE_TICKS {
        assert!(session.events.world.field_transition.is_none());
        assert!(!session.player_has_control());
        session.step(Input {
            travel: throttle,
            ..Default::default()
        })?;
        assert_eq!(session.travel.state().position, on_foot.position);
        assert_eq!(session.travel.displayed_mount(), Mount::Rheairds);
        assert!(session.travel.state().altitude < previous_altitude);
        previous_altitude = session.travel.state().altitude;
        assert!(session.travel.camera_distance() < mounted_distance);
        assert_eq!(
            session.field_departure_fade(),
            Some(tick.saturating_mul(FIELD_FADE_STEP))
        );
    }
    let request = session
        .events
        .world
        .field_transition
        .as_ref()
        .unwrap()
        .clone();
    assert_eq!(
        (request.map.clone(), request.position, request.heading),
        (
            resonance_content::field::document::Key::new("fields/test")?,
            [10., 20., 30.],
            90.
        )
    );
    for _ in 0..2 {
        let entry = session.field_entry()?;
        assert_eq!(
            entry.persistent.party.unwrap().travel.overworld,
            Some(on_foot.clone())
        );
        assert!(request.operation.is_pending());
    }
    // High flight can still be descending when the field takes over.
    assert!(session.travel.state().altitude > on_foot.altitude);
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
        let mut session = start(landmarks, vec![])?;
        let mut flight = state(Mount::Rheairds);
        flight.position = flight.position.translated([20., 0., 0.])?;
        session.travel = Travel::new(flight, parameters())?;
        let altitude = session.travel.state().altitude;
        session.step(Input {
            travel: travel::Input {
                vehicle: true,
                ..Default::default()
            },
            cancel: true,
            ..Default::default()
        })?;
        if !automatic {
            assert!(matches!(
                session.prompt(),
                Some(Prompt::Enter { direction: 0, .. })
            ));
            session.step(Input {
                confirm: true,
                ..Default::default()
            })?;
        }
        if lands {
            assert_eq!(session.travel.state().mount, Mount::Foot);
            assert!(session.field_departure_fade().is_some());
            continue;
        }
        assert_eq!(session.travel.state().mount, Mount::Rheairds);
        assert_eq!(
            session.events.world.field_transition.as_ref().unwrap().map,
            resonance_content::field::document::Key::new("fields/test")?
        );
        assert!(session.field_departure_fade().is_none());
        assert_eq!(session.travel.state().altitude, altitude);
    }
    Ok(())
}

#[test]
fn entering_a_field_on_noishe_dismounts_during_the_fade_and_returns_on_foot() -> Result<()> {
    let mut session = start(definitions(), vec![])?;
    let mut rider = session.travel.state().clone();
    rider.mount = Mount::Noishe;
    let region = session.assets.rules.area(rider.world, rider.position);
    session
        .events
        .world
        .event_flags
        .insert(900 + u16::from(region));
    session.travel = Travel::new(rider, session.assets.movement.clone())?;

    session.step(Input::default())?;
    assert!(matches!(
        session.prompt(),
        Some(Prompt::Enter { location: key, .. }) if key == &location(1)
    ));
    session.step(Input {
        cancel: true,
        ..Default::default()
    })?;
    assert_eq!(session.travel.state().mount, Mount::Noishe);
    assert_eq!(session.field_departure_fade(), None);

    session.step(Input::default())?;
    let cues = session.step(Input {
        confirm: true,
        ..Default::default()
    })?;
    assert!(cues.iter().any(|cue| matches!(
        cue,
        travel::Cue::Animation {
            mounting: false,
            ..
        }
    )));
    assert_eq!(session.travel.state().mount, Mount::Foot);
    let mounted_distance = session.travel.camera_distance();
    let initial_angle = session.camera.angle();
    let on_foot = session.travel.state().clone();
    for fade in (0..=248).step_by(8) {
        assert_eq!(session.field_departure_fade(), Some(fade));
        assert!(session.events.world.field_transition.is_none());
        assert!(!session.player_has_control());
        assert_eq!(session.travel.displayed_mount(), Mount::Noishe);
        session.step(Input {
            travel: travel::Input {
                stick: [1., 0.],
                toggle_noishe: true,
                ..Default::default()
            },
            ..Default::default()
        })?;
        assert_eq!(session.travel.state(), &on_foot);
        assert!(session.travel.camera_distance() < mounted_distance);
    }
    assert_ne!(session.camera.angle(), initial_angle);
    assert_eq!(
        session.travel.camera_distance(),
        session
            .assets
            .movement
            .camera_distances
            .for_view(on_foot.alternate_perspective)[0],
    );
    for _ in 0..3 {
        assert_eq!(session.field_departure_fade(), Some(255));
        assert!(session.events.world.field_transition.is_none());
        session.step(Input::default())?;
    }
    let request = session.events.world.field_transition.as_ref().unwrap();
    assert_eq!(
        request.map,
        resonance_content::field::document::Key::new("fields/test")?
    );
    let returned = Session::return_from_field(
        session.assets.clone(),
        &resonance_events::WorldTransition {
            target: resonance_events::WorldTarget::Landmark {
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
    use resonance_events::{AudioCommand, NamedAudioCommand};

    let mut data = definitions();
    let mut camp = data.worlds[0][0].clone();
    camp.key = location(999);
    camp.event = Some(LocationEvent::Task {
        function: "camp::enter".into(),
    });
    let (_root, library) = library_with(|root| {
        menu_fixture::write(root, &camp.key.entry_path(), &camp.definition)?;
        let song = serde_json::json!({"file":"audio/music/camp/theme.flac"});
        menu_fixture::write(root, "audio/music/camp/music.jsonc", &song)
    })?;
    data.worlds[0].push(camp);
    let initial = start_in(data, vec![], &library)?;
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
        let mut scene = Session::enter(assets, state(Mount::Foot), persistent, Default::default())?;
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
    let mut session = start(landmarks, vec![])?;
    // Move town 1 away from the player's position to reach the discovery.
    let mut definitions = (*session.assets.landmarks).clone();
    definitions.worlds[0][0].position = [6000., 3200.];
    session.locations =
        Locations::new(Arc::new(definitions), crate::overworld::scripts::fixture())?;
    session.step(Input {
        travel: travel::Input {
            stick: [1., 0.],
            ..Default::default()
        },
        ..Default::default()
    })?;
    assert_eq!(session.travel.speed(), 0.);
    assert_eq!(session.discovery().map(|(key, _)| key), Some(&location(63)));
    assert_eq!(
        session.prompt(),
        Some(&Prompt::Item {
            item: item(2),
            received: true
        })
    );
    session.step(Input {
        confirm: true,
        ..Default::default()
    })?;
    session.step(Input::default())?;
    assert!(session.prompt().is_none());
    assert!(session.discovery().is_none());
    assert_eq!(
        session
            .events
            .world
            .party
            .as_ref()
            .unwrap()
            .items
            .get(&item(2)),
        Some(&1)
    );
    let saved = session.checkpoint()?;
    let encoded = serde_json::to_string(&saved)?;
    let decoded = serde_json::from_str(&encoded)?;
    let restored = restore(session.assets.clone(), decoded)?;
    assert_eq!(restored.travel.state(), saved.state()?);
    assert!(
        restored
            .events
            .world
            .party
            .as_ref()
            .unwrap()
            .travel
            .visited_locations
            .contains(&location(63))
    );
    assert_eq!(restored.play_time.total(), 3);
    Ok(())
}

#[test]
fn guidepost_sets_all_regional_flags_and_full_inventory_retains_discovery() -> Result<()> {
    let mut data = definitions();
    data.worlds[0][0].reward_item = Some(item(2));
    let mut session = start(data, vec![])?;
    Arc::make_mut(&mut session.locations.definitions).worlds[0][0].interaction =
        Interaction::Blocked;
    session.step(Input::default())?;
    assert!(session.prompt().is_none());
    Arc::make_mut(&mut session.locations.definitions).worlds[0][0].interaction =
        Interaction::Active;
    for (count, received) in [(20, false), (19, true)] {
        let party = session.events.world.party.as_mut().unwrap();
        party.items.insert(item(2), count);
        session.step(Input::default())?;
        assert_eq!(
            session.prompt(),
            Some(&Prompt::Item {
                item: item(2),
                received
            })
        );
        let party = session.events.world.party.as_ref().unwrap();
        assert_eq!(
            party.travel.visited_locations.contains(&location(1)),
            received
        );
        let appearance = session.locations.appearance(&location(1)).unwrap();
        assert_eq!(appearance.interaction == Interaction::Disabled, received);
        session.step(Input {
            confirm: true,
            ..Default::default()
        })?;
    }
    let post = Guidepost {
        name: "Region".into(),
        discovery_flag: std::num::NonZeroU16::new(900).unwrap(),
        unlock_flags: vec![std::num::NonZeroU16::new(901).unwrap()],
    };
    let mut session = start(definitions(), vec![(1, post)])?;
    session.step(Input::default())?;
    assert_eq!(
        session.prompt(),
        Some(&Prompt::Guidepost {
            name: "Region".into()
        })
    );
    assert_eq!(session.events.world.event_flags, [900, 901].into());
    session.step(Input {
        confirm: true,
        ..Default::default()
    })?;
    session.step(Input::default())?;
    assert!(session.prompt().is_none());
    assert!(session.events.world.field_transition.is_none());
    Ok(())
}

#[test]
fn field_return_is_prepared_without_consuming_the_fields_pending_operation() -> Result<()> {
    let session = start(definitions(), vec![])?;
    let mut persistent = session.events.persistent_state()?;
    let mut previous = session.travel.state().clone();
    previous.mount = Mount::Noishe;
    persistent.party.as_mut().unwrap().travel.overworld = Some(previous.clone());
    let field_request = |landmark: i32, persistent: PersistentState| -> Result<EventRuntime> {
        let mut words = vec![4u16, 0, 0, 0];
        for value in [3000i32, landmark, 123, -456, 0] {
            words.extend([
                0x0200,
                value as u16,
                (value as u32 >> 16) as u16,
                0x3000,
                0x4000,
            ]);
        }
        words.extend([0x2040, 0x20ff]);
        let program = Arc::new(Program::decode(
            &words
                .into_iter()
                .flat_map(u16::to_be_bytes)
                .collect::<Vec<_>>(),
        )?);
        let (world, memory) = persistent.into_world();
        EventRuntime::with_state(program, session.assets.resources.clone(), world, memory)
    };
    let field = field_request(1, persistent)?;
    let request = field.world.world_transition.as_ref().unwrap();
    let mut wrong_world = request.clone();
    wrong_world.target = resonance_events::WorldTarget::Landmark {
        key: location(257),
        direction: 0,
    };
    assert!(
        Session::return_from_field(
            session.assets.clone(),
            &wrong_world,
            field.persistent_state()?,
            Default::default()
        )
        .is_err()
    );
    assert!(request.operation.is_pending());
    assert_eq!(
        field
            .world
            .party
            .as_ref()
            .unwrap()
            .travel
            .overworld
            .as_ref(),
        Some(&previous)
    );
    let returned = Session::return_from_field(
        session.assets.clone(),
        request,
        field.persistent_state()?,
        Default::default(),
    )?;
    assert_eq!(returned.travel.state().mount, Mount::Noishe);
    let point = returned.travel.state().position.map();
    assert_eq!(
        point[0],
        3200. + session.assets.landmarks.worlds[0][0].radius + 100.
    );
    assert_eq!(point[1], 3200.);
    assert!(request.operation.is_pending());
    assert!(field.world.world_transition.is_some());

    let mut resume_pose = previous.clone();
    resume_pose.position = crate::overworld::Position::from_map([4500., 4500., 0.])?;
    resume_pose.heading = 0.75;
    resume_pose.camera_yaw = 1.25;
    let mut persistent = field.persistent_state()?;
    persistent.party.as_mut().unwrap().travel.overworld = Some(resume_pose.clone());
    let resume_field = field_request(0, persistent)?;
    let resume = resume_field.world.world_transition.as_ref().unwrap();
    assert_eq!(resume.target, resonance_events::WorldTarget::Resume);
    let resumed = Session::return_from_field(
        session.assets.clone(),
        resume,
        resume_field.persistent_state()?,
        Default::default(),
    )?;
    assert_eq!(resumed.travel.state(), &resume_pose);
    assert!(resume.operation.is_pending());
    let mut missing_return = resume_field.persistent_state()?;
    missing_return.party.as_mut().unwrap().travel.overworld = None;
    let error = Session::return_from_field(
        session.assets.clone(),
        resume,
        missing_return,
        Default::default(),
    )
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
    let key = resonance_content::skit::document::Key::new("skits/time-to-talk")?;
    let (_source, namespace) = library_with(|root| {
        menu_fixture::write(
            root,
            &key.entry_path(),
            &serde_json::json!({
                "title":"Time to talk", "script":"skits/time-to-talk/scenario.sym",
                "notification":{"trigger":"exploration","condition":{"range":{
                    "value":"played_seconds","min":REQUIRED_SECONDS
                }}}
            }),
        )?;
        menu_fixture::write(
            root,
            resonance_content::skit::document::BINDINGS,
            &serde_json::json!({"788":key}),
        )
    })?;
    let mut session = start_in(definitions(), vec![], &namespace)?;
    session
        .travel
        .reject_displacement(crate::overworld::Position::from_map([4000., 4000., 0.])?);
    let mut checkpoint = session.checkpoint()?;
    checkpoint.played_ticks = (REQUIRED_SECONDS - 1) * 60;
    let mut session = restore(session.assets.clone(), checkpoint.clone())?;
    assert_eq!(session.events.world.played_ticks, checkpoint.played_ticks);
    for _ in 0..60 * 60 {
        session.step(Input::default())?;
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
    let key = resonance_content::skit::document::Key::new("skits/event-scene")?;
    // Set flag 42, rest the party, wait two updates, end.
    let mut words = vec![4u16, 0, 0, 0];
    words.extend([
        42, 0x3000, 0x4000, 0x2068, 0, 0x3000, 0x4000, 0x2034, 0, 0x3000, 0x4000, 2, 0x3000,
        0x4000, 0x2064, 0x20ff,
    ]);
    words[2] = u16::try_from(words.len())?;
    words.extend([0, 0]); // An empty native message table follows the executable code.
    let bytes: Vec<_> = words.into_iter().flat_map(u16::to_be_bytes).collect();
    let constants = symphonia_script_compiler::scenario::Definitions::from_sources(
        &resonance_script_content::modules(),
    )?;
    let source = symphonia_script_compiler::scenario::decompile_with_context(
        &bytes,
        &constants,
        symphonia_script_compiler::scenario::Context::Skit,
    )?
    .source;
    let (_source, namespace) = library_with(|root| {
        menu_fixture::write(
            root,
            &key.entry_path(),
            &serde_json::json!({
                "title":"Event scene", "script":"skits/event-scene/scenario.sym", "allow_skip":true
            }),
        )?;
        menu_fixture::write(
            root,
            resonance_content::skit::document::BINDINGS,
            &serde_json::json!({"450":key}),
        )?;
        std::fs::write(root.join("skits/event-scene/scenario.sym"), source)?;
        for (relative, source) in resonance_script_content::definitions() {
            let path = root.join("scripts").join(relative);
            std::fs::create_dir_all(path.parent().unwrap())?;
            std::fs::write(path, source)?;
        }
        Ok(())
    })?;
    let mut session = start_in(definitions(), vec![], &namespace)?;
    let mut snapshot = namespace.snapshot();
    let (catalog, program) =
        resonance_content::skit::document::capture_scenario(&mut snapshot, &key, &|| false)?;
    let files = resonance_content::prepared::Files::from_snapshot(
        snapshot,
        || false,
        resonance_content::diagnostics::Diagnostics::new(true),
    )?;
    let prepared = crate::skit::Prepared::load_one(
        Arc::new(catalog),
        &files,
        session.events.resources(),
        &key,
        program,
    )?;
    let settings = &mut session
        .events
        .world
        .party
        .as_mut()
        .unwrap()
        .settings
        .preferences;
    settings.event_voiceover = false;
    settings.volumes.music = 80;
    session
        .events
        .world
        .queue_skit(key.clone(), true, false, None)
        .map_err(anyhow::Error::msg)?;
    assert!(session.pending_skit().is_some());
    let mut expected = resonance_events::GameplayRandom::new(41);
    session.events.world.gameplay_random = expected;
    for _ in &session.events.world.party.as_ref().unwrap().members {
        expected.next_u32(); // Rest rerolls each member's luck.
    }
    session.activate_skit(prepared)?;
    let skit = session.active_skit.as_ref().unwrap();
    assert_eq!(skit.title, "Event scene");
    assert!(skit.events.resources().menu_data.is_some());
    assert!(session.checkpoint().is_err());
    session
        .active_skit
        .as_mut()
        .unwrap()
        .events
        .set_global(16, 999)?;
    let parent_tick = session.events.tick();
    let position = session.travel.state().position;
    let mut storage = crate::field::PredictionBuffer::new()?;
    for _ in 0..4 {
        let input = Input {
            travel: travel::Input {
                stick: [1., 0.],
                ..Default::default()
            },
            ..Default::default()
        };
        let flags = session.events.world.event_flags.clone();
        let counts = resonance_simulation_memory::system_calls();
        let mut predicted = None;
        for _ in 0..4 {
            drop(predicted.take());
            predicted = Some(storage.execute(|| {
                let mut next =
                    session.fork_for_prediction(&mut resonance_events::OperationFork::default());
                next.step(input)?;
                Ok::<_, anyhow::Error>(next)
            })??);
        }
        assert_eq!(counts, resonance_simulation_memory::system_calls());
        assert_eq!(session.events.world.event_flags, flags);
        assert_eq!(session.events.tick(), parent_tick);
        session.step(input)?;
        let next = predicted.unwrap();
        assert_eq!(next.active_skit.is_some(), session.active_skit.is_some());
        assert_eq!(
            next.events.world.event_flags,
            session.events.world.event_flags
        );
        assert_eq!(
            next.events.memory().read(0x40, Width::S32)?,
            session.events.memory().read(0x40, Width::S32)?
        );
        if session.active_skit.is_none() {
            break;
        }
    }
    assert!(session.active_skit.is_none());
    assert_eq!(session.events.world.played_ticks, session.play_time.total());
    assert!(session.play_time.total() > 0);
    assert_eq!(session.events.tick(), parent_tick);
    assert_eq!(session.travel.state().position, position);
    assert_eq!(session.events.memory().read(0x40, Width::S32)?, 999);
    assert!(session.events.world.event_flags.contains(&42));
    assert_eq!(session.events.world.gameplay_random, expected);
    assert_eq!(
        session.events.world.party.as_ref().unwrap().viewed_skits,
        [key].into()
    );
    assert_eq!(
        session
            .events
            .world
            .audio_commands
            .iter()
            .filter(|command| matches!(command, resonance_events::AudioCommand::StopVoice))
            .count(),
        1
    );
    let music: Vec<_> = session
        .events
        .world
        .audio_commands
        .iter()
        .filter_map(|command| match command {
            resonance_events::AudioCommand::MusicVolume { volume, .. } => Some(*volume),
            _ => None,
        })
        .collect();
    assert_eq!(music, [40, 127]);
    assert!(session.checkpoint().is_ok());
    Ok(())
}

#[test]
fn cinematic_completion_preserves_return_pose_and_publishes_each_destination_once() -> Result<()> {
    use resonance_content::overworld::document::cinematics::{Completion, CompletionEffect, Key};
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
        for id in 513..=526 {
            menu_fixture::write(
                root,
                &cinematic_key(id).entry_path(),
                &serde_json::json!({
                    "world":"sylvarant", "camera":"world/test-camera.glb",
                    "presentation":{"fade":{"white":false,"end_rate":8},"actors":{}},
                    "actors":{"1":super::super::landmarks::tests::marker(0, 1)},
                    "completion":completion(id)
                }),
            )?;
        }
        menu_fixture::write(
            root,
            resonance_content::overworld::document::cinematics::BINDINGS,
            &(513u16..=526)
                .map(|id| (id.to_string(), cinematic_key(id)))
                .collect::<std::collections::BTreeMap<_, _>>(),
        )?;
        Ok(())
    })?;
    for id in 513..=526 {
        let source = start_in(definitions(), vec![], &namespace)?;
        let saved = source.travel.checkpoint()?;
        let mut persistent = source.events.persistent_state()?;
        persistent.party.as_mut().unwrap().travel.overworld = Some(saved.clone());
        let following = if id == 518 {
            resonance_events::SceneDestination::Landmark {
                key: location(271),
                direction: 0,
            }
        } else {
            resonance_events::SceneDestination::Field {
                field: resonance_content::field::document::Key::new("fields/test")?,
                position: [10., 20., 30.],
                heading: 90.,
            }
        };
        let mut issuer = resonance_events::GameWorld::default();
        issuer
            .request_world_target(
                resonance_events::WorldTarget::Cinematic {
                    key: cinematic_key(id),
                    original: Some(id),
                    following: following.clone(),
                },
                &source.assets.resources,
            )
            .map_err(anyhow::Error::msg)?;
        let definition = Arc::new(resonance_content::overworld::Cinematic {
            world: source.assets.world,
            return_state: None,
            sky: true,
            camera_shake: None,
            completion: completion(id),
            presentation: resonance_content::overworld::CinematicPresentation {
                fog_color: None,
                fade: resonance_content::overworld::CinematicFade {
                    white: false,
                    end_rate: 8,
                    intro_rate: None,
                    flashes: vec![],
                },
                initial_audio: vec![],
                audio: vec![],
                end_audio: vec![],
                actors: Default::default(),
            },
            camera: resonance_content::camera_motion::CameraMotion::from_keys(&[
                resonance_content::CameraKey::looking_at(0., [0., -500., 300.], [0.; 3]),
                resonance_content::CameraKey::looking_at(60., [100., -500., 300.], [100., 0., 0.]),
            ])?,
            actors: Default::default(),
            dialogue: vec![],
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
        for _ in 0..60 {
            movie.step(Input {
                travel: travel::Input {
                    stick: [1., 1.],
                    toggle_noishe: true,
                    toggle_perspective: true,
                    cycle_map: true,
                    ..Default::default()
                },
                confirm: true,
                menu: crate::field::FieldInput {
                    pressed_buttons: [Button::Menu].into(),
                    ..Default::default()
                },
                ..Default::default()
            })?;
        }
        assert_eq!(movie.cinematic.as_ref().unwrap().camera().position[0], 50.);
        assert_eq!(
            movie.events.world.played_ticks,
            source.play_time.total() + 60
        );
        assert_eq!(movie.play_time.total(), movie.events.world.played_ticks);
        assert!(movie.menu.is_none());
        assert!(!movie.player_has_control());
        assert_eq!(
            movie
                .events
                .world
                .party
                .as_ref()
                .unwrap()
                .travel
                .overworld
                .as_ref(),
            Some(&saved)
        );
        for _ in 0..150 {
            movie.step(Default::default())?;
        }
        let (operation, tick) = if !matches!(id, 516 | 518) {
            let request = movie.events.world.field_transition.as_ref().unwrap();
            assert_eq!(
                request.map,
                resonance_content::field::document::Key::new("fields/test")?
            );
            assert_eq!(request.position, [10., 20., 30.]);
            assert_eq!(request.heading, 90.);
            assert_eq!(
                movie
                    .field_entry()?
                    .persistent
                    .party
                    .unwrap()
                    .travel
                    .overworld
                    .as_ref(),
                Some(&saved)
            );
            (request.operation.clone(), movie.events.tick())
        } else {
            let request = movie.events.world.world_transition.as_ref().unwrap();
            if id == 516 {
                assert_eq!(
                    request.target,
                    resonance_events::WorldTarget::Cinematic {
                        key: cinematic_key(517),
                        original: None,
                        following: following.clone(),
                    }
                );
                assert_eq!(movie.events.memory().read(0x50, Width::S32)?, 1);
            } else {
                assert_eq!(
                    request.target,
                    resonance_events::WorldTarget::Landmark {
                        key: location(271),
                        direction: 0
                    }
                );
                let state = movie
                    .events
                    .world
                    .party
                    .as_ref()
                    .unwrap()
                    .travel
                    .overworld
                    .as_ref()
                    .unwrap();
                assert_eq!(state.mount, Mount::Rheairds);
                assert_eq!(state.position, saved.position);
            }
            (request.operation.clone(), movie.events.tick())
        };
        for _ in 0..120 {
            movie.step(Default::default())?;
        }
        assert_eq!(movie.events.tick(), tick);
        assert!(operation.is_pending());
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
    let mut session = start(definitions(), vec![])?;
    let mut storage = crate::field::PredictionBuffer::new()?;
    for tick in 0..120 {
        let input = Input {
            travel: travel::Input {
                stick: [if tick % 40 < 20 { 0.25 } else { -0.25 }, 0.],
                ..Default::default()
            },
            ..Default::default()
        };
        let position = session.travel.state().position;
        let rng = session.events.world.random_state;
        let counts = resonance_simulation_memory::system_calls();
        let mut result = None;
        for _ in 0..4 {
            drop(result.take());
            result = Some(storage.execute(|| {
                let mut next =
                    session.fork_for_prediction(&mut resonance_events::OperationFork::default());
                next.step(input)?;
                Ok::<_, anyhow::Error>(next)
            })??);
        }
        assert_eq!(counts, resonance_simulation_memory::system_calls());
        assert_eq!(session.travel.state().position, position);
        assert_eq!(session.events.world.random_state, rng);
        session.step(input)?;
        let next = result.unwrap();
        assert_eq!(
            next.travel.state().position,
            session.travel.state().position
        );
        assert_eq!(next.travel.state().heading, session.travel.state().heading);
        assert_eq!(
            next.events.world.random_state,
            session.events.world.random_state
        );
        assert_eq!(
            next.events.world.event_flags,
            session.events.world.event_flags
        );
    }
    Ok(())
}
