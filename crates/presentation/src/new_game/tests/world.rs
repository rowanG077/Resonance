//! Cold world startup, walking the imported catalogue and checkpoint restoration.
use super::*;
use crate::{field_test::dialogue_input, saves::SceneCheckpoint};
use resonance_content::Required;
use resonance_content::overworld::document::{Presentation, cinematics::BINDINGS};
use resonance_content::overworld::{
    Marker,
    landmarks::{Key as Landmark, Located},
};
use resonance_content::resources::NativeBindings;
use resonance_events::{EventRuntime, GameWorld, Outcome::Cancelled, WorldTarget};
use resonance_game::skit;
use resonance_game::{
    clock::PlayTime,
    overworld::{self as game, Session as WorldSession},
};

fn restore_world(package: &WorldPackage, saved: game::Checkpoint) -> Result<Session> {
    Session::load_world_prepared(
        package.clone(),
        SceneCheckpoint::World(saved),
        &mut Cache::default(),
        || false,
        None,
    )
}

/// Run a native update before testing its result. Leave timeouts to the
/// caller so failures retain their scene or landmark context.
fn enter_landmark(scene: &mut WorldSession, landmark: &Landmark, limit: usize) -> Result<bool> {
    if !scene.events.enter_landmark(landmark, 2)? {
        return Ok(false);
    }
    updates(limit, || {
        scene.step(default())?;
        Ok(scene.events.world.field_transition.is_some())
    })?;
    Ok(true)
}

fn camera_target(world: &GameWorld) -> Result<i32> {
    Ok(world
        .field_camera
        .as_ref()
        .context("missing field camera")?
        .current()
        .actor)
}

#[test]
#[ignore = "requires RESONANCE_TEST_ASSETS; runs every named world cinematic without output devices"]
fn named_world_cinematics_prepare_chain_and_return_without_resuming_the_caller() -> Result<()> {
    let mut cache = Cache::default();
    let diagnostics = Diagnostics::new(true);
    let library = crate::test_support::required_library()?;
    let package = prepared_world(&library, &mut cache, &diagnostics)?;
    let library = package.world.namespace();
    let bindings = library.document::<NativeBindings<Presentation>>(BINDINGS)?;
    let prepared = &package.world;
    let persistent = story_progress(&prepared.menu().session, 14_000_000)?;
    let state = on_foot(MapWorld::Sylvarant, [9770., 24160.])?;
    let world = prepared.start(state, persistent, default())?;
    let mut owner = restore_world(&package, world.checkpoint()?)?;
    for id in 513..=526 {
        let position = owner.overworld().unwrap().session.travel.state().position;
        let resources = owner.events.resources().clone();
        let resume = Some(resonance_events::SceneDestination::ResumeWorld);
        let request = owner
            .events
            .world
            .request_world(id, 0, resume, &resources)
            .map_err(anyhow::Error::msg)?;
        let mut selection = crate::overworld::Selection::transition(library, &owner.events)?;
        selection.cinematic = Some(bindings.target(u32::from(id))?.clone());
        // The cinematic test isolates authored media from the live session bank.
        selection.audio = Default::default();
        let selected = selection.capture(library, &mut cache, || false, diagnostics.clone())?;
        owner.change_world(selected.clone())?;
        assert_eq!(request.progress().outcome, Some(Cancelled));
        let scenes = if id == 516 { vec![516, 517] } else { vec![id] };
        for expected in scenes {
            if expected == 525 {
                owner = crate::field_audio::tests::assert_cinematic_inherits_muted_music(owner)?;
            }
            let scene = &mut owner.overworld_mut().unwrap().session;
            let key = bindings.target(u32::from(expected))?;
            observe! {
                &scene.cinematic.as_ref().unwrap().key => key,
                scene.checkpoint().is_err(), !scene.player_has_control(),
            }
            updates(2200, || {
                scene.step(default())?;
                Ok(scene.events.world.world_transition.is_some())
            })?;
            let next = scene
                .events
                .world
                .world_transition
                .as_ref()
                .context("cinematic did not finish")?
                .operation
                .clone();
            let ticks = scene.cinematic.as_ref().unwrap().ticks();
            for _ in 0..30 {
                scene.step(default())?;
            }
            assert_eq!(scene.cinematic.as_ref().unwrap().ticks(), ticks);
            let request = scene.events.world.world_transition.as_ref().unwrap();
            let next_is_cinematic = matches!(request.target, WorldTarget::Cinematic { .. });
            let destination = if next_is_cinematic {
                &selected
            } else {
                &package
            };
            owner.change_world(destination.clone())?;
            assert_eq!(next.progress().outcome, Some(Cancelled));
        }
        let world = &owner.overworld().unwrap().session;
        assert!(world.cinematic.is_none());
        // A normal world return resolves terrain height again; horizontal
        // placement and the stored field-return pose must survive the film.
        assert_eq!(
            &world.travel.state().position.map()[..2],
            &position.map()[..2]
        );
        if id == 518 {
            assert_eq!(world.travel.state().mount, Mount::Rheairds);
        }
    }
    Ok(())
}

#[test]
#[ignore = "requires the complete cooked field catalogue in RESONANCE_TEST_ASSETS"]
fn original_world_landmarks_prepare_and_enter_their_fields() -> Result<()> {
    let prepared = capture_world(&Install::new()?.base)?.world;
    (prepared.resources().fields.len() > 490).require("full field catalogue required")?;
    let caravan: Landmark = native_key(prepared.resources(), 53)?;
    let selected = selected_ids("RESONANCE_WORLD_LANDMARKS", |id| {
        native_key::<resonance_content::overworld::landmarks::Landmark>(prepared.resources(), id)
    })?;
    let mut failures = Vec::new();
    let mut destinations = BTreeSet::new();
    for landmark in prepared.definition.landmarks.worlds.iter().flatten() {
        // Field points use the reward/skit services instead of the town registry.
        if matches!(landmark.marker, Marker::FieldPoint)
            || selected
                .as_ref()
                .is_some_and(|ids| !ids.contains(&landmark.key))
        {
            continue;
        }
        match check_landmark(&prepared, landmark, &caravan) {
            Ok(Some(field)) => {
                destinations.insert(field);
            }
            Ok(None) => {}
            Err(error) => failures.push(format!("{} ({}): {error:#}", landmark.key, landmark.name)),
        }
    }
    println!(
        "Prepared and entered {} distinct destination fields",
        destinations.len()
    );
    failures
        .is_empty()
        .require_with(|| format!("landmark failures:\n{}", failures.join("\n")))
}

fn selected_ids<T: Ord>(
    name: &str,
    resolve: impl Fn(u32) -> Result<T>,
) -> Result<Option<BTreeSet<T>>> {
    std::env::var(name)
        .ok()
        .map(|s| s.split(',').map(|v| resolve(v.parse()?)).collect())
        .transpose()
}

fn check_landmark(
    prepared: &game::Prepared,
    landmark: &Located,
    caravan: &Landmark,
) -> Result<Option<FieldKey>> {
    let world = landmark.world;
    let mut progress = exploration_progress(&prepared.menu().session)?;
    progress
        .memory
        .write(0x50, symphonia_script::Width::S32, world.index() as i32)?;
    let mut scene = prepared.start(on_foot(world, landmark.position)?, progress, default())?;
    if !enter_landmark(&mut scene, &landmark.key, 180)? {
        return Ok(None);
    }
    let Some(request) = &scene.events.world.field_transition else {
        return Ok(None);
    };
    let map = request.map.clone();
    let package = capture_field(prepared.namespace(), &map, &mut Cache::default())
        .with_context(|| format!("prepare map {map}"))?;
    let mut entry = scene.field_entry()?;
    let carried_camera = entry.camera.is_some();
    entry.allow_incomplete_scripts = true;
    let mut field = package
        .enter(entry)
        .with_context(|| format!("enter map {map}"))?;
    if carried_camera {
        // Hima temporarily aims at its cutscene anchor. Every target must exist.
        let scene = &field.events.world;
        let leader = scene
            .party
            .as_ref()
            .and_then(|party| party.field_leader.as_ref())
            .context("entered field has no leader")?;
        let camera = camera_target(scene)?;
        (scene.party_actor(leader).map_err(anyhow::Error::msg)? == Some(scene.controlled_actor)
            && scene.actors.contains_key(&camera))
        .require_with(|| format!("map {map} lost its leader or camera target {camera} on entry"))?;
    }
    let entered = |field: &FieldSession| {
        let scene = &field.events.world;
        field.player_has_control()
            || scene.field_transition.is_some()
            || scene.world_transition.is_some()
    };
    updates(2400, || {
        silent_step(&mut field, dialogue_input())?;
        Ok(entered(&field))
    })
    .with_context(|| format!("step map {map}"))?;
    let scene = &field.events.world;
    let control = field.player_has_control();
    if carried_camera && control {
        let target = camera_target(scene)?;
        (target == scene.controlled_actor).require_with(|| {
            format!(
                "map {map} left camera on actor {target} instead of {}",
                scene.controlled_actor
            )
        })?;
    }
    println!(
        "Landmark {} ({}) entered map {map}; control={control}",
        landmark.key, landmark.name
    );
    if let Some(reason) = &field.events.exploration_error {
        println!("map {map} exploration fallback: {reason}");
    }
    if !control {
        println!("map {map} pending: {:?}", field.events.pending_operations());
        println!(
            "map {map} services: movie={:?}, skit={:?}, battle={:?}, menu={:?}, field={:?}, world={:?}",
            scene.movie,
            scene.skit_request,
            scene.battle_request,
            scene.menu_request,
            scene.field_transition,
            scene.world_transition
        );
    }
    entered(&field).require_with(|| {
        format!("map {map} entrance remained suspended without a scene handoff")
    })?;
    if landmark.key == *caravan {
        check_caravan(&mut field)?;
    }
    field.step(press(Button::Start))?;
    let request = field
        .events
        .world
        .world_transition
        .as_ref()
        .context("test return control did not request the overworld")?;
    matches!(request.target, WorldTarget::Resume)
        .require("test return lost its saved world position")?;
    let progress = field.events.persistent_state()?;
    let resumed = prepared.enter(&request.target, progress, field.play_time)?;
    (resumed.travel.state().world == world).require("test returned to the wrong world")?;
    Ok(Some(map))
}

fn check_caravan(field: &mut FieldSession) -> Result<()> {
    field
        .player_has_control()
        .require("caravan introduction did not finish")?;
    field
        .events
        .interact(102)?
        .require("caravan NPC interaction missing")?;
    let mut seen = false;
    updates(2400, || {
        silent_step(field, dialogue_input())?;
        seen |= !field.events.world.dialogue.is_empty();
        Ok(field.player_has_control())
    })?;
    (seen && field.player_has_control()).require("caravan NPC dialogue did not finish")?;
    field
        .events
        .trigger(1000, true)?
        .require("caravan exit missing")?;
    exit_to_world(field, 180)?.require("caravan did not return to the world")?;
    println!("Nova's Caravan NPC dialogue and world return passed");
    Ok(())
}

fn exit_to_world(field: &mut FieldSession, limit: usize) -> Result<bool> {
    updates(limit, || {
        field.step(default())?;
        Ok(field.events.world.world_transition.is_some())
    })
}

#[test]
#[ignore = "requires the complete cooked field catalogue in RESONANCE_TEST_ASSETS"]
fn original_all_fields_have_complete_preparation_inventories() -> Result<()> {
    use resonance_content::field::document;

    let namespace = crate::test_support::required_library()?;
    let fields = namespace.catalogue::<document::Definition>()?;
    (fields.len() > 490).require("full field catalogue required")?;
    let script_only = namespace.native_key::<document::Definition>(393)?;
    let selected = selected_ids("RESONANCE_FIELD_MAPS", |id| {
        namespace.native_key::<document::Definition>(id)
    })?;
    let mut failures = Vec::new();
    let mut checked = 0;
    let mut walking = 0;
    for map in fields
        .iter()
        .map(|(key, _)| key)
        .filter(|map| selected.as_ref().is_none_or(|ids| ids.contains(*map)))
    {
        checked += 1;
        let result = (|| -> Result<()> {
            let package = capture_field(&namespace, map, &mut Cache::default())?;
            if map == &script_only {
                assert!(package.assets.ground.is_empty() && package.assets.parts.is_empty());
                let error = package
                    .enter(default())
                    .err()
                    .context("entered an empty field")?;
                assert_eq!(error.to_string(), "field has no walkable surface");
                println!("Map {map} has an inventory but no playable room");
                return Ok(());
            }
            let progress = exploration_progress(&package.menu().session)?;
            let mut field = package.enter(FieldEntry {
                allow_incomplete_scripts: true,
                persistent: progress,
                available_fields: fields.clone(),
                ..default()
            })?;
            field.enter_exploration("Field catalogue walking check".into())?;
            field
                .player_has_control()
                .require("exploration did not grant control")?;
            let position = |field: &FieldSession| {
                let scene = &field.events.world;
                scene.actors[&scene.controlled_actor].position
            };
            let initial = position(&field);
            let mut walked = false;
            for axis in [[1., 0.], [-1., 0.], [0., 1.], [0., -1.]] {
                for _ in 0..8 {
                    silent_step(&mut field, direction(axis))?;
                    walked |= position(&field) != initial;
                }
            }
            walked.require_with(|| format!("player could not walk from exploration spawn {initial:?}; final={:?}, control={}", position(&field), field.player_has_control()))?;
            // On a sliding floor the player keeps moving until something stops
            // them, and a save waits for that.
            for _ in 0..600 {
                if field.checkpoint().is_ok() {
                    break;
                }
                silent_step(&mut field, default())?;
            }
            field.checkpoint()?;
            walking += 1;
            Ok(())
        })();
        if let Err(error) = result {
            failures.push(format!("map {map}: {error:#}"));
        }
    }
    println!("Checked {checked} field preparation inventories and {walking} walking sessions");
    failures
        .is_empty()
        .require_with(|| format!("field preparation failures:\n{}", failures.join("\n")))
}

#[test]
#[ignore = "requires RESONANCE_TEST_ASSETS; no devices"]
fn salvation_doorways_return_to_the_requested_field() -> Result<()> {
    let mut field = Install::new()?.field(81)?.story(14_000_000, |entry, _| {
        entry.allow_incomplete_scripts = true;
        entry.position = [557., 83., 124.];
        Ok(())
    })?;
    for (trigger, destination) in [(1002, 95), (1000, 81)] {
        field.advance_until(|f| f.player_has_control())?;
        field
            .events
            .exploration_error
            .is_none()
            .require("arrival script failed")?;
        field
            .events
            .trigger(trigger, true)?
            .require("doorway trigger missing")?;
        field.until(default(), |f| {
            f.events
                .exploration_error
                .is_none()
                .require("door script failed")?;
            Ok(f.events.world.field_transition.is_some())
        })?;
        assert_eq!(
            field.events.world.field_transition.as_ref().unwrap().map,
            field.namespace()?.native_key(destination)?
        );
        field.follow_transition()?;
    }
    Ok(())
}

#[test]
#[ignore = "requires RESONANCE_TEST_ASSETS; original overworld discovery skit choices"]
fn original_world_discovery_skits_show_dialogue_and_complete_choices() -> Result<()> {
    let package = capture_world(&Install::new()?.base)?;
    let audio = package.audio.clone();
    let prepared = package.world;
    let data = &prepared.menu().session;
    let mut world = GameWorld::default();
    world.party = Some(Party::new(data, default())?);
    world.input_enabled = true;
    let program =
        resonance_content::scenario::program(&prepared.menu().files, &prepared.definition.script)?;
    let mut parent =
        EventRuntime::with_state(program, prepared.resources().clone(), world, default())?;
    let library = prepared.namespace();
    let prepare_skit = |key, events: &EventRuntime| {
        PreparedSkit::capture(
            prepared.menu().files.clone(),
            prepared.resources(),
            key,
            audio.clone(),
            events.skit_assets()?,
            || false,
        )
    };
    let mut skits = BTreeMap::new();
    for original in 502..=541u32 {
        let key = library.native_key::<resonance_content::skit::document::Definition>(original)?;
        let selected = prepare_skit(key.clone(), &parent)?;
        skits.insert(original, (key, selected.prepared));
    }
    const STATE: &str = "test::skit::visits";
    let visits = |world: &GameWorld| {
        world.script_state[STATE]
            .as_scalar()
            .map_err(anyhow::Error::msg)
    };
    parent.world.script_state.insert(STATE.into(), 0.into());
    assert_eq!(skits.range(502..=541).count(), 40);
    for (&id, (key, skit)) in skits.range(502..=541) {
        let before = visits(&parent.world)?;
        let mut playback = skit::Playback::start(skit, &mut parent, true, false, None)?;
        assert_eq!(&playback.key, key);
        let state = &mut playback.events.world;
        assert_eq!(visits(state)?, before);
        state.script_state.insert(STATE.into(), (before + 1).into());
        let (mut text_seen, mut choice_seen, mut done) = (false, false, false);
        for tick in 0..36_000 {
            text_seen |= playback
                .dialogue
                .values()
                .any(|p| p.window_visible() && !p.current().glyphs.is_empty());
            choice_seen |= !playback.events.world.choices.is_empty();
            done = playback.step(
                &mut parent,
                skit::Input {
                    confirm: tick % 30 == 10,
                    ..default()
                },
            )?;
            parent.world.audio_commands.clear();
            if done {
                break;
            }
        }
        (done && text_seen && choice_seen).require_with(|| {
            format!("skit {id} failed: complete={done}, text={text_seen}, choice={choice_seen}")
        })?;
        assert!(playback.step(&mut parent, default())?);
        assert_eq!(visits(&parent.world)?, before + 1);
    }
    let before = parent.save_progress()?;
    let mut preview = skit::Playback::start(&skits[&502].1, &mut parent, true, true, None)?;
    preview.events.world.script_state.clear();
    preview.events.world.event_flags.clear();
    preview.events.world.party.as_mut().unwrap().gald = before.party.gald + 1;
    preview.events.set_global(16, 99)?;
    for _ in 0..120 {
        preview.step(
            &mut parent,
            skit::Input {
                skip: true,
                ..default()
            },
        )?;
    }
    assert!(preview.step(&mut parent, default())?);
    let after = parent.save_progress()?;
    observe! {
        after.script_state => before.script_state, after.script_globals => before.script_globals,
        after.event_flags => before.event_flags, after.party.gald => before.party.gald,
    }
    // Exercise the coastal Raine discovery through the owning world VM too:
    // completion must retire the skit and release the suspended contact event.
    let mut persistent = parent.persistent_state()?;
    persistent
        .memory
        .write(0x40, symphonia_script::Width::S32, 14_000_000)?;
    persistent.party.as_mut().unwrap().formation = (1..=4)
        .map(|id| native_key(prepared.resources(), id))
        .collect::<Result<_>>()?;
    let start = on_foot(MapWorld::Sylvarant, [2763., 49152.])?;
    let mut scene = prepared.start(start, persistent, default())?;
    let mut started = false;
    for tick in 0..12_000 {
        scene.step(game::Input {
            confirm: tick % 30 == 10,
            ..default()
        })?;
        scene.events.world.audio_commands.clear();
        if let Some(request) = scene.pending_skit().cloned() {
            let selected = prepare_skit(request.key, &scene.events)?;
            scene.activate_skit(selected.prepared)?;
        }
        started |= scene.active_skit.is_some();
        if started && scene.active_skit.is_none() && scene.player_has_control() {
            break;
        }
    }
    (started && scene.player_has_control() && scene.active_skit.is_none())
        .require("coastal discovery did not restore world control")?;
    let party = scene.events.world.party.as_ref().unwrap();
    let coastal: Landmark = prepared
        .resources()
        .key(&65.into())
        .map_err(anyhow::Error::msg)?;
    party
        .travel
        .visited_locations
        .contains(&coastal)
        .require("coastal discovery was not consumed")
}

#[test]
#[ignore = "requires RESONANCE_TEST_ASSETS; named save admission, all mounts, menu save and Iselia round trip"]
fn named_world_checkpoint_restores_all_mounts_without_running_field_entry() -> Result<()> {
    let install = Install::new()?;
    let mut cache = Cache::default();
    let diagnostics = Diagnostics::new(true);
    let library = install.base;
    let package = prepared_world(&library, &mut cache, &diagnostics)?;
    let prepared = package.world.clone();
    let mut resident = Resident::default();
    resident.library = Some(library);
    let data = &prepared.menu().session;
    let header = resonance_formats::save::Header {
        version: resonance_formats::save::VERSION,
        label: "World test".into(),
        location: "Sylvarant".into(),
        played_ticks: 12345,
        saved_unix_seconds: 0,
    };
    for mount in [Mount::Foot, Mount::Noishe, Mount::Rheairds, Mount::Ship] {
        let persistent = story_progress(data, 14_000_000)?;
        let state = TravelState {
            world: MapWorld::Sylvarant,
            position: Position::from_map([9770., 24160., 0.])?,
            heading: 1.25,
            camera_yaw: 2.5,
            alternate_perspective: true,
            map_display: resonance_content::overworld::MapDisplay::Full,
            mount,
            altitude: if is_airborne(mount) { 600. } else { 0. },
        };
        let session = prepared.start(state, persistent, PlayTime::resume(12345))?;
        let state = session.travel.state().clone();
        let mut saved = session.checkpoint()?;
        saved.progress.party.gald = u32::MAX;
        saved.progress.party.members[0].tp = u16::MAX;
        let (bytes, saved) = roundtrip(&header, &SceneCheckpoint::World(saved))?;
        let mut restored = if mount == Mount::Foot {
            load_save(&install.root, &resident, &bytes)?
        } else {
            restore_world(&package, saved)?
        };
        let scene = &restored.overworld().unwrap().session;
        let party = scene.events.world.party.as_ref().unwrap();
        observe! {
            party.gald => 99_999_999, party.members[0].tp => party.members[0].maximum_vitals()[1],
            scene.travel.state() => &state, scene.play_time.total() => 12345,
            scene.events.tick() => session.events.tick(), matches!(restored.scene, Scene::World(..)),
            !restored.ready_for_field, restored.pending_movie.is_none(), restored.audio.is_some(),
        }
        let world = &mut restored.overworld_mut().unwrap().session;
        let tick = world.events.tick();
        let menu = |button| game::Input {
            menu: press(button),
            ..default()
        };
        world.step(menu(Button::Menu))?;
        observe! {world.menu.is_some(),!world.player_has_control(),world.checkpoint().is_err()}
        for _ in 0..20 {
            let travel = game::travel::Input {
                cycle_map: true,
                toggle_perspective: true,
                ..default()
            };
            world.step(game::Input {
                travel,
                ..default()
            })?;
        }
        let menu_save = world.menu.as_ref().unwrap().checkpoint.as_ref().unwrap();
        observe! {
            world.travel.state() => &state, world.events.tick() => tick,
            roundtrip(&header,menu_save)?.1.state()? => &state,
        }
        world.step(menu(Button::Cancel))?;
        // Stop when the menu closes so no contact/event can advance this probe.
        for _ in 0..30 {
            if world.menu.is_none() {
                break;
            }
            world.step(default())?;
        }
        observe! {world.menu.is_none(), world.player_has_control()}

        if mount == Mount::Foot {
            world.events.set_global(16, 900_000)?;
            // South enters ISA_T00. Octants 6/7 enter northern ISA_T02 instead.
            let iselia: Landmark = native_key(world.events.resources(), 2)?;
            assert!(enter_landmark(world, &iselia, 120)?);
            let request = world
                .events
                .world
                .field_transition
                .clone()
                .context("Iselia entry did not request a field")?;
            assert_eq!(request.map, prepared.namespace().native_key(330)?);
            // A failed asynchronous preparation leaves both the request and its
            // source session intact, and does not automatically retry each frame.
            let mut owner = bevy::prelude::World::new();
            owner.insert_resource(crate::loading::Resident::default());
            owner.insert_resource(ButtonInput::<KeyCode>::default());
            owner.insert_resource(restored);
            transition_failed(&mut owner, anyhow::anyhow!("missing destination fixture"));
            for _ in 0..3 {
                transition(&mut owner);
            }
            assert!(owner.contains_resource::<TransitionFailure>());
            assert!(request.operation.is_pending());
            assert!(owner.resource::<Session>().overworld().is_some());
            restored = owner.remove_resource::<Session>().unwrap();
            restored.change_field(&mut cache)?;
            assert!(!request.operation.is_pending());
            assert!(restored.is_field());
            let field = restored.field_mut();
            let party = field.events.world.party.as_ref().unwrap();
            assert_eq!(party.travel.overworld.as_ref(), Some(&state));
            let arrived = updates(120, || {
                field.step(default())?;
                Ok(field.player_has_control())
            })?;
            assert!(arrived, "Iselia arrival did not release control");
            // Original ISA_T00's confirmed south exit is registry (2,1000).
            assert!(field.events.trigger(1000, true)?);
            exit_to_world(field, 120)?;
            let request = field
                .events
                .world
                .world_transition
                .clone()
                .context("Iselia exit did not request the world")?;
            assert!(
                restored.world_package().is_none(),
                "field entry drops the previous world preparation"
            );
            let events = &restored.events;
            let library = events.resources().namespace().map_err(anyhow::Error::msg)?;
            let pending = crate::overworld::Selection::transition(library, events)?
                .pending(library, &resident)?;
            let current = crate::test_support::await_preparation(&pending)?;
            assert!(!Arc::ptr_eq(&current.world, &prepared));
            restored.change_world(current)?;
            assert!(!request.operation.is_pending());
            assert!(restored.overworld().is_some());
        }
    }
    Ok(())
}

fn roundtrip(
    header: &resonance_formats::save::Header,
    save: &SceneCheckpoint,
) -> Result<(Vec<u8>, game::Checkpoint)> {
    let bytes = resonance_formats::save::encode(header, save)?;
    let SceneCheckpoint::World(restored) = resonance_formats::save::decode(&bytes)?.state else {
        anyhow::bail!("world checkpoint decoded as field")
    };
    Ok((bytes, restored))
}
