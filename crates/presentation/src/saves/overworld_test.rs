//! Temporary Rheaird playground; deliberately separate from normal new-game state.
use super::*;
use resonance_content::overworld::{Mount, Position, TravelState, World};
use std::{fs, path::Path, sync::Arc};

pub fn prepare_overworld_test_fixture(
    root: &Path,
    mods: &[std::path::PathBuf],
    output: &Path,
) -> Result<()> {
    ensure!(!output.exists(), "overworld test fixture already exists");
    let library = resonance_content::library::Library::open_paths(root, mods)?;
    let mut cache = crate::loading::Cache::default();
    let package = crate::overworld::Selection::default()
        .capture(
            &library,
            &mut cache,
            || false,
            resonance_content::diagnostics::Diagnostics::new(true),
        )?
        .world;
    let mut persistent = crate::new_game::story_progress(&package.menu.session, 1_101_000)?;
    persistent.event_flags.insert(22);
    let party = persistent
        .party
        .as_mut()
        .context("missing playground party")?;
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
    let state = TravelState {
        heading: std::f32::consts::PI,
        camera_yaw: std::f32::consts::PI,
        mount: Mount::Rheairds,
        altitude: 600.,
        ..TravelState::standing(World::Sylvarant, Position::from_map([9770., 23500., 0.])?)
    };
    let session = package.start(state, persistent, Default::default())?;
    let checkpoint = SceneCheckpoint::World(session.checkpoint()?);
    use std::io::Write;
    let bytes = fixture::encode("Rheaird playground", "Sylvarant", checkpoint)?;
    fs::File::create_new(output)?.write_all(&bytes)?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::test_support::{Install, observe, scenarios};
    use resonance_content::{
        field::document::EntryWhen,
        library::init_mod,
        overworld::{Interaction, Marker},
        skit::document::{Condition, Value},
    };

    // The importer checks story progress before party, location and scenario predicates.
    fn story_window(condition: &Condition) -> Option<std::ops::RangeInclusive<i64>> {
        match condition {
            Condition::All(checks) => story_window(checks.first()?),
            Condition::Range {
                value: Value::StoryProgress,
                min: Some(a),
                max: Some(b),
            } => Some(*a..=*b),
            _ => None,
        }
    }

    fn playground(install: &Install, layers: &[PathBuf]) -> Result<(Vec<u8>, SceneCheckpoint)> {
        let path = install.path("world.json");
        prepare_overworld_test_fixture(&install.root, layers, &path)?;
        let bytes = fs::read(path)?;
        let (_, save) = resonance_formats::save::decode(&bytes)?.into_parts();
        Ok((bytes, save))
    }

    scenarios! {
        "requires RESONANCE_TEST_ASSETS; world save admission and original skit timing";

        named_world_mod_and_project_match_save_creation_browsing_and_restore(i = Install::new()?) {
            {
                let project = i.path("entry-mod");
                let source = "script field; use game::story; pub task run() { story::set_flag(41, true); }";
                let script = i.entry(330, &project, EntryWhen::Arrival, source)?;
                let modification = i.path("mod");
                init_mod(&modification)?;
                fs::write(modification.join("layer.txt"), b"mod layer")?;
                let mods = [modification, project];
                let (bytes, _) = playground(i, &mods)?;
                let load = |layers: &[PathBuf]| i.load(&i.open(layers)?, &bytes);
                let restored = load(&mods)?;
            } => [
                restored.overworld().is_some(),
                &*restored.files().library().unwrap().snapshot().read("layer.txt", 64)? => b"mod layer",
            ];
            { fs::write(script, source.replace("41", "42"))?; } => [
                load(&mods)?.overworld().is_some(), load(&mods[..1])?.overworld().is_some(),
            ];
        }

        named_world_playground_uses_early_sylvarant_events_with_flight_and_gald(i = Install::new()?) {
            {
                let (_, SceneCheckpoint::World(checkpoint)) = playground(i, &[])? else {
                    anyhow::bail!("playground did not produce a world checkpoint");
                };
                let party = &checkpoint.progress.party;
                let formation = [1, 2, 3, 4, 9].into_iter()
                    .map(|id| i.base.native_key::<resonance_content::characters::Entry>(id))
                    .collect::<Result<Vec<_>>>()?;
                let flight = i.base.catalogue::<resonance_content::overworld::document::Definition>()?
                    .get(&resonance_content::resources::Key::new("world")?)?
                    .rheairds_item.as_ref().context("flight item missing")?;
            } => [
                party.gald => 100_000, party.formation => formation,
                party.items.get(flight) => Some(&1), checkpoint.state()?.mount => Mount::Rheairds,
            ];
            {
                let package = crate::test_support::capture_world(&i.base)?.world;
                let data = &package.menu.session;
                let persistent = checkpoint.progress.clone().into_state(data)?;
                let story = i64::from(persistent.memory.read(0x40, symphonia_script::Width::S32)?);
                let catalog = package.resources.skits.as_ref().unwrap();
                let later_key = catalog.native_skit(829)?.clone();
                let later = catalog.definitions.get(&later_key)?.notification.as_ref()
                    .context("later skit notification missing")?;
                let window = story_window(&later.condition).context("later skit needs a story window")?;
            } => [story => 1_101_000, !window.contains(&story), window.contains(&14_000_000)];
            {
                let mut session = checkpoint.restore(&package)?;
                // No camps between the base rescue and early voyage, including Linkite.
                for id in [53, 54, 55, 57, 58, 60] {
                    let appearance = session.locations.appearance(&i.base.native_key(id)?).unwrap();
                    observe!(appearance.marker => Marker::None, appearance.interaction => Interaction::Disabled);
                }
                // Follow prompts through the ambient refresh.
                for _ in 0..1250 {
                    session.step(Default::default())?;
                    assert!(session.player_has_control());
                    if let Some(prompt) = session.skit_prompt() {
                        assert_ne!(prompt.key, &later_key);
                        let notice = catalog.definitions.get(prompt.key)?.notification.as_ref()
                            .context("notification definition missing")?;
                        assert!(story_window(&notice.condition).is_none_or(|range| range.contains(&story)));
                    }
                }
            } => [session.player_has_control()];
        }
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
    let mut app = replay::probe(root, output, Some(&checkpoint), None)?;
    let mut options = app.world_mut().resource_mut::<crate::RunOptions>();
    options.skip_battles = true;
    options.allow_incomplete_scripts = true;
    use bevy::prelude::World as AppWorld;
    use resonance_content::overworld::landmarks::Landmark;
    use std::sync::atomic::{AtomicBool, Ordering};
    enum Stage {
        Waiting,
        Entering,
        Field,
        Exiting,
    }
    let started = Instant::now();
    let output = output.to_owned();
    let completed = Arc::new(AtomicBool::new(false));
    let finished = completed.clone();
    let mut stage = Stage::Waiting;
    let mut settled = 0;
    let mut updates = 0u32;
    let mut step = move |world: &mut AppWorld| -> Result<()> {
        updates += 1;
        ensure!(
            started.elapsed().as_secs() < 240,
            "world field probe timed out"
        );
        ensure!(
            !world.contains_resource::<new_game::TransitionFailure>(),
            "field preparation failed"
        );
        if matches!(stage, Stage::Waiting) {
            if !crate::overworld::ready(world) {
                return Ok(());
            }
            let mut session = world.resource_mut::<new_game::Session>();
            let scene = &mut session.overworld_mut().context("world missing")?.session;
            let namespace = scene
                .events
                .resources()
                .namespace()
                .map_err(anyhow::Error::msg)?;
            let location = namespace.native_key::<Landmark>(u32::from(landmark))?;
            ensure!(
                scene.events.enter_landmark(&location, direction)?,
                "landmark unavailable"
            );
            if let Some(map) = &field_override {
                for _ in 0..600 {
                    if scene.events.world.field_transition.is_some() {
                        break;
                    }
                    scene.step(Default::default())?;
                }
                let transition = scene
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
            stage = Stage::Entering;
            return Ok(());
        }
        let owner = world.resource::<new_game::Session>();
        let in_world = owner.overworld().is_some();
        if !in_world && matches!(stage, Stage::Entering) {
            stage = Stage::Field;
        }
        let dialogue = !in_world && owner.field().dialogue.values().any(|d| !d.closed);
        let controlled = !in_world && owner.field().player_has_control();
        let mut keys = world.resource_mut::<ButtonInput<KeyCode>>();
        if dialogue && updates.is_multiple_of(4) {
            keys.press(KeyCode::Enter);
        } else {
            keys.release(KeyCode::Enter);
        }
        if matches!(stage, Stage::Entering) {
            return Ok(());
        }
        if let Some(trigger) = exit_trigger {
            if !in_world {
                if controlled && crate::field_view::ready(world) && matches!(stage, Stage::Field) {
                    settled += 1;
                    if settled == 30 {
                        let mut session = world.resource_mut::<new_game::Session>();
                        ensure!(
                            session.field_mut().events.trigger(trigger, true)?,
                            "exit trigger missing"
                        );
                        stage = Stage::Exiting;
                        settled = 0;
                    }
                }
                return Ok(());
            }
            ensure!(
                matches!(stage, Stage::Exiting),
                "field returned before requested exit"
            );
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
                if crate::field_view::ready(world) && controlled {
                    let owner = world.resource::<new_game::Session>();
                    let field = &owner.field().events.world;
                    serde_json::json!({
                        "field": owner.field_key(),
                        "camera": format!("{:?}", field.field_camera),
                        "player_position": field.actors.get(&field.controlled_actor).map(|a| a.position),
                        "checkpoint_error": format!("{error:#}"),
                    })
                } else {
                    if updates.is_multiple_of(300) {
                        info!("Waiting for field control: {error:#}");
                    }
                    return Ok(());
                }
            }
        };
        settled += 1;
        if settled != 30 {
            return Ok(());
        }
        fs::write(
            output.join("field.json"),
            serde_json::to_vec_pretty(&state)?,
        )?;
        let target = world.resource::<crate::Framebuffer>().0.clone();
        let path = output.join("field.png");
        let completed = finished.clone();
        world
            .spawn(bevy::render::view::screenshot::Screenshot(target))
            .observe(crate::screenshot::Delivery::Exit(completed).to(path));
        Ok(())
    };
    app.add_systems(Update, move |world: &mut AppWorld| {
        if let Err(error) = step(world) {
            error!("World field probe failed: {error:#}");
            world.write_message(AppExit::error());
        }
    });
    ensure!(
        app.run() == AppExit::Success && completed.load(Ordering::Acquire),
        "world field probe did not finish"
    );
    Ok(())
}
