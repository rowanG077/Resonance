//! Cold world startup, walking the imported catalogue and checkpoint restoration.
use super::*;
use crate::{field_test::dialogue_input, saves::SceneCheckpoint};
use resonance_content::overworld::{
    Marker,
    landmarks::{Key as Landmark, Located},
};
use resonance_events::{GameWorld, WorldTarget};
use resonance_game::{
    clock::PlayTime,
    overworld::{self as game, Session as WorldSession},
};

fn world_session(
    prepared: &game::Prepared,
    state: TravelState,
    progress: PersistentState,
    clock: PlayTime,
) -> Result<WorldSession> {
    WorldSession::enter(
        prepared.assets(state.world, &progress)?,
        state,
        progress,
        clock,
    )
}

fn restore_world(package: &Arc<WorldPackage>, saved: game::Checkpoint) -> Result<Session> {
    Session::load_world_prepared(
        package.clone(),
        SceneCheckpoint::World(saved),
        &mut Cache::default(),
        || false,
    )
}

fn enter_landmark(scene: &mut WorldSession, landmark: &Landmark, limit: usize) -> Result<bool> {
    if !scene.events.enter_landmark(landmark, 2)? {
        return Ok(false);
    }
    for _ in 0..limit {
        scene.step(default())?;
        if scene.events.world.field_transition.is_some() {
            break;
        }
    }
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
    let root = installed_assets()?;
    let mut cache = Cache::default();
    let diagnostics = Diagnostics::new(true);
    let library = Library::open(&root, &[])?;
    let package = prepared_world(&library, &mut cache, &diagnostics)?;
    let library = package
        .world
        .files
        .library()
        .context("world fixture namespace")?;
    let bindings = library.document::<resonance_content::resources::NativeBindings<
        resonance_content::overworld::document::Presentation,
    >>(resonance_content::overworld::document::cinematics::BINDINGS)?;
    let prepared = &package.world;
    let persistent = story_progress(
        prepared.resources.session_data.as_ref().unwrap(),
        14_000_000,
    )?;
    let state = on_foot(MapWorld::Sylvarant, [9770., 24160.])?;
    let world = world_session(prepared, state, persistent, default())?;
    let mut owner = restore_world(&package, world.checkpoint()?)?;
    for id in 513..=526 {
        let position = owner.overworld().unwrap().session.travel.state().position;
        let resources = owner.events().resources().clone();
        let request = owner
            .events_mut()
            .world
            .request_world(
                id,
                0,
                Some(resonance_events::SceneDestination::ResumeWorld),
                &resources,
            )
            .map_err(anyhow::Error::msg)?;
        let models = WorldPackage::required_models(
            library,
            owner.events().world.party.as_ref().unwrap(),
            &owner.events().persistent_assets()?,
        )?;
        let selected = Arc::new(WorldPackage::capture_for(
            library,
            &mut cache,
            Some(bindings.target(u32::from(id))?),
            &[],
            &models,
            || false,
            diagnostics.clone(),
        )?);
        owner.change_world(selected.clone())?;
        assert_eq!(
            request.progress().outcome,
            Some(resonance_events::Outcome::Cancelled)
        );
        let scenes = if id == 516 { vec![516, 517] } else { vec![id] };
        for expected in scenes {
            if expected == 525 {
                owner = crate::field_audio::tests::assert_cinematic_inherits_muted_music(owner)?;
            }
            let scene = &mut owner.overworld_mut().unwrap().session;
            let key = bindings.target(u32::from(expected))?;
            assert_eq!(&scene.cinematic.as_ref().unwrap().key, key);
            assert!(scene.checkpoint().is_err());
            assert!(!scene.player_has_control());
            for _ in 0..2200 {
                scene.step(default())?;
                if scene.events.world.world_transition.is_some() {
                    break;
                }
            }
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
            owner.change_world(if next_is_cinematic {
                selected.clone()
            } else {
                package.clone()
            })?;
            assert_eq!(
                next.progress().outcome,
                Some(resonance_events::Outcome::Cancelled)
            );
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
    let root = installed_assets()?;
    let prepared = capture_world(&root)?.world;
    ensure!(
        prepared.resources.fields.len() > 490,
        "full field catalogue required"
    );
    let namespace = prepared.resources.namespace().map_err(anyhow::Error::msg)?;
    let caravan: Landmark = native_key(namespace, 53)?;
    let selected = selected_ids("RESONANCE_WORLD_LANDMARKS", |id| {
        native_key::<resonance_content::overworld::landmarks::Landmark>(namespace, id)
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
        match check_landmark(&root, &prepared, landmark, &caravan) {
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
    ensure!(
        failures.is_empty(),
        "landmark failures:\n{}",
        failures.join("\n")
    );
    Ok(())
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
    root: &Path,
    prepared: &game::Prepared,
    landmark: &Located,
    caravan: &Landmark,
) -> Result<Option<FieldKey>> {
    let world = landmark.world;
    let mut progress = exploration_progress(prepared.resources.session_data.as_ref().unwrap())?;
    progress
        .memory
        .write(0x50, symphonia_script::Width::S32, world.index() as i32)?;
    let mut scene = world_session(
        prepared,
        on_foot(world, landmark.position)?,
        progress,
        default(),
    )?;
    if !enter_landmark(&mut scene, &landmark.key, 180)? {
        return Ok(None);
    }
    let Some(request) = &scene.events.world.field_transition else {
        return Ok(None);
    };
    let map = request.map.clone();
    let package = FieldPackage::prepare(root, &map, &mut Cache::default(), || false)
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
        ensure!(
            scene.party_actor(leader).map_err(anyhow::Error::msg)? == Some(scene.controlled_actor)
                && scene.actors.contains_key(&camera),
            "map {map} lost its leader or camera target {camera} on entry"
        );
    }
    let entered = |field: &FieldSession| {
        let scene = &field.events.world;
        field.player_has_control()
            || scene.field_transition.is_some()
            || scene.world_transition.is_some()
    };
    for _ in 0..2400 {
        silent_step(&mut field, dialogue_input()).with_context(|| format!("step map {map}"))?;
        if entered(&field) {
            break;
        }
    }
    let scene = &field.events.world;
    let control = field.player_has_control();
    if carried_camera && control {
        let target = camera_target(scene)?;
        ensure!(
            target == scene.controlled_actor,
            "map {map} left camera on actor {target} instead of {}",
            scene.controlled_actor
        );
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
    ensure!(
        entered(&field),
        "map {map} entrance remained suspended without a scene handoff"
    );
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
    ensure!(
        matches!(request.target, WorldTarget::Resume),
        "test return lost its saved world position"
    );
    let progress = field.events.persistent_state()?;
    let resumed = WorldSession::return_from_field(
        prepared.assets(world, &progress)?,
        request,
        progress,
        field.play_time,
    )?;
    ensure!(
        resumed.travel.state().world == world,
        "test returned to the wrong world"
    );
    Ok(Some(map))
}

fn check_caravan(field: &mut FieldSession) -> Result<()> {
    ensure!(
        field.player_has_control(),
        "caravan introduction did not finish"
    );
    ensure!(
        field.events.interact(102)?,
        "caravan NPC interaction missing"
    );
    let mut seen = false;
    for _ in 0..2400 {
        silent_step(field, dialogue_input())?;
        seen |= !field.events.world.dialogue.is_empty();
        if field.player_has_control() {
            break;
        }
    }
    ensure!(
        seen && field.player_has_control(),
        "caravan NPC dialogue did not finish"
    );
    ensure!(field.events.trigger(1000, true)?, "caravan exit missing");
    wait_field(field, 180, |field| {
        field.events.world.world_transition.is_some()
    })?;
    ensure!(
        field.events.world.world_transition.is_some(),
        "caravan did not return to the world"
    );
    println!("Nova's Caravan NPC dialogue and world return passed");
    Ok(())
}

fn wait_field(
    field: &mut FieldSession,
    limit: usize,
    done: impl Fn(&FieldSession) -> bool,
) -> Result<()> {
    for _ in 0..limit {
        field.step(default())?;
        if done(field) {
            break;
        }
    }
    Ok(())
}

#[test]
#[ignore = "requires the complete cooked field catalogue in RESONANCE_TEST_ASSETS"]
fn original_all_fields_have_complete_preparation_inventories() -> Result<()> {
    use resonance_content::field::document;

    let root = installed_assets()?;
    let namespace = Library::open(&root, &[])?;
    let fields = namespace.catalogue::<document::Definition>()?;
    ensure!(fields.len() > 490, "full field catalogue required");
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
            if package.assets.ground.is_empty() && package.assets.parts.is_empty() {
                println!("Map {map} has no room geometry or collision; checked its inventory only");
                return Ok(());
            }
            let progress = exploration_progress(&package.data)?;
            let mut field = package.enter(FieldEntry {
                allow_incomplete_scripts: true,
                persistent: progress,
                available_fields: fields.clone(),
                ..Default::default()
            })?;
            field.enter_exploration("Field catalogue walking check".into())?;
            ensure!(
                field.player_has_control(),
                "exploration did not grant control"
            );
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
            ensure!(
                walked,
                "player could not walk from exploration spawn {initial:?}; final={:?}, control={}",
                position(&field),
                field.player_has_control(),
            );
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
    ensure!(
        failures.is_empty(),
        "field preparation failures:\n{}",
        failures.join("\n")
    );
    Ok(())
}

#[test]
#[ignore = "requires RESONANCE_TEST_ASSETS; no devices"]
fn salvation_doorways_return_to_the_requested_field() -> Result<()> {
    let root = installed_assets()?;
    let mut field = crate::field_test::Scene::story(&root, 81, 14_000_000, |entry| {
        entry.allow_incomplete_scripts = true;
        entry.position = [557., 83., 124.];
        Ok(())
    })?;
    for (trigger, destination) in [(1002, 95), (1000, 81)] {
        field.advance_until(|f| f.player_has_control())?;
        ensure!(
            field.events.exploration_error.is_none(),
            "arrival script failed"
        );
        ensure!(
            field.events.trigger(trigger, true)?,
            "doorway trigger missing"
        );
        field.until(Default::default(), |f| {
            ensure!(f.events.exploration_error.is_none(), "door script failed");
            Ok(f.events.world.field_transition.is_some())
        })?;
        assert_eq!(
            field.events.world.field_transition.as_ref().unwrap().map,
            Library::open(&root, &[])?.native_key(destination)?
        );
        field.follow_transition(&root)?;
    }
    Ok(())
}

#[test]
#[ignore = "requires RESONANCE_TEST_ASSETS; original overworld discovery skit choices"]
fn original_world_discovery_skits_show_dialogue_and_complete_choices() -> Result<()> {
    let root = installed_assets()?;
    let package = capture_world(&root)?;
    let audio = package.audio.clone();
    let prepared = package.world;
    let data = prepared.resources.session_data.as_ref().unwrap();
    let mut world = GameWorld::default();
    world.party = Some(Party::new(data, Default::default())?);
    world.input_enabled = true;
    let program =
        resonance_content::scenario::program(&prepared.files, &prepared.definition.script)?;
    let mut parent = resonance_events::EventRuntime::with_state(
        program,
        prepared.resources.clone(),
        world,
        Default::default(),
    )?;
    let library = prepared
        .files
        .library()
        .context("world fixture namespace")?;
    let prepare_skit = |key, events: &resonance_events::EventRuntime| {
        PreparedSkit::capture(
            prepared.files.clone(),
            (*prepared.resources).clone(),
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
        let mut playback =
            resonance_game::skit::Playback::start(skit, &mut parent, true, false, None)?;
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
                resonance_game::skit::Input {
                    confirm: tick % 30 == 10,
                    ..Default::default()
                },
            )?;
            parent.world.audio_commands.clear();
            if done {
                break;
            }
        }
        ensure!(
            done && text_seen && choice_seen,
            "skit {id} failed: complete={done}, text={text_seen}, choice={choice_seen}"
        );
        assert!(playback.step(&mut parent, Default::default())?);
        assert_eq!(visits(&parent.world)?, before + 1);
    }
    let before = parent.save_progress()?;
    let mut preview =
        resonance_game::skit::Playback::start(&skits[&502].1, &mut parent, true, true, None)?;
    preview.events.world.script_state.clear();
    preview.events.world.event_flags.clear();
    preview.events.world.party.as_mut().unwrap().gald = before.party.gald + 1;
    preview.events.set_global(16, 99)?;
    for _ in 0..120 {
        preview.step(
            &mut parent,
            resonance_game::skit::Input {
                skip: true,
                ..Default::default()
            },
        )?;
    }
    assert!(preview.step(&mut parent, Default::default())?);
    let after = parent.save_progress()?;
    assert_eq!(after.script_state, before.script_state);
    assert_eq!(after.script_globals, before.script_globals);
    assert_eq!(after.event_flags, before.event_flags);
    assert_eq!(after.party.gald, before.party.gald);
    // Exercise the coastal Raine discovery through the owning world VM too:
    // completion must retire the skit and release the suspended contact event.
    let mut persistent = parent.persistent_state()?;
    persistent
        .memory
        .write(0x40, symphonia_script::Width::S32, 14_000_000)?;
    persistent.party.as_mut().unwrap().formation = (1..=4)
        .map(|id| {
            prepared
                .resources
                .key::<resonance_content::characters::Entry>(&id.into())
                .map_err(anyhow::Error::msg)
        })
        .collect::<Result<_>>()?;
    let start = on_foot(MapWorld::Sylvarant, [2763., 49152.])?;
    let mut scene = world_session(&prepared, start, persistent, default())?;
    let mut started = false;
    for tick in 0..12_000 {
        scene.step(game::Input {
            confirm: tick % 30 == 10,
            ..Default::default()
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
    ensure!(
        started && scene.player_has_control() && scene.active_skit.is_none(),
        "coastal discovery did not restore world control"
    );
    let party = scene.events.world.party.as_ref().unwrap();
    let coastal: Landmark = prepared
        .resources
        .key(&65.into())
        .map_err(anyhow::Error::msg)?;
    ensure!(
        party.travel.visited_locations.contains(&coastal),
        "coastal discovery was not consumed"
    );
    Ok(())
}

#[test]
#[ignore = "requires RESONANCE_TEST_ASSETS; named save admission, all mounts, menu save and Iselia round trip"]
fn named_world_checkpoint_restores_all_mounts_without_running_field_entry() -> Result<()> {
    let root = installed_assets()?;
    let mut cache = Cache::default();
    let diagnostics = Diagnostics::new(true);
    let library = Library::open(&root, &[])?;
    let package = prepared_world(&library, &mut cache, &diagnostics)?;
    let prepared = package.world.clone();
    let mut resident = Resident::default();
    resident.library = Some(library);
    let data = prepared.resources.session_data.as_ref().unwrap();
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
        let session = world_session(&prepared, state, persistent, PlayTime::resume(12345))?;
        let state = session.travel.state().clone();
        let mut saved = session.checkpoint()?;
        saved.progress.party.gald = u32::MAX;
        saved.progress.party.members[0].tp = u16::MAX;
        let (bytes, saved) = roundtrip(&header, &SceneCheckpoint::World(saved))?;
        let mut restored = if mount == Mount::Foot {
            load_save(&root, &resident, &bytes)?
        } else {
            restore_world(&package, saved)?
        };
        let scene = &restored.overworld().unwrap().session;
        let party = scene.events.world.party.as_ref().unwrap();
        assert_eq!(party.gald, 99_999_999);
        assert_eq!(party.members[0].tp, party.members[0].maximum_vitals()[1]);
        assert_eq!(scene.travel.state(), &state);
        assert_eq!(scene.play_time.total(), 12345);
        assert_eq!(scene.events.tick(), session.events.tick());
        assert!(matches!(restored.scene, Scene::World(..)));
        assert!(!restored.ready_for_field);
        assert!(restored.pending_movie.is_none());
        assert!(restored.audio.is_some());
        let world = &mut restored.overworld_mut().unwrap().session;
        let tick = world.events.tick();
        world.step(game::Input {
            menu: press(Button::Menu),
            ..Default::default()
        })?;
        assert!(world.menu.is_some());
        assert!(!world.player_has_control());
        assert!(world.checkpoint().is_err());
        for _ in 0..20 {
            world.step(game::Input {
                travel: game::travel::Input {
                    cycle_map: true,
                    toggle_perspective: true,
                    ..Default::default()
                },
                ..Default::default()
            })?;
        }
        assert_eq!(world.travel.state(), &state);
        assert_eq!(world.events.tick(), tick);
        let menu_save = world.menu.as_ref().unwrap().checkpoint.as_ref().unwrap();
        assert_eq!(roundtrip(&header, menu_save)?.1.state()?, &state);
        world.step(game::Input {
            menu: press(Button::Cancel),
            ..Default::default()
        })?;
        // Stop when the menu closes so no contact/event can advance this probe.
        for _ in 0..30 {
            if world.menu.is_none() {
                break;
            }
            world.step(Default::default())?;
        }
        assert!(world.menu.is_none());
        assert!(world.player_has_control());
        if mount == Mount::Foot {
            world.events.set_global(16, 900_000)?;
            // South enters ISA_T00. Octants 6/7 enter northern ISA_T02 instead.
            let namespace = world
                .events
                .resources()
                .namespace()
                .map_err(anyhow::Error::msg)?;
            let iselia = native_key(namespace, 2)?;
            assert!(enter_landmark(world, &iselia, 120)?);
            let request = world
                .events
                .world
                .field_transition
                .clone()
                .context("Iselia entry did not request a field")?;
            assert_eq!(request.map, Library::open(&root, &[])?.native_key(330)?);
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
            let package = Arc::new(FieldPackage::prepare(
                &root,
                &request.map,
                &mut cache,
                || false,
            )?);
            restored.change_field(package)?;
            assert!(!request.operation.is_pending());
            assert!(restored.is_field());
            let field = restored.field_mut();
            let party = field.events.world.party.as_ref().unwrap();
            assert_eq!(party.travel.overworld.as_ref(), Some(&state));
            wait_field(field, 120, FieldSession::player_has_control)?;
            assert!(
                field.player_has_control(),
                "Iselia arrival did not release control"
            );
            // Original ISA_T00's confirmed south exit is registry (2,1000).
            assert!(field.events.trigger(1000, true)?);
            wait_field(field, 120, |field| {
                field.events.world.world_transition.is_some()
            })?;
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
            let events = restored.events();
            let library = events
                .resources()
                .namespace()
                .map_err(anyhow::Error::msg)?
                .clone();
            let assets = events.persistent_assets()?;
            let party = events
                .world
                .party
                .as_ref()
                .context("world return lost its party")?;
            let models = WorldPackage::required_models(&library, party, &assets)?;
            let pending =
                crate::loading::WorldPending::overworld(library, &resident, None, assets, models)?;
            let current = Arc::new(crate::test_support::await_preparation(&pending)?);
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
