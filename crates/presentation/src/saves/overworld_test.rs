//! Temporary Rheaird playground; deliberately separate from normal new-game state.
use super::*;
use resonance_content::overworld::{MapDisplay, Mount, Position, TravelState, World};
use std::{fs, io::Write, path::Path, sync::Arc};

pub fn prepare_overworld_test_fixture(
    root: &Path,
    mods: &[std::path::PathBuf],
    output: &Path,
) -> Result<()> {
    ensure!(!output.exists(), "overworld test fixture already exists");
    let library = resonance_content::library::Library::open_paths(root, mods)?;
    let mut cache = crate::loading::Cache::default();
    let package = crate::overworld::Package::capture(
        &library,
        &mut cache,
        || false,
        resonance_content::diagnostics::Diagnostics::new(true),
    )?
    .world;
    let data = package
        .resources
        .session_data
        .as_ref()
        .context("missing world party data")?;
    let mut party = resonance_events::party::Party::new(data, Default::default())?;
    party.gald = 100_000;
    // Early Sylvarant party, reunited after the Sylvarant Base rescue.
    // Kratos belongs in reserve; the first four members ride in the test view.
    party.formation = [1, 2, 3, 4, 9]
        .into_iter()
        .map(|id| library.native_key::<resonance_content::characters::Entry>(id))
        .collect::<Result<_>>()?;
    party.field_leader = party.formation.first().cloned();
    party.travel.saved_formation = party.formation.clone();
    party
        .travel
        .visited_locations
        .insert(library.native_key::<resonance_content::overworld::landmarks::Landmark>(2)?);
    // The authored world declares the flight item; it is independent of story progress.
    party.items.insert(
        package
            .definition
            .rheairds_item
            .clone()
            .context("native flight fixture has no Rheairds item")?,
        1,
    );
    let mut persistent = resonance_events::PersistentState {
        party: Some(party),
        event_flags: [22].into(),
        ..Default::default()
    };
    persistent
        .memory
        .write(0x40, symphonia_script::Width::S32, 1_101_000)?;
    let state = TravelState {
        world: World::Sylvarant,
        position: Position::from_map([9770., 23500., 0.])?,
        heading: std::f32::consts::PI,
        camera_yaw: std::f32::consts::PI,
        alternate_perspective: false,
        map_display: MapDisplay::Small,
        mount: Mount::Rheairds,
        altitude: 600.,
    };
    let session = resonance_game::overworld::Session::enter(
        package.assets(state.world, &persistent)?,
        state,
        persistent,
        Default::default(),
    )?;
    let checkpoint = SceneCheckpoint::World(session.checkpoint()?);
    let header = Header {
        version: resonance_formats::save::VERSION,
        label: "Rheaird playground".into(),
        location: "Sylvarant".into(),
        played_ticks: 0,
        saved_unix_seconds: 0,
    };
    fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(output)?
        .write_all(&resonance_formats::save::encode(&header, &checkpoint)?)?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    #[ignore = "requires RESONANCE_TEST_ASSETS; validates world save creation/admission with ordinary entry mod layers"]
    fn named_world_mod_and_project_match_save_creation_browsing_and_restore() -> Result<()> {
        use resonance_content::{library::Library, prepared::Files};
        let installed = crate::test_support::installed_assets()?;
        let root = installed.as_path();
        let work = tempfile::tempdir()?;
        let project = work.path().join("entry-mod");
        resonance_content::library::init_mod(&project)?;
        let base = Library::open(root, &[])?;
        let field = base.native_key::<resonance_content::field::document::Definition>(330)?;
        let mut definition = base
            .catalogue::<resonance_content::field::document::Definition>()?
            .get(&field)?
            .clone();
        definition.entry = Some(serde_json::from_value(
            serde_json::json!({"module":"entry", "task":"run"}),
        )?);
        let path = project.join(field.entry_path());
        fs::create_dir_all(path.parent().unwrap())?;
        fs::write(path, serde_json::to_vec(&definition)?)?;
        let source = "script field; use game::story; pub task run() { story::set_flag(41, true); }";
        fs::create_dir(project.join("scripts"))?;
        fs::write(project.join("scripts/entry.sym"), source)?;
        let modification = work.path().join("mod");
        resonance_content::library::init_mod(&modification)?;
        fs::write(modification.join("layer.txt"), b"mod layer")?;
        let mods = [modification, project.clone()];
        let output = work.path().join("world.json");
        prepare_overworld_test_fixture(root, &mods, &output)?;
        let bytes = fs::read(output)?;
        resonance_formats::save::decode::<SceneCheckpoint>(&bytes)?.into_parts();
        let load = |layers: &[std::path::PathBuf]| -> Result<new_game::Session> {
            let library = Library::open_paths(root, layers)?;
            let resident = crate::loading::Resident::default();
            *resident.files.write().unwrap() = Some(Arc::new(Files::from_snapshot(
                library.snapshot(),
                || false,
                resident.diagnostics.clone(),
            )?));
            let task =
                crate::loading::Pending::start(root.into(), Some(bytes.clone()), None, &resident)?;
            crate::test_support::await_preparation(&task)
        };
        let restored = load(&mods)?;
        assert!(restored.overworld().is_some());
        assert_eq!(
            &*restored
                .files()
                .library()
                .unwrap()
                .snapshot()
                .read("layer.txt", 64)?,
            b"mod layer"
        );
        fs::write(
            project.join("scripts/entry.sym"),
            source.replace("41", "42"),
        )?;
        for layers in [&mods[..], &mods[..1]] {
            assert!(load(layers)?.overworld().is_some());
        }
        Ok(())
    }

    #[test]
    #[ignore = "requires RESONANCE_TEST_ASSETS; named test-save creation, world restore and original skit timing"]
    fn named_world_playground_uses_early_sylvarant_events_with_flight_and_gald() -> Result<()> {
        let root = crate::test_support::installed_assets()?;
        let output = tempfile::tempdir()?;
        let file = output.path().join("world.json");
        prepare_overworld_test_fixture(&root, &[], &file)?;
        let (_, checkpoint): (_, SceneCheckpoint) =
            resonance_formats::save::decode(&fs::read(file)?)?.into_parts();
        let SceneCheckpoint::World(checkpoint) = checkpoint else {
            anyhow::bail!("playground did not produce a world checkpoint");
        };
        let party = &checkpoint.progress.party;
        assert_eq!(party.gald, 100_000);
        let namespace = resonance_content::library::Library::open(&root, &[])?;
        let formation = [1, 2, 3, 4, 9]
            .into_iter()
            .map(|id| namespace.native_key::<resonance_content::characters::Entry>(id))
            .collect::<Result<Vec<_>>>()?;
        assert_eq!(party.formation, formation);
        let flight = namespace
            .catalogue::<resonance_content::overworld::document::Definition>()?
            .get(&resonance_content::resources::Key::new("world")?)?
            .rheairds_item
            .as_ref()
            .context("flight item missing")?;
        assert_eq!(party.items.get(flight), Some(&1));
        assert_eq!(checkpoint.state()?.mount, Mount::Rheairds);
        let package = crate::overworld::Package::prepare(
            &root,
            &mut Default::default(),
            || false,
            resonance_content::diagnostics::Diagnostics::new(true),
        )?
        .world;
        let persistent = checkpoint
            .progress
            .clone()
            .into_state(package.resources.session_data.as_ref().unwrap())?;
        let story = persistent.memory.read(0x40, symphonia_script::Width::S32)?;
        assert_eq!(story, 1_101_000);
        let catalog = package.resources.skits.as_ref().unwrap();
        let later_key = catalog.native_skit(829)?.clone();
        let later_journey = catalog
            .definitions
            .get(&later_key)?
            .notification
            .as_ref()
            .context("later skit notification missing")?;
        let [start, end] = later_journey.story.unwrap();
        assert!(!(start..=end).contains(&story));
        assert!((start..=end).contains(&14_000_000));
        let mut session = checkpoint.restore(&package.resources, |world, progress| {
            package.assets(world, progress)
        })?;
        // No camp is scheduled between the base rescue and the early voyage.
        // In particular the later Linkite-tree camp must not remain in the world.
        for id in [53, 54, 55, 57, 58, 60] {
            let key =
                namespace.native_key::<resonance_content::overworld::landmarks::Landmark>(id)?;
            let appearance = session.locations.appearance(&key).unwrap();
            assert_eq!(
                appearance.marker,
                resonance_content::overworld::Marker::None
            );
            assert_eq!(
                appearance.interaction,
                resonance_content::overworld::Interaction::Disabled
            );
        }
        // Cross the ambient refresh, rather than only inspecting initial data.
        for _ in 0..1250 {
            session.step(Default::default())?;
            assert!(session.player_has_control());
            if let Some(prompt) = session.skit_prompt() {
                let key = prompt.key;
                assert_ne!(key, &later_key);
                let definition = catalog
                    .definitions
                    .get(key)?
                    .notification
                    .as_ref()
                    .context("notification definition missing")?;
                assert!(
                    definition
                        .story
                        .is_none_or(|[a, b]| (a..=b).contains(&story))
                );
            }
        }
        Ok(())
    }
}

/// Silent live-loader regression observer; the source save is disposable.
pub fn run_overworld_field_probe(
    root: &Path,
    landmark: u16,
    direction: u8,
    exit_trigger: Option<u32>,
    field_override: Option<u32>,
    output: &Path,
) -> Result<()> {
    let library = resonance_content::library::Library::open(root, &[])?;
    let field_override = field_override
        .map(|id| library.native_key::<resonance_content::field::document::Definition>(id))
        .transpose()?;
    let temporary = tempfile::tempdir()?;
    let checkpoint = temporary.path().join("world.json");
    prepare_overworld_test_fixture(root, &[], &checkpoint)?;
    let mut app = super::harness::app(root, &checkpoint, output, crate::Resolution::default())?;
    app.world_mut()
        .resource_mut::<crate::RunOptions>()
        .skip_battles = true;
    app.world_mut()
        .resource_mut::<crate::RunOptions>()
        .allow_incomplete_scripts = true;
    let completed = Arc::new(std::sync::atomic::AtomicBool::new(false));
    app.insert_resource(FieldProbe {
        landmark,
        direction,
        exit_trigger,
        field_override,
        exit_requested: false,
        saw_field: false,
        entered: false,
        settled: 0,
        updates: 0,
        started: Instant::now(),
        output: output.into(),
        completed: completed.clone(),
    })
    .add_systems(Update, drive_field_probe);
    ensure!(
        app.run() == AppExit::Success && completed.load(std::sync::atomic::Ordering::Acquire),
        "world field probe did not finish"
    );
    Ok(())
}
#[derive(Resource)]
struct FieldProbe {
    landmark: u16,
    direction: u8,
    exit_trigger: Option<u32>,
    field_override: Option<resonance_content::field::document::Key>,
    exit_requested: bool,
    saw_field: bool,
    entered: bool,
    settled: u32,
    updates: u32,
    started: Instant,
    output: PathBuf,
    completed: Arc<std::sync::atomic::AtomicBool>,
}
fn drive_field_probe(world: &mut bevy::prelude::World) {
    let mut probe = world.remove_resource::<FieldProbe>().unwrap();
    probe.updates += 1;
    let result = (|| -> Result<()> {
        ensure!(
            probe.started.elapsed().as_secs() < 240,
            "world field probe timed out"
        );
        ensure!(
            !world.contains_resource::<new_game::TransitionFailure>(),
            "field preparation failed"
        );
        if !probe.entered {
            if !crate::overworld::ready(world) {
                return Ok(());
            }
            let mut session = world.resource_mut::<new_game::Session>();
            let scene = session.overworld_mut().context("world missing")?;
            let location = scene
                .session
                .events
                .resources()
                .namespace()
                .map_err(anyhow::Error::msg)?
                .native_key::<resonance_content::overworld::landmarks::Landmark>(u32::from(
                    probe.landmark,
                ))?;
            ensure!(
                scene
                    .session
                    .events
                    .enter_landmark(&location, probe.direction)?,
                "landmark unavailable"
            );
            if let Some(map) = &probe.field_override {
                for _ in 0..600 {
                    if scene.session.events.world.field_transition.is_some() {
                        break;
                    }
                    scene.session.step(Default::default())?;
                }
                let transition = scene
                    .session
                    .events
                    .world
                    .field_transition
                    .as_mut()
                    .context("landmark did not request a field")?;
                transition.map = map.clone();
                transition.position = [0.; 3];
                transition.heading = 0.;
                transition.camera = None;
            }
            probe.entered = true;
            return Ok(());
        }
        let owner = world.resource::<new_game::Session>();
        let in_world = owner.overworld().is_some();
        probe.saw_field |= !in_world;
        let dialogue = !in_world && owner.field().dialogue.values().any(|d| !d.closed);
        let controlled = !in_world && owner.field().player_has_control();
        let mut keys = world.resource_mut::<ButtonInput<KeyCode>>();
        if dialogue && probe.updates.is_multiple_of(4) {
            keys.press(KeyCode::Enter);
        } else {
            keys.release(KeyCode::Enter);
        }
        if !probe.saw_field {
            return Ok(());
        }
        if let Some(trigger) = probe.exit_trigger {
            if !in_world {
                if controlled && crate::field_view::ready(world) && !probe.exit_requested {
                    probe.settled += 1;
                    if probe.settled == 30 {
                        ensure!(
                            world
                                .resource_mut::<new_game::Session>()
                                .field_mut()
                                .events
                                .trigger(trigger, true)?,
                            "exit trigger missing"
                        );
                        probe.exit_requested = true;
                        probe.settled = 0;
                    }
                }
                return Ok(());
            }
            ensure!(probe.exit_requested, "field returned before requested exit");
        }
        if in_world && !crate::overworld::ready(world) {
            return Ok(());
        }
        let state = match super::scene_checkpoint(world) {
            Ok(state) => serde_json::to_value(state)?,
            Err(error) => {
                // A valid authored camera can forbid quicksaving while still
                // allowing exploration. Capture it too, so camera regressions
                // cannot hide behind checkpoint eligibility.
                if crate::field_view::ready(world)
                    && world
                        .resource::<new_game::Session>()
                        .field()
                        .player_has_control()
                {
                    let owner = world.resource::<new_game::Session>();
                    serde_json::json!({
                        "field": owner.field_key(),
                        "camera": format!("{:?}", owner.field().events.world.field_camera),
                        "player_position": owner.field().events.world.actors.get(&owner.field().events.world.controlled_actor).map(|a| a.position),
                        "checkpoint_error": format!("{error:#}"),
                    })
                } else {
                    if probe.updates.is_multiple_of(300) {
                        info!("Waiting for field control: {error:#}");
                    }
                    let dialogue = world.get_resource::<new_game::Session>().is_some_and(|s| {
                        s.is_field() && s.field().dialogue.values().any(|d| !d.closed)
                    });
                    let mut keys = world.resource_mut::<ButtonInput<KeyCode>>();
                    if dialogue && probe.updates.is_multiple_of(4) {
                        keys.press(KeyCode::Enter);
                    } else {
                        keys.release(KeyCode::Enter);
                    }
                    return Ok(());
                }
            }
        };
        probe.settled += 1;
        if probe.settled != 30 {
            return Ok(());
        }
        fs::write(
            probe.output.join("field.json"),
            serde_json::to_vec_pretty(&state)?,
        )?;
        let target = world.resource::<crate::Framebuffer>().0.clone();
        let path = probe.output.join("field.png");
        let completed = probe.completed.clone();
        world
            .spawn(bevy::render::view::screenshot::Screenshot(target))
            .observe(
                move |capture: On<bevy::render::view::screenshot::ScreenshotCaptured>,
                      mut exit: MessageWriter<AppExit>| {
                    capture
                        .image
                        .clone()
                        .try_into_dynamic()
                        .unwrap()
                        .save(&path)
                        .unwrap();
                    completed.store(true, std::sync::atomic::Ordering::Release);
                    exit.write(AppExit::Success);
                },
            );
        Ok(())
    })();
    world.insert_resource(probe);
    if let Err(error) = result {
        error!("World field probe failed: {error:#}");
        world.write_message(AppExit::error());
    }
}
