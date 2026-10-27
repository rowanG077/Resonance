use super::super::saves::assert_checkpoint;
use super::*;
use resonance_content::library::init_mod;
use resonance_events::input::{Button, Buttons};
use resonance_game::field::FieldInput;
use resonance_game::overworld::travel::is_airborne;
use std::collections::BTreeMap;

use crate::saves::title::selector_tests;
use crate::test_support::{asset_root, encode_field_save, field_checkpoint};

mod replay_preferences;

impl Session {
    pub(crate) fn reload(&mut self, _root: &Path, checkpoint: FieldCheckpoint) -> Result<()> {
        let candidate = Self::load_prepared(self.field_package().clone(), Some(checkpoint), None)?;
        self.replace_loaded(candidate);
        Ok(())
    }
}

fn assert_shared_definitions(session: &Session) {
    let resources = session.field().events.resources();
    assert!(Arc::ptr_eq(
        &session.field_package().data,
        resources.session_data.as_ref().unwrap()
    ));
    assert!(Arc::ptr_eq(
        session.data().rules.as_ref().unwrap(),
        session.field().menu_data().unwrap()
    ));
}

fn native_field(root: &Path, original: u32) -> resonance_content::field::document::Key {
    let library = resonance_content::library::Library::open(root, &[]).unwrap();
    library
        .native_key::<resonance_content::field::document::Definition>(original)
        .unwrap()
}

fn native_key<T: resonance_content::resources::Resource>(
    library: &resonance_content::library::Library,
    original: u32,
) -> Result<resonance_content::resources::Key<T>> {
    resonance_events::ResourceLibrary {
        library: Some(library.clone()),
        ..Default::default()
    }
    .key(&(original as i32).into())
    .map_err(anyhow::Error::msg)
}

#[test]
#[ignore = "requires current opening field/menu assets; no output devices"]
fn malformed_optional_label_is_admitted_before_startup_and_rejected_on_use() -> Result<()> {
    use resonance_content::{
        diagnostics::Diagnostics,
        menu_data::{ItemUse, MenuData},
    };
    use resonance_game::menu::{Menu, Page, Resources};
    let root = asset_root();
    let field = native_field(&root, 332);
    let healthy = FieldPackage::prepare(&root, &field, &mut Default::default(), || false)?.files;
    let mut checkpoint = field_checkpoint(&healthy)?;
    let original = MenuData::load(&healthy)?;
    let item = original
        .items
        .iter()
        .find_map(|(key, item)| {
            matches!(item.field_use, Some(ItemUse::EncounterRate { rate: 1 })).then(|| key.clone())
        })
        .context("fixture has no Holy Bottle")?;
    checkpoint.progress.party.items = [(item.clone(), 1)].into();
    let item_ui = original.item_ui_handle(&item)?;
    let namespace = healthy.library().context("fixture namespace is missing")?;
    let bad_title: resonance_content::titles::Key = native_key(namespace, 1)?;
    let good_title: resonance_content::titles::Key = native_key(namespace, 2)?;
    let shop: resonance_content::menu_data::world_map::ShopKey = native_key(namespace, 0)?;
    let bad_recipe: resonance_content::cooking::Key = native_key(namespace, 0)?;
    let good_recipe: resonance_content::cooking::Key = native_key(namespace, 1)?;
    let mut source = namespace.snapshot();
    let mut read = |path: &str| {
        source.json::<serde_json::Value>(path, resonance_content::preparation::JSON_LIMIT)
    };
    let mut document = read(resonance_content::menu_data::PRESENTATION_PATH)?;
    document["labels"]["holy_aura"] = serde_json::json!({"unexpected": "object"});
    let mut world_map = read(resonance_content::menu_data::WORLD_MAP_PATH)?;
    world_map["names"]["sylvarant"] = serde_json::json!(false);
    let mut titles = read(&bad_title.entry_path())?;
    titles["text"]["description"] = false.into();
    let mut strategy = read(resonance_content::strategy::PATH)?;
    strategy["keyboard"]["rows"] = serde_json::json!([1, 2]);
    let mut ex = read(resonance_content::ex_skills::PATH)?;
    ex["labels"]["title"] = serde_json::json!({"unexpected": "object"});
    document["status"]["technical_type"] = false.into();
    let mut cooking = read(&bad_recipe.entry_path())?;
    cooking["text"]["description"] = false.into();
    let overrides = tempfile::tempdir()?;
    init_mod(overrides.path())?;
    for (path, value) in [
        (resonance_content::menu_data::PRESENTATION_PATH, &document),
        (resonance_content::menu_data::WORLD_MAP_PATH, &world_map),
        (&bad_title.entry_path(), &titles),
        (&bad_recipe.entry_path(), &cooking),
        (resonance_content::ex_skills::PATH, &ex),
        (resonance_content::strategy::PATH, &strategy),
    ] {
        let physical = overrides.path().join(path);
        std::fs::create_dir_all(physical.parent().unwrap())?;
        std::fs::write(physical, serde_json::to_vec_pretty(value)?)?;
    }
    let library =
        resonance_content::library::Library::open_paths(&root, &[overrides.path().to_owned()])?;
    for paranoid in [false, true] {
        let diagnostics = Diagnostics::new(paranoid);
        let loaded = FieldPackage::capture(
            &library,
            &field,
            &mut Default::default(),
            || false,
            diagnostics.clone(),
        )
        .and_then(|package| {
            Session::load_prepared(Arc::new(package), Some(checkpoint.clone()), None)
        });
        assert!(
            diagnostics
                .entries()
                .iter()
                .any(|entry| entry.scope == "menu label holy_aura")
        );
        if paranoid {
            assert!(loaded.is_err());
            continue;
        }
        let session = loaded?;
        assert_shared_definitions(&session);
        assert!(
            session
                .field()
                .menu_data()
                .unwrap()
                .label("holy_aura")
                .is_err()
        );
        assert!(
            session
                .field()
                .menu_data()
                .unwrap()
                .presentation
                .world_map
                .is_none()
        );
        assert!(
            session
                .field()
                .menu_data()
                .unwrap()
                .world_map_text()
                .is_err()
        );
        assert!(
            session
                .field()
                .menu_data()
                .unwrap()
                .title_text(&bad_title)
                .is_err()
        );
        assert_eq!(
            session
                .field()
                .menu_data()
                .unwrap()
                .title_text(&good_title)?
                .name,
            original.title_text(&good_title)?.name
        );
        assert_eq!(
            session.field().menu_data().unwrap().shop_text(&shop)?,
            original.shop_text(&shop)?
        );
        assert!(
            session
                .field()
                .menu_data()
                .unwrap()
                .strategy_text()?
                .keyboard()
                .is_err()
        );
        assert_eq!(
            session.field().menu_data().unwrap().strategy_presets()?,
            original.strategy_presets()?
        );
        assert!(
            session
                .field()
                .menu_data()
                .unwrap()
                .ex_skill_text()
                .is_err()
        );
        assert!(session.field().menu_data().unwrap().status_text().is_err());
        assert!(
            session
                .field()
                .menu_data()
                .unwrap()
                .cooking_text()?
                .recipe(&bad_recipe)
                .is_err()
        );
        assert_eq!(
            session
                .field()
                .menu_data()
                .unwrap()
                .cooking_text()?
                .recipe(&good_recipe)?
                .name,
            original.cooking_text()?.recipe(&good_recipe)?.name
        );
        assert_eq!(
            session.field().menu_data().unwrap().items_text()?.items[&item]
                .as_ref()
                .unwrap()
                .name,
            original.items_text()?.items[&item].as_ref().unwrap().name
        );
        let mut menu = Menu::new(
            Page::Items,
            Some(resonance_game::Checkpoint::Field(checkpoint.clone())),
            false,
        );
        menu.resources = Some(Arc::new(Resources {
            session: session.data().clone(),
            data: session.field().menu_data().unwrap().clone(),
            files: session.files(),
            scripts: Some(session.field_package().menu_scripts.clone()),
        }));
        let category = original.items[&item].inventory_category().unwrap();
        menu.ui.set("menu::items_state::category", category as i32);
        let before = serde_json::to_vec(&menu.checkpoint.as_ref().unwrap().progress().party)?;
        assert_eq!(menu.inventory_items(category as usize, false), [item_ui]);
        assert_eq!(
            menu.step(FieldInput {
                pressed_buttons: [resonance_events::input::Button::Accept].into(),
                ..Default::default()
            }),
            Some(4)
        );
        assert!(
            menu.notice
                .as_deref()
                .is_some_and(|notice| notice.contains("Item notice unavailable"))
        );
        assert!(menu.take_failure().is_none());
        assert_eq!(
            serde_json::to_vec(&menu.checkpoint.as_ref().unwrap().progress().party)?,
            before
        );
        assert_eq!(menu.page(), Page::Items);
        assert!(
            diagnostics
                .entries()
                .iter()
                .any(|entry| entry.scope == "Item notice unavailable")
        );
        menu.step(FieldInput {
            pressed_buttons: [resonance_events::input::Button::Cancel].into(),
            ..Default::default()
        });
        assert!(menu.notice.is_none());
        menu.step(FieldInput {
            pressed_buttons: [resonance_events::input::Button::Cancel].into(),
            ..Default::default()
        });
        menu.step(FieldInput {
            pressed_buttons: [resonance_events::input::Button::Cancel].into(),
            ..Default::default()
        });
        for _ in 0..60 {
            if menu.page() == Page::Main {
                break;
            }
            menu.step(FieldInput::default());
        }
        assert_eq!(menu.page(), Page::Main);

        let invalid_gameplay = tempfile::tempdir()?;
        init_mod(invalid_gameplay.path())?;
        let path = invalid_gameplay.path().join(item.entry_path());
        std::fs::create_dir_all(path.parent().unwrap())?;
        std::fs::write(path, serde_json::to_vec(&"malformed gameplay record")?)?;
        assert!(
            resonance_content::library::Library::open_paths(
                &root,
                &[invalid_gameplay.path().to_owned()]
            )
            .is_err()
        );
    }
    Ok(())
}

#[test]
#[ignore = "requires current cooked fields; no window or audio device"]
fn authored_entries_prepare_on_loading_and_refresh_the_active_field() {
    use super::super::loading::{Pending, Resident, Task};
    use std::{
        fs, thread,
        time::{Duration, Instant},
    };
    fn finish<T: Send + 'static>(task: Task<T>) -> Result<T> {
        let started = Instant::now();
        loop {
            if let Some(result) = task.poll()? {
                return result;
            }
            ensure!(
                started.elapsed() < Duration::from_secs(30),
                "field preparation timed out"
            );
            thread::sleep(Duration::from_millis(1));
        }
    }
    let source_root = tempfile::tempdir().unwrap();
    init_mod(source_root.path()).unwrap();
    let root = asset_root();
    let field = native_field(&root, 332);
    let mut definition = resonance_content::library::Library::open(&root, &[])
        .unwrap()
        .catalogue::<resonance_content::field::document::Definition>()
        .unwrap()
        .get(&field)
        .unwrap()
        .clone();
    definition.entry = Some(
        serde_json::from_value(serde_json::json!({
            "module":"entry", "task":"run", "on":"entry"
        }))
        .unwrap(),
    );
    let path = source_root.path().join(field.entry_path());
    fs::create_dir_all(path.parent().unwrap()).unwrap();
    fs::write(path, serde_json::to_vec(&definition).unwrap()).unwrap();
    let source = "script field; use game::story; use game::field; pub task run() { await field::wait_ticks(ticks(2)); story::set_flag(2000, true); }";
    fs::create_dir(source_root.path().join("scripts")).unwrap();
    fs::write(source_root.path().join("scripts/entry.sym"), source).unwrap();
    let files = FieldPackage::prepare(&root, &field, &mut Default::default(), || false)
        .unwrap()
        .files;
    let mut saved = field_checkpoint(&files).unwrap();
    saved.progress.event_flags.remove(&2000);
    saved.progress.event_flags.remove(&2001);
    let bytes = encode_field_save("Authored entry fixture", "Iselia", saved).unwrap();
    let library =
        resonance_content::library::Library::open_paths(&root, &[source_root.path().to_owned()])
            .unwrap();
    let resident = Resident::default();
    *resident.files.write().unwrap() = Some(Arc::new(
        Files::from_snapshot(library.snapshot(), || false, resident.diagnostics.clone()).unwrap(),
    ));
    let mut session =
        finish(Pending::start(root.clone(), Some(bytes.clone()), None, &resident).unwrap())
            .unwrap();
    assert_shared_definitions(&session);
    assert!(!session.field().player_has_control());
    assert!(session.field().checkpoint().is_err());
    assert!(!session.field().events.world.event_flags.contains(&2000));
    for _ in 0..3 {
        session.field_mut().step(Default::default()).unwrap();
    }
    assert!(session.field().events.world.event_flags.contains(&2000));
    assert!(session.field().player_has_control());

    fs::write(
        source_root.path().join("scripts/entry.sym"),
        source.replace("2000", "2001"),
    )
    .unwrap();
    // The same loader must read the edit while the running session keeps its program.
    let mut changed =
        finish(Pending::start(root.clone(), Some(bytes.clone()), None, &resident).unwrap())
            .unwrap();
    for _ in 0..3 {
        changed.field_mut().step(Default::default()).unwrap();
    }
    assert!(changed.field().events.world.event_flags.contains(&2001));
    assert!(!changed.field().events.world.event_flags.contains(&2000));
    assert!(session.field().events.world.event_flags.contains(&2000));
    assert!(!session.field().events.world.event_flags.contains(&2001));
    assert!(session.field().player_has_control());

    fs::write(
        source_root.path().join("scripts/entry.sym"),
        "script field; use game::field; pub task run() { await field::notice(\"☃\"); }",
    )
    .unwrap();
    let rejected = finish(Pending::start(root, Some(bytes), None, &resident).unwrap());
    let message = format!("{:#}", rejected.err().unwrap());
    assert!(message.contains("prepare field entry"), "{message}");
    assert!(
        session.field().player_has_control(),
        "failed preparation leaves the active field usable"
    );
}

#[test]
#[ignore = "requires cooked classroom assets; no window or audio device"]
fn checkpoint_restarts_live_session_and_rejects_invalid_loads_atomically() {
    let root = asset_root();
    let classroom = native_field(&root, 340);
    let library = resonance_content::library::Library::open(&root, &[]).unwrap();
    let session = Session::capture_start(
        &library,
        None,
        None,
        &mut Default::default(),
        Default::default(),
        || false,
    )
    .unwrap();
    assert_shared_definitions(&session);
    let mut app = App::new();
    let options = crate::test_support::run_options(&root);
    let mut resident = crate::loading::Resident::default();
    resident.library = Some(library);
    app.insert_resource(options)
        .insert_resource(session)
        .init_resource::<Assets<crate::field_audio::FieldSource>>()
        .insert_resource(resident)
        .add_systems(Update, transition);
    for tick in 0..3000 {
        if app.world().resource::<Session>().field_key() == Some(&classroom) {
            break;
        }
        if !app
            .world()
            .contains_resource::<super::super::loading::FieldPending>()
        {
            app.world_mut()
                .resource_mut::<Session>()
                .field_mut()
                .step(FieldInput {
                    pressed_buttons: Buttons::default().with(Button::Accept, tick % 120 == 0),
                    ..Default::default()
                })
                .unwrap();
        }
        app.update();
        let began = std::time::Instant::now();
        while app
            .world()
            .contains_resource::<super::super::loading::FieldPending>()
        {
            assert!(began.elapsed().as_secs() < 30, "field preparation stalled");
            app.update();
            std::thread::yield_now();
        }
    }
    let mut session = app.world_mut().resource_mut::<Session>();
    assert_eq!(session.field_key(), Some(&classroom));
    assert!(session.field().checkpoint().is_err());
    for tick in 0..20_000 {
        if session.field().checkpoint().is_ok() {
            break;
        }
        if let Some(movie) = &session.field().events.world.movie
            && movie.operation.is_pending()
        {
            movie.operation.complete(None).unwrap();
        }
        session
            .field_mut()
            .step(FieldInput {
                pressed_buttons: Buttons::default().with(Button::Accept, tick % 120 == 0),
                ..Default::default()
            })
            .unwrap();
        session.field_mut().events.world.audio_commands.clear();
    }
    let checkpoint = session.field().checkpoint().unwrap();
    // Menu ownership freezes the field and rejects saving immediately. It must
    // never turn a request made in a menu into a deferred exploration save.
    session
        .field_mut()
        .step(FieldInput {
            pressed_buttons: [Button::Menu].into(),
            ..Default::default()
        })
        .unwrap();
    assert!(session.field().menu.is_some());
    let mut menu_updates = 1;
    assert!(
        session
            .field()
            .checkpoint()
            .unwrap_err()
            .to_string()
            .contains("menu")
    );
    let paused_tick = session.field().events.tick();
    for _ in 0..30 {
        session
            .field_mut()
            .step(FieldInput {
                direction: [1., 0.],
                ..Default::default()
            })
            .unwrap();
        menu_updates += 1;
        assert_eq!(session.field().events.tick(), paused_tick);
        assert!(session.field().checkpoint().is_err());
    }
    session
        .field_mut()
        .step(FieldInput {
            pressed_buttons: [Button::Cancel].into(),
            ..Default::default()
        })
        .unwrap();
    menu_updates += 1;
    for _ in 0..60 {
        if session.field().menu.is_none() {
            break;
        }
        assert!(session.field().checkpoint().is_err());
        session.field_mut().step(Default::default()).unwrap();
        menu_updates += 1;
        assert_eq!(session.field().events.tick(), paused_tick);
    }
    assert!(
        session.field().menu.is_none(),
        "menu did not finish closing"
    );
    let resumed = session.field().checkpoint().unwrap();
    assert_eq!(resumed.position, checkpoint.position);
    assert_eq!(resumed.progress.tick, checkpoint.progress.tick);
    assert_eq!(resumed.played_ticks, checkpoint.played_ticks + menu_updates);
    let bytes =
        encode_field_save("Classroom exploration", "Iselia school", checkpoint.clone()).unwrap();
    if let Some(output) = std::env::var_os("RESONANCE_CHECKPOINT_OUTPUT") {
        std::fs::write(output, &bytes).unwrap();
    }
    let assert_restored = |loaded: &Session| {
        assert_shared_definitions(loaded);
        assert_checkpoint(&loaded.field().checkpoint().unwrap(), &checkpoint).unwrap();
        assert_eq!(loaded.field().play_time.session(), 0);
        assert!(!loaded.movie_owns_audio());
        assert!(loaded.pending_movie.is_none());
    };
    // Load and publish a replacement through the production candidate constructor.
    let mut cold_cache = super::super::loading::Cache::default();
    let package =
        FieldPackage::prepare(&root, &checkpoint.field, &mut cold_cache, || false).unwrap();
    let (_, crate::saves::SceneCheckpoint::Field(saved)) = resonance_formats::save::decode(&bytes)
        .unwrap()
        .into_parts()
    else {
        panic!("expected field save")
    };
    let cold = Session::load_prepared(Arc::new(package), Some(saved), None).unwrap();
    assert_restored(&cold);
    session.replace_loaded(cold);
    assert_restored(&session);
    // Both aisle crossings have empty source handlers. A neutral pose update
    // can queue one, but it must not turn a valid exploration save into an error.
    for position in [[-88., -229., 0.], [-147., 79., 0.]] {
        let mut aisle = checkpoint.clone();
        aisle.position = position;
        aisle.heading = 180.;
        session.reload(&root, aisle).unwrap();
        let restored = session.field().checkpoint().unwrap();
        assert_eq!(restored.position, position);
        assert_eq!(restored.heading, 180.);
        assert_eq!(
            restored.progress.script_globals,
            checkpoint.progress.script_globals
        );
        assert_eq!(restored.played_ticks, checkpoint.played_ticks);
        session.field_mut().step(Default::default()).unwrap();
        assert!(session.field().checkpoint().is_ok());
    }
    session.reload(&root, checkpoint.clone()).unwrap();
    session
        .field_mut()
        .step(FieldInput {
            direction: [1., 0.],
            ..Default::default()
        })
        .unwrap();
    let walking = session
        .field()
        .checkpoint()
        .expect("walking permits saving");
    assert_ne!(walking.position, checkpoint.position);
    session.reload(&root, walking.clone()).unwrap();
    assert_eq!(
        session.field().checkpoint().unwrap().position,
        walking.position
    );
    session.reload(&root, checkpoint.clone()).unwrap();
    let mut invalid = checkpoint.clone();
    invalid.field = resonance_content::field::document::Key::new("fields/missing").unwrap();
    assert!(session.reload(&root, invalid).is_err());
    let mut invalid = checkpoint.clone();
    invalid.position[0] = f32::NAN;
    assert!(session.reload(&root, invalid).is_err());
    let mut invalid = checkpoint.clone();
    invalid.camera.as_mut().unwrap().fov_degrees = f32::NAN;
    assert!(session.reload(&root, invalid).is_err());
    assert_checkpoint(&session.field().checkpoint().unwrap(), &checkpoint).unwrap();
    let mut foreground = checkpoint.clone();
    foreground.position = [-540., -320., 0.];
    let error = session.reload(&root, foreground).unwrap_err();
    // The doorway scene takes control and stages Genis before speaking. Its
    // movement can outlast initialization's bound before dialogue is visible.
    assert!(
        matches!(
            error.root_cause().to_string().as_str(),
            "saved progression restarts a foreground event"
                | "checkpoint unavailable during a scripted event"
        ),
        "the doorway scene must reject loading while it owns control: {error:#}"
    );
    let after = session.field().checkpoint().unwrap();
    assert_eq!(after.position, checkpoint.position);
    assert_eq!(
        after.progress.script_globals,
        checkpoint.progress.script_globals
    );

    // The real doorway event, village exits and classroom revisit share the
    // same package/entry path as the player. Dialogue advances normally here;
    // visual timing and walking across trigger boundaries have separate cases.
    let mut cache = Default::default();
    for (key, confirmed, map, story) in [
        (3001, false, 340, 2000),
        (1000, true, 332, 2500),
        (1001, false, 330, 2500),
        (1002, false, 332, 2500),
        (1011, true, 340, 2500),
    ] {
        let expected = native_field(&root, map);
        assert!(
            session.field_mut().events.trigger(key, confirmed).unwrap(),
            "trigger {key} is unavailable"
        );
        for tick in 0..20_000 {
            if let Some(request) = &session.field().events.world.field_transition {
                let package = Arc::new(
                    FieldPackage::prepare(&root, &request.map, &mut cache, || false).unwrap(),
                );
                session.change_field(package).unwrap();
                assert_shared_definitions(&session);
            }
            session
                .field_mut()
                .step(FieldInput {
                    pressed_buttons: Buttons::default().with(Button::Accept, tick % 120 == 0),
                    ..Default::default()
                })
                .unwrap();
            session.field_mut().events.world.audio_commands.clear();
            if session.field_key() == Some(&expected)
                && session.field().story_progress().unwrap() == story
                && session.field().checkpoint().is_ok()
            {
                break;
            }
        }
        assert_eq!(session.field_key(), Some(&expected));
        assert_eq!(session.field().story_progress().unwrap(), story);
        // Every authored scenery layer keeps its reserved script identity.
        for (actor, section) in [(999996, 0), (999997, 10), (999980, 12), (999998, 2)] {
            if session
                .field_assets()
                .parts
                .iter()
                .any(|part| u32::from(part.resource) == section)
            {
                assert_eq!(
                    session.field().events.world.actors[&actor].resource,
                    Some(resonance_content::field::SCENERY_RESOURCE_BASE + section)
                );
            }
        }
        let checkpoint = session.field().checkpoint().unwrap();
        session
            .reload(&root, checkpoint.clone())
            .unwrap_or_else(|error| {
                panic!("restore after trigger {key} to field {map}, story {story}: {error:#}")
            });
        assert_eq!(
            session.field().checkpoint().unwrap().position,
            checkpoint.position
        );
        assert!(!session.movie_owns_audio());
        if key == 1000 {
            // Enter the memory circle before its first-use notice has been seen.
            // Checkpoint must reject the notice, then preserve its completion
            // without serializing a dialogue operation or VM stack.
            let player = session.field().events.world.controlled_actor;
            session
                .field_mut()
                .events
                .world
                .actors
                .get_mut(&player)
                .unwrap()
                .position = [1968.5966, 1005.5622, 0.];
            session.field_mut().step(FieldInput::default()).unwrap();
            assert!(session.field().checkpoint().is_err());
            assert!(!session.field().events.world.event_flags.contains(&0x208));
            for _ in 0..1200 {
                session.field_mut().step(FieldInput::default()).unwrap();
                assert!(session.field().checkpoint().is_err());
                if session
                    .field()
                    .dialogue
                    .values()
                    .any(|d| d.fully_revealed() && d.accepts_input())
                {
                    break;
                }
            }
            session
                .field_mut()
                .step(FieldInput {
                    pressed_buttons: [Button::Accept].into(),
                    ..Default::default()
                })
                .unwrap();
            assert!(session.field().checkpoint().is_err());
            for _ in 0..16 {
                session.field_mut().step(FieldInput::default()).unwrap();
                if session.field().checkpoint().is_ok() {
                    break;
                }
            }
            let at_circle = session.field().checkpoint().unwrap();
            assert!(at_circle.progress.event_flags.contains(&0x208));
            session.reload(&root, at_circle.clone()).unwrap();
            let mut cold = Session::load_prepared(
                session.field_package().clone(),
                Some(at_circle.clone()),
                None,
            )
            .unwrap();
            for field in [session.field_mut(), cold.field_mut()] {
                let published = field.checkpoint().unwrap();
                assert_checkpoint(&published, &at_circle).unwrap();
                assert!(
                    field
                        .events
                        .world
                        .save_points
                        .iter()
                        .any(|point| point.active)
                );
                for _ in 0..8 {
                    field.step(Default::default()).unwrap();
                }
                let continued = field.checkpoint().unwrap();
                assert!(continued.progress.tick > published.progress.tick);
                assert!(continued.played_ticks > published.played_ticks);
                assert_ne!(
                    continued.progress.random_state,
                    published.progress.random_state
                );
            }
            assert!(
                session
                    .field()
                    .events
                    .world
                    .dialogue
                    .values()
                    .all(|d| !d.operation.is_pending())
            );
            session.reload(&root, checkpoint).unwrap();
        }
    }
}

#[test]
#[ignore = "requires the imported Steam Iselia fields; registry/loader coverage, no output devices"]
fn connected_iselia_packages_preserve_locks_shop_and_both_cooking_choices() {
    use super::super::loading::Cache;
    use resonance_content::diagnostics::Diagnostics;
    use resonance_events::{PersistentState, party::Party};
    use std::collections::BTreeSet;

    #[derive(Default)]
    struct Observed {
        pages: BTreeSet<String>,
        shops: BTreeSet<resonance_content::menu_data::world_map::ShopKey>,
        choices: BTreeMap<u64, u8>,
    }
    fn assert_camera(field: &FieldSession, expected: [f32; 6]) {
        let camera = field.events.world.field_camera.as_ref().unwrap();
        for (actual, expected) in camera
            .position
            .into_iter()
            .chain(camera.target)
            .zip(expected)
        {
            assert!(
                (actual - expected).abs() < 0.001,
                "camera {actual} != {expected}"
            );
        }
    }
    let root = asset_root();
    let library = resonance_content::library::Library::open(&root, &[]).unwrap();
    let prepare = |key: &_, cache: &mut Cache| {
        FieldPackage::capture(&library, key, cache, || false, Diagnostics::new(true)).unwrap()
    };
    let neighborhood = library.native_key(332).unwrap();
    let entrance = library.native_key(331).unwrap();
    let settle = |cache: &mut Cache, session: &mut Session, choice: u8| -> Observed {
        let mut observed = Observed::default();
        for tick in 0..20_000 {
            if let Some(request) = &session.field().events.world.field_transition {
                let neighborhood_entry =
                    session.field_key() == Some(&neighborhood) && request.map == entrance;
                let package = Arc::new(prepare(&request.map, cache));
                session.change_field(package).unwrap();
                assert_shared_definitions(session);
                if neighborhood_entry {
                    // Steam field 332 sets the entrance orbit (336, 0, 346),
                    // distance 1661, and separate eye and target X minima.
                    assert_camera(
                        session.field(),
                        [-249., 1550.6742, 762.5896, 115., 3023., 87.],
                    );
                }
            }
            let field = session.field_mut();
            for page in field.dialogue.values().filter(|page| !page.closed) {
                observed.pages.insert(page.current().text());
            }
            if let Some(shop) = &field.shop {
                observed.shops.insert(shop.id.clone());
            }
            let mut direction = [0., 0.];
            let mut choosing = false;
            for pending in field
                .events
                .world
                .choices
                .values()
                .filter(|c| c.operation.is_pending())
            {
                choosing = true;
                let selected = pending.selection.lines().unwrap().selected_line
                    - pending.selection.lines().unwrap().first_line;
                assert!(
                    choice
                        <= pending.selection.lines().unwrap().last_line
                            - pending.selection.lines().unwrap().first_line
                );
                observed.choices.insert(pending.operation.id(), selected);
                direction[1] = match selected.cmp(&choice) {
                    std::cmp::Ordering::Less => -1.,
                    std::cmp::Ordering::Greater => 1.,
                    std::cmp::Ordering::Equal => 0.,
                };
            }
            let ready = field.dialogue.values().any(|page| {
                !page.closed && !page.persistent && page.fully_revealed() && page.voice_finished()
            });
            let in_menu = field.menu_is_open();
            field
                .step(if tick % 30 == 10 {
                    FieldInput {
                        direction,
                        pressed_buttons: Buttons::default()
                            .with(
                                Button::Accept,
                                !in_menu && direction == [0., 0.] && (choosing || ready),
                            )
                            .with(Button::Cancel, in_menu),
                        ..Default::default()
                    }
                } else {
                    FieldInput::default()
                })
                .unwrap();
            field.events.world.audio_commands.clear();
            if field.checkpoint().is_ok() {
                return observed;
            }
        }
        panic!(
            "field {} stalled: {:?}",
            session.scene_name(),
            session.field().events.pending_operations()
        );
    };

    let mut cache = Cache::default();
    let classroom = library.native_key(340).unwrap();
    let package = prepare(&classroom, &mut cache);
    let data = &package.data;
    let mut persistent = PersistentState {
        party: Some(Party::new(data, Default::default()).unwrap()),
        ..Default::default()
    };
    persistent
        .memory
        .write(0x40, symphonia_script::Width::S32, 1000)
        .unwrap();
    let mut field = package
        .enter(FieldEntry {
            persistent,
            position: [-52., -619., 0.],
            available_fields: package.files.catalogue().unwrap().clone(),
            ..Default::default()
        })
        .unwrap();
    for _ in 0..1000 {
        field.step(Default::default()).unwrap();
        field.events.world.audio_commands.clear();
        if field.checkpoint().is_ok() {
            break;
        }
    }
    let mut session =
        Session::load_prepared(Arc::new(package), Some(field.checkpoint().unwrap()), None).unwrap();
    let mut visited = BTreeSet::from([classroom]);
    macro_rules! hop {
        ($key:expr, $confirmed:expr, $map:expr, $choice:expr) => {{
            assert!(
                session
                    .field_mut()
                    .events
                    .trigger($key, $confirmed)
                    .unwrap()
            );
            let observed = settle(&mut cache, &mut session, $choice);
            let expected = library.native_key($map).unwrap();
            assert_eq!(session.field_key(), Some(&expected), "trigger {}", $key);
            visited.insert(expected);
            observed
        }};
        ($key:expr, $confirmed:expr, $map:expr) => {
            hop!($key, $confirmed, $map, 0)
        };
    }
    // Exact source registry transitions, not a claim of natural walking coverage.
    hop!(3001, false, 340);
    assert_eq!(session.field().story_progress().unwrap(), 2000);
    hop!(1000, true, 332);
    hop!(1005, false, 331);
    hop!(1002, false, 332);
    hop!(1001, false, 330);
    assert_eq!(session.field().story_progress().unwrap(), 2500);
    assert!(
        hop!(2002, true, 330)
            .pages
            .iter()
            .any(|p| p.contains("locked"))
    );
    hop!(2001, true, 333);
    // The shop entrance supplies no camera template. Its script relies on the
    // standard shoulder-height target before locking the view to the counter.
    let camera = session.field().events.world.field_camera.as_ref().unwrap();
    assert_eq!(camera.current().offset, [0., 0., 87.]);
    assert_camera(
        session.field(),
        [-212., -845., 136.5519, -212., 551., 38.892956],
    );
    assert!(session.field_mut().events.interact(501).unwrap());
    assert_eq!(
        settle(&mut cache, &mut session, 0).shops,
        [native_key(&library, 1).unwrap()].into()
    );
    assert!(session.field().player_has_control());
    hop!(1000, true, 330);
    hop!(2003, true, 338);
    assert!(session.field_mut().events.interact(202).unwrap());
    assert!(
        settle(&mut cache, &mut session, 0)
            .pages
            .iter()
            .any(|p| p.contains("locked"))
    );
    hop!(1000, true, 330);
    hop!(1001, false, 331);
    assert!(
        hop!(1003, true, 331)
            .pages
            .iter()
            .any(|p| p.contains("locked"))
    );
    hop!(1004, true, 336);
    hop!(1002, false, 337);
    hop!(1001, false, 336);
    hop!(1001, true, 331);
    hop!(1002, false, 332);
    assert!(
        hop!(1010, true, 332)
            .pages
            .iter()
            .any(|p| p.contains("locked"))
    );
    hop!(1011, true, 340);
    hop!(1000, true, 332);
    hop!(1001, false, 330);

    let mut later = session.field().checkpoint().unwrap();
    later.progress.script_globals[0x40 / 4] = 112000;
    session.reload(&root, later).unwrap();
    hop!(2002, true, 334);
    hop!(1000, true, 330);
    hop!(1001, false, 331);
    hop!(1003, true, 335);
    hop!(1000, true, 331);
    hop!(1002, false, 332);
    hop!(1010, true, 339);
    hop!(1000, true, 332);
    hop!(1001, false, 330);
    assert_eq!(
        visited,
        (330..=340)
            .map(|id| library.native_key(id).unwrap())
            .collect()
    );

    let mut tutorial = session.field().checkpoint().unwrap();
    tutorial.progress.script_globals[0x40 / 4] = 202000;
    tutorial.progress.event_flags.remove(&275);
    for choice in [0, 1] {
        session.reload(&root, tutorial.clone()).unwrap();
        let before = &tutorial.progress.party.items;
        let expected = [121, 100, 86].map(|id| {
            let key = library.native_key(id).unwrap();
            let count = before.get(&key).copied().unwrap_or(0) + 3;
            (key, count)
        });
        let observed = hop!(2003, true, 338, choice);
        assert_eq!(observed.choices.into_values().collect::<Vec<_>>(), [choice]);
        assert!(session.field().events.world.event_flags.contains(&275));
        for (id, count) in &expected {
            assert_eq!(
                session.field().events.world.party.as_ref().unwrap().items[id],
                *count
            );
        }
        let saved = session.field().checkpoint().unwrap();
        session.reload(&root, saved).unwrap();
        hop!(1000, true, 330);
        assert!(
            hop!(2003, true, 338).choices.is_empty(),
            "tutorial repeated on re-entry"
        );
        for (id, count) in &expected {
            assert_eq!(
                session.field().events.world.party.as_ref().unwrap().items[id],
                *count
            );
        }
        hop!(1000, true, 330);
    }
    hop!(1001, false, 331);
    assert!(
        !hop!(1004, true, 331).pages.is_empty(),
        "later Colette-house refusal disappeared"
    );
}

#[test]
fn failed_entry_leaves_title_usable_in_diagnostic_mode_and_exits_in_paranoid_mode() {
    for paranoid in [false, true] {
        let diagnostics = resonance_content::diagnostics::Diagnostics::new(paranoid);
        let mut resident = super::super::loading::Resident::default();
        resident.diagnostics = diagnostics.clone();
        let mut app = App::new();
        app.add_message::<AppExit>();
        app.insert_resource(resident);
        app.insert_resource(Request(None));
        app.insert_resource(super::super::Menu(Default::default()));
        app.insert_resource(selector_tests::revealed(1));
        entry_failed(
            app.world_mut(),
            "test field entry",
            anyhow::anyhow!("missing mandatory script"),
        );
        assert!(!app.world().contains_resource::<Request>());
        assert!(
            !app.world()
                .contains_resource::<super::super::loading::Pending>()
        );
        assert_eq!(selector_tests::sample(app.world(), "selected"), 1);
        assert_eq!(
            app.world().resource::<Messages<AppExit>>().len(),
            usize::from(paranoid)
        );
        assert_eq!(diagnostics.entries().len(), 1);
    }
}

#[test]
#[ignore = "requires RESONANCE_TEST_ASSETS; runs every named world cinematic without output devices"]
fn named_world_cinematics_prepare_chain_and_return_without_resuming_the_caller() -> Result<()> {
    use resonance_content::overworld::{Mount, Position, TravelState, World};
    let root = crate::test_support::installed_assets()?;
    let mut cache = super::super::loading::Cache::default();
    let diagnostics = resonance_content::diagnostics::Diagnostics::new(true);
    let package = Arc::new(crate::overworld::Package::prepare(
        &root,
        &mut cache,
        || false,
        diagnostics.clone(),
    )?);
    let library = package
        .world
        .files
        .library()
        .context("world fixture namespace")?
        .clone();
    let bindings = library.document::<resonance_content::resources::NativeBindings<
        resonance_content::overworld::document::Presentation,
    >>(resonance_content::overworld::document::cinematics::BINDINGS)?;
    let prepared = package.world.clone();
    assert!(
        prepared
            .files
            .keys()
            .all(|p| !p.starts_with("assets/") && !p.ends_with(".preload.json"))
    );
    assert!(diagnostics.entries().is_empty());
    let mut persistent = resonance_events::PersistentState {
        party: Some(resonance_events::party::Party::new(
            prepared.resources.session_data.as_ref().unwrap(),
            Default::default(),
        )?),
        ..Default::default()
    };
    persistent
        .memory
        .write(0x40, symphonia_script::Width::S32, 14_000_000)?;
    let state = TravelState {
        world: World::Sylvarant,
        position: Position::from_map([9770., 24160., 0.])?,
        heading: 0.,
        camera_yaw: 0.,
        alternate_perspective: false,
        map_display: Default::default(),
        mount: Mount::Foot,
        altitude: 0.,
    };
    let world = resonance_game::overworld::Session::enter(
        prepared.assets(state.world, &persistent)?,
        state,
        persistent,
        Default::default(),
    )?;
    let saved = world.checkpoint()?;
    let mut owner = Session::load_world_prepared(
        package.clone(),
        resonance_game::Checkpoint::World(saved),
        &mut Default::default(),
        || false,
    )?;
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
        let models = crate::overworld::Package::required_models(
            &library,
            owner.events().world.party.as_ref().unwrap(),
            &owner.events().persistent_assets()?,
        )?;
        let selected = Arc::new(crate::overworld::Package::capture_for(
            &library,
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
            let scene = owner.overworld_mut().unwrap();
            assert_eq!(
                &scene.session.cinematic.as_ref().unwrap().key,
                bindings.target(u32::from(expected))?
            );
            assert!(scene.session.checkpoint().is_err());
            assert!(!scene.session.player_has_control());
            for _ in 0..2200 {
                scene.session.step(Default::default())?;
                if scene.session.events.world.world_transition.is_some() {
                    break;
                }
            }
            let next = owner
                .events()
                .world
                .world_transition
                .as_ref()
                .context("cinematic did not finish")?
                .operation
                .clone();
            let ticks = owner
                .overworld()
                .unwrap()
                .session
                .cinematic
                .as_ref()
                .unwrap()
                .ticks();
            for _ in 0..30 {
                owner
                    .overworld_mut()
                    .unwrap()
                    .session
                    .step(Default::default())?;
            }
            assert_eq!(
                owner
                    .overworld()
                    .unwrap()
                    .session
                    .cinematic
                    .as_ref()
                    .unwrap()
                    .ticks(),
                ticks
            );
            let next_is_cinematic = matches!(
                owner
                    .events()
                    .world
                    .world_transition
                    .as_ref()
                    .unwrap()
                    .target,
                resonance_events::WorldTarget::Cinematic { .. }
            );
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
    use resonance_content::overworld::{Mount, Position, TravelState, World};
    let root = std::path::PathBuf::from(
        std::env::var_os("RESONANCE_TEST_ASSETS").context("set RESONANCE_TEST_ASSETS")?,
    );
    let prepared = crate::overworld::Package::prepare(
        &root,
        &mut Default::default(),
        || false,
        resonance_content::diagnostics::Diagnostics::new(true),
    )?
    .world;
    ensure!(
        prepared.resources.fields.len() > 490,
        "full field catalogue required"
    );
    let namespace = prepared.resources.namespace().map_err(anyhow::Error::msg)?;
    let caravan: resonance_content::overworld::landmarks::Key = native_key(namespace, 53)?;
    let selected: Option<BTreeSet<resonance_content::overworld::landmarks::Key>> =
        std::env::var("RESONANCE_WORLD_LANDMARKS")
            .ok()
            .map(|s| {
                s.split(',')
                    .map(|v| native_key(namespace, v.parse()?))
                    .collect::<Result<_>>()
            })
            .transpose()?;
    let mut failures = Vec::new();
    let mut destinations = BTreeSet::new();
    for world in [World::Sylvarant, World::TetheAlla] {
        for landmark in &prepared.definition.landmarks.worlds[world.index()] {
            if selected
                .as_ref()
                .is_some_and(|ids| !ids.contains(&landmark.key))
            {
                continue;
            }
            // Field points are handled by world reward/skit services, not the
            // script's town registry (some IDs intentionally alias its entries).
            if matches!(
                landmark.marker,
                resonance_content::overworld::Marker::FieldPoint
            ) {
                continue;
            }
            let result = (|| -> Result<()> {
                let mut party = resonance_events::party::Party::new(
                    prepared.resources.session_data.as_ref().unwrap(),
                    Default::default(),
                )?;
                party.formation = (1..=4)
                    .map(|id| native_key(namespace, id))
                    .collect::<Result<_>>()?;
                party.travel.saved_formation = party.formation.clone();
                let mut progress = resonance_events::PersistentState {
                    party: Some(party),
                    ..Default::default()
                };
                progress
                    .memory
                    .write(0x40, symphonia_script::Width::S32, 14_000_000)?;
                progress
                    .memory
                    .write(0x50, symphonia_script::Width::S32, world.index() as i32)?;
                let mut scene = resonance_game::overworld::Session::enter(
                    prepared.assets(world, &progress)?,
                    TravelState {
                        world,
                        position: Position::from_map([
                            landmark.position[0],
                            landmark.position[1],
                            0.,
                        ])?,
                        heading: 0.,
                        camera_yaw: 0.,
                        alternate_perspective: false,
                        map_display: Default::default(),
                        mount: Mount::Foot,
                        altitude: 0.,
                    },
                    progress,
                    Default::default(),
                )?;
                if !scene.events.enter_landmark(&landmark.key, 2)? {
                    return Ok(());
                }
                for _ in 0..180 {
                    scene.step(Default::default())?;
                    if scene.events.world.field_transition.is_some() {
                        break;
                    }
                }
                let Some(request) = scene.events.world.field_transition.as_ref() else {
                    return Ok(());
                };
                let map = request.map.clone();
                let mut cache = super::super::loading::Cache::default();
                let package = FieldPackage::prepare(&root, &map, &mut cache, || false)
                    .with_context(|| format!("prepare map {map}"))?;
                let mut entry = scene.field_entry()?;
                let carried_camera = entry.camera.is_some();
                entry.allow_incomplete_scripts = true;
                let mut field = package
                    .enter(entry)
                    .with_context(|| format!("enter map {map}"))?;
                if carried_camera {
                    let actual = &field.events.world;
                    let leader = actual
                        .party
                        .as_ref()
                        .and_then(|party| party.field_leader.as_ref())
                        .context("entered field has no leader")?;
                    // Hima's entrance script immediately targets its cutscene anchor.
                    // Check the field actor here and the follow target after the scene.
                    let camera = actual
                        .field_camera
                        .as_ref()
                        .context("entered field has no camera")?
                        .current()
                        .actor;
                    ensure!(
                        actual.party_actor(leader).map_err(anyhow::Error::msg)?
                            == Some(actual.controlled_actor)
                            && actual.actors.contains_key(&camera),
                        "map {map} lost its leader or camera target {camera} on entry"
                    );
                }
                for _ in 0..2400 {
                    field
                        .step(FieldInput {
                            pressed_buttons: [Button::Accept].into(),
                            held_buttons: Buttons::default().with(Button::Accept, true),
                            ..Default::default()
                        })
                        .with_context(|| format!("step map {map}"))?;
                    field.events.world.audio_commands.clear();
                    if field.player_has_control()
                        || field.events.world.field_transition.is_some()
                        || field.events.world.world_transition.is_some()
                    {
                        break;
                    }
                }
                if carried_camera && field.player_has_control() {
                    let world = &field.events.world;
                    let target = world
                        .field_camera
                        .as_ref()
                        .context("field lost its camera")?
                        .current()
                        .actor;
                    ensure!(
                        target == world.controlled_actor,
                        "map {map} left camera on actor {target} instead of {}",
                        world.controlled_actor
                    );
                }
                println!(
                    "Landmark {} ({}) entered map {map}; control={}",
                    landmark.key,
                    landmark.name,
                    field.player_has_control()
                );
                if let Some(reason) = &field.events.exploration_error {
                    println!("map {map} exploration fallback: {reason}");
                }
                if !field.player_has_control() {
                    println!("map {map} pending: {:?}", field.events.pending_operations());
                    println!(
                        "map {map} services: movie={:?}, skit={:?}, battle={:?}, menu={:?}, field={:?}, world={:?}",
                        field.events.world.movie,
                        field.events.world.skit_request,
                        field.events.world.battle_request,
                        field.events.world.menu_request,
                        field.events.world.field_transition,
                        field.events.world.world_transition
                    );
                }
                ensure!(
                    field.player_has_control()
                        || field.events.world.field_transition.is_some()
                        || field.events.world.world_transition.is_some(),
                    "map {map} entrance remained suspended without a scene handoff"
                );
                if landmark.key == caravan {
                    ensure!(
                        field.player_has_control(),
                        "caravan introduction did not finish"
                    );
                    ensure!(
                        field.events.interact(102)?,
                        "caravan NPC interaction missing"
                    );
                    let mut dialogue_seen = false;
                    for _ in 0..2400 {
                        field.step(FieldInput {
                            pressed_buttons: [Button::Accept].into(),
                            held_buttons: Buttons::default().with(Button::Accept, true),
                            ..Default::default()
                        })?;
                        dialogue_seen |= !field.events.world.dialogue.is_empty();
                        field.events.world.audio_commands.clear();
                        if field.player_has_control() {
                            break;
                        }
                    }
                    ensure!(
                        dialogue_seen && field.player_has_control(),
                        "caravan NPC dialogue did not finish"
                    );
                    ensure!(field.events.trigger(1000, true)?, "caravan exit missing");
                    for _ in 0..180 {
                        field.step(Default::default())?;
                        if field.events.world.world_transition.is_some() {
                            break;
                        }
                    }
                    ensure!(
                        field.events.world.world_transition.is_some(),
                        "caravan did not return to the world"
                    );
                    println!("Nova's Caravan NPC dialogue and world return passed");
                }
                field.step(FieldInput {
                    pressed_buttons: [Button::Start].into(),
                    ..Default::default()
                })?;
                let return_request = field
                    .events
                    .world
                    .world_transition
                    .as_ref()
                    .context("test return control did not request the overworld")?;
                ensure!(
                    matches!(return_request.target, resonance_events::WorldTarget::Resume),
                    "test return lost its saved world position"
                );
                let progress = field.events.persistent_state()?;
                let resumed = resonance_game::overworld::Session::return_from_field(
                    prepared.assets(world, &progress)?,
                    return_request,
                    progress,
                    field.play_time,
                )?;
                ensure!(
                    resumed.travel.state().world == world,
                    "test returned to the wrong world"
                );
                destinations.insert(map);
                Ok(())
            })();
            if let Err(error) = result {
                failures.push(format!("{} ({}): {error:#}", landmark.key, landmark.name));
            }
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

#[test]
#[ignore = "requires the complete cooked field catalogue in RESONANCE_TEST_ASSETS"]
fn original_all_fields_have_complete_preparation_inventories() -> Result<()> {
    use resonance_content::{diagnostics::Diagnostics, field::document};

    let root = crate::test_support::installed_assets()?;
    let namespace = resonance_content::library::Library::open(&root, &[])?;
    let fields = namespace.catalogue::<document::Definition>()?;
    ensure!(fields.len() > 490, "full field catalogue required");
    let selected: Option<BTreeSet<document::Key>> =
        std::env::var("RESONANCE_FIELD_MAPS").ok().map(|s| {
            s.split(',')
                .map(|v| namespace.native_key(v.parse().unwrap()).unwrap())
                .collect()
        });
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
            let package = FieldPackage::capture(
                &namespace,
                map,
                &mut Default::default(),
                || false,
                Diagnostics::new(true),
            )?;
            if package.assets.ground.is_empty() && package.assets.parts.is_empty() {
                println!("Map {map} has no room geometry or collision; checked its inventory only");
                return Ok(());
            }
            let mut party = resonance_events::party::Party::new(&package.data, Default::default())?;
            let library = package
                .data
                .namespace
                .as_ref()
                .context("missing namespace")?;
            party.formation = (1..=4)
                .map(|id| library.native_key::<resonance_content::characters::Entry>(id))
                .collect::<Result<_>>()?;
            party.travel.saved_formation = party.formation.clone();
            let mut progress = resonance_events::PersistentState {
                party: Some(party),
                ..Default::default()
            };
            progress
                .memory
                .write(0x40, symphonia_script::Width::S32, 14_000_000)?;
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
            let initial = field.events.world.actors[&field.events.world.controlled_actor].position;
            let mut walked = false;
            for direction in [[1., 0.], [-1., 0.], [0., 1.], [0., -1.]] {
                for _ in 0..8 {
                    field.step(resonance_game::field::FieldInput {
                        direction,
                        ..Default::default()
                    })?;
                    field.events.world.audio_commands.clear();
                    let current =
                        field.events.world.actors[&field.events.world.controlled_actor].position;
                    walked |= current != initial;
                }
            }
            ensure!(
                walked,
                "player could not walk from exploration spawn {initial:?}; final={:?}, control={}",
                field.events.world.actors[&field.events.world.controlled_actor].position,
                field.player_has_control(),
            );
            // On a sliding floor the player keeps moving until something stops
            // them, and a save waits for that.
            for _ in 0..600 {
                if field.checkpoint().is_ok() {
                    break;
                }
                field.step(Default::default())?;
                field.events.world.audio_commands.clear();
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
    let root = std::path::PathBuf::from(
        std::env::var_os("RESONANCE_TEST_ASSETS").context("set RESONANCE_TEST_ASSETS")?,
    );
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
            native_field(&root, destination)
        );
        field.follow_transition(&root)?;
    }
    Ok(())
}

#[test]
#[ignore = "requires RESONANCE_TEST_ASSETS; original overworld discovery skit choices"]
fn original_world_discovery_skits_show_dialogue_and_complete_choices() -> Result<()> {
    let root = std::path::PathBuf::from(
        std::env::var_os("RESONANCE_TEST_ASSETS").context("set RESONANCE_TEST_ASSETS")?,
    );
    let package = crate::overworld::Package::prepare(
        &root,
        &mut Default::default(),
        || false,
        resonance_content::diagnostics::Diagnostics::new(true),
    )?;
    let audio = package.audio.clone();
    let prepared = package.world;
    let data = prepared.resources.session_data.as_ref().unwrap();
    let mut world = resonance_events::GameWorld::default();
    world.party = Some(resonance_events::party::Party::new(
        data,
        Default::default(),
    )?);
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
    let mut skits = BTreeMap::new();
    for original in 502..=541u32 {
        let key = library.native_key::<resonance_content::skit::document::Definition>(original)?;
        let selected = PreparedSkit::capture(
            prepared.files.clone(),
            (*prepared.resources).clone(),
            key.clone(),
            audio.clone(),
            parent.skit_assets()?,
            || false,
        )?;
        skits.insert(original, (key, selected.prepared));
    }
    const STATE: &str = "test::skit::visits";
    parent.world.script_state.insert(STATE.into(), 0.into());
    assert_eq!(skits.range(502..=541).count(), 40);
    for (&id, (key, skit)) in skits.range(502..=541) {
        let before = parent.world.script_state[STATE]
            .as_scalar()
            .map_err(anyhow::Error::msg)?;
        let mut playback =
            resonance_game::skit::Playback::start(skit, &mut parent, true, false, None)?;
        assert_eq!(&playback.key, key);
        assert_eq!(
            playback.events.world.script_state[STATE]
                .as_scalar()
                .map_err(anyhow::Error::msg)?,
            before
        );
        playback
            .events
            .world
            .script_state
            .insert(STATE.into(), (before + 1).into());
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
        assert_eq!(
            parent.world.script_state[STATE]
                .as_scalar()
                .map_err(anyhow::Error::msg)?,
            before + 1
        );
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
    let mut scene = resonance_game::overworld::Session::enter(
        prepared.assets(resonance_game::overworld::World::Sylvarant, &persistent)?,
        resonance_content::overworld::TravelState {
            world: resonance_game::overworld::World::Sylvarant,
            position: resonance_game::overworld::Position::from_map([2763., 49152., 0.])?,
            heading: 0.,
            camera_yaw: 0.,
            alternate_perspective: false,
            map_display: Default::default(),
            mount: resonance_content::overworld::Mount::Foot,
            altitude: 0.,
        },
        persistent,
        Default::default(),
    )?;
    let mut started = false;
    for tick in 0..12_000 {
        scene.step(resonance_game::overworld::Input {
            confirm: tick % 30 == 10,
            ..Default::default()
        })?;
        scene.events.world.audio_commands.clear();
        if let Some(request) = scene.pending_skit().cloned() {
            let selected = PreparedSkit::capture(
                prepared.files.clone(),
                (*prepared.resources).clone(),
                request.key,
                audio.clone(),
                scene.events.skit_assets()?,
                || false,
            )?;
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
    ensure!(
        scene
            .events
            .world
            .party
            .as_ref()
            .unwrap()
            .travel
            .visited_locations
            .contains(
                &prepared
                    .resources
                    .key::<resonance_content::overworld::landmarks::Landmark>(&65.into(),)
                    .map_err(anyhow::Error::msg)?
            ),
        "coastal discovery was not consumed"
    );
    Ok(())
}

#[test]
#[ignore = "requires cooked setup script and menus; no window or audio device"]
fn clear_save_runs_grade_shop_and_starts_a_fresh_story() -> Result<()> {
    use resonance_content::grade::Benefit;
    let library = resonance_content::library::Library::open(&asset_root(), &[])?;
    let setup = Session::capture_start(
        &library,
        None,
        None,
        &mut Default::default(),
        Default::default(),
        || false,
    )?;
    let first = Arc::new(FieldPackage::capture(
        &library,
        &library.native_key(340)?,
        &mut Default::default(),
        || false,
        Default::default(),
    )?);
    let mut progress = setup.field().events.save_progress()?;
    progress.script_globals[0x40 / 4] = 1;
    progress.party.new_game_plus.cleared = true;
    progress.party.game_clears = 1;
    progress.party.grade_hundredths = 100_000;
    progress.party.gald = 9876;
    progress.party.settings.preferences.battle_rank = 2;
    progress.party.settings.preferences.learn_both_arte_paths = true;
    let checkpoint = FieldCheckpoint {
        allow_incomplete_scripts: false,
        field: setup.data().initial.new_game_plus_field.clone(),
        new_game_plus: true,
        position: [0.; 3],
        heading: 0.,
        camera: None,
        progress,
        played_ticks: 9000,
    };
    let directory = tempfile::tempdir()?;
    for benefit in [Benefit::PlayTime, Benefit::Gald] {
        let session = Session::load_prepared(
            setup.field_package().clone(),
            Some(checkpoint.clone()),
            None,
        )?;
        let mut title = World::new();
        title.init_resource::<crate::loading::Resident>();
        title.init_resource::<audio::MenuSounds>();
        title.init_resource::<PendingInput>();
        title.insert_resource(PendingAudio(None));
        title.insert_resource(crate::config::Preferences::load(
            directory.path().join("config.toml"),
        )?);
        activate(&mut title, session);
        let mut session = title.remove_resource::<Session>().unwrap();
        let party = session.events().world.party.as_ref().unwrap();
        assert_eq!(party.settings.preferences.battle_rank, 2);
        assert!(party.settings.preferences.learn_both_arte_paths);
        let cost = buy_grade_shop_benefit(&mut session, benefit)?;
        let party = session.events().world.party.as_ref().unwrap();
        // The opening script grants another 500 Gald after applying carryover.
        let inherited = if benefit == Benefit::Gald { 9876 } else { 0 };
        assert_eq!(party.gald, inherited + 500);
        assert_eq!(party.grade_hundredths, 100_000 - cost);
        assert_eq!(party.new_game_plus.benefits, [benefit].into());
        assert!(!party.new_game_plus.cleared);
        assert_eq!(session.field().story_progress()?, 0);
        let ticks = session.play_time().total();
        assert_eq!(
            ticks >= checkpoint.played_ticks,
            benefit == Benefit::PlayTime
        );
        session.change_field(first.clone())?;
        assert_eq!(session.play_time().total(), ticks);
        assert_eq!(session.events().world.played_ticks, ticks);
    }
    Ok(())
}

fn buy_grade_shop_benefit(
    session: &mut Session,
    benefit: resonance_content::grade::Benefit,
) -> Result<u32> {
    use resonance_game::menu::Page;
    let accept = FieldInput {
        pressed_buttons: [Button::Accept].into(),
        skip_dialogue: true,
        ..Default::default()
    };
    for _ in 0..600 {
        if session.field().menu.is_some() {
            break;
        }
        session.field_mut().step(accept)?;
    }
    let menu = session.menu().context("Grade Shop did not open")?;
    assert_eq!(menu.page(), Page::GradeShop);
    let shop = &menu.resources.as_ref().unwrap().data.grade_shop;
    let row = shop
        .options
        .iter()
        .position(|p| p.benefit == benefit)
        .unwrap();
    let cost = shop.options[row].price * resonance_content::grade::UNITS_PER_GRADE;
    for _ in 0..row {
        session.field_mut().step(FieldInput {
            pressed_buttons: [Button::Down].into(),
            ..Default::default()
        })?;
    }
    session.field_mut().step(accept)?;
    assert_eq!(
        session
            .menu()
            .unwrap()
            .ui
            .get("menu::grade_shop_state::basket", 0),
        1 << row
    );
    session.field_mut().step(FieldInput {
        pressed_buttons: [Button::Start].into(),
        ..Default::default()
    })?;
    session.field_mut().step(accept)?;
    assert_eq!(
        session
            .menu()
            .unwrap()
            .ui
            .get("menu::grade_shop_state::choice", -1),
        0
    );
    session.field_mut().step(FieldInput {
        direction: [-1., 0.],
        ..Default::default()
    })?;
    session.field_mut().step(accept)?;
    assert!(session.field().menu.is_none());
    for _ in 0..600 {
        if session.field().events.world.field_transition.is_some() {
            break;
        }
        session.field_mut().step(accept)?;
    }
    Ok(cost)
}

#[test]
#[ignore = "requires all cooked movies and the Mana Cannon field; no window or audio device"]
fn field_movies_play_after_startup_and_can_be_requested_again() -> Result<()> {
    use bevy::ecs::system::RunSystemOnce;
    let mut app = super::super::movie::tests::fixture();
    let root = app.world().resource::<RunOptions>().assets.clone();
    app.world_mut().resource_mut::<movie::Playback>().active = false;
    let session = Session::load(&root)?;
    let package = FieldPackage::prepare(
        &root,
        &native_field(&root, 80),
        &mut Default::default(),
        || false,
    )?;
    app.insert_resource(session);
    let library = resonance_content::library::Library::open(&root, &[])?;
    let bindings = library.document::<resonance_content::resources::NativeBindings<
        resonance_content::movie::Definition,
    >>(resonance_content::movie::BINDINGS)?;
    let mut resources = bindings.iter().map(|(id, _)| id).collect::<Vec<_>>();
    let package = Arc::new(package);
    // Let the scene's own movie and the ending movie finish naturally, check
    // every format on this request path, then return to the original format.
    resources.splice(0..0, [4, 7]);
    resources.push(4);
    for (playback, resource) in resources.into_iter().enumerate() {
        {
            let mut session = app.world_mut().resource_mut::<Session>();
            let mut entry = FieldEntry {
                data: Some(session.data().clone()),
                available_fields: session.events().resources().fields.clone(),
                persistent: resonance_events::PersistentState {
                    party: Some(resonance_events::party::Party::new(
                        session.data(),
                        Default::default(),
                    )?),
                    ..Default::default()
                },
                ..Default::default()
            };
            // Declared scene-entry fixture: the ranch exit writes this story
            // stage before the original field-80 script requests movie 4.
            entry
                .persistent
                .memory
                .write(0x40, symphonia_script::Width::S32, 20_308_000)?;
            session.activate(package.enter(entry)?, package.clone(), false);
            for _ in 0..120 {
                session.field_mut().step(Default::default())?;
                if session.field().events.world.movie.is_some() {
                    break;
                }
            }
            assert_eq!(
                session.field().events.world.movie.as_ref().unwrap().key,
                *bindings.target(4)?
            );
            let request = session.field_mut().events.world.movie.as_mut().unwrap();
            request.key = bindings.target(resource)?.clone();
            request.original = Some(resource);
        }
        let start = std::time::Instant::now();
        let (mixer, mut output) = resonance_playback::Offline::new();
        while !app.world().resource::<movie::Playback>().active {
            app.world_mut().run_system_once(super::advance).unwrap();
            ensure!(
                app.should_exit().is_none(),
                "movie {resource} failed to start"
            );
            ensure!(
                start.elapsed() < std::time::Duration::from_secs(30),
                "field movie did not start"
            );
            std::thread::sleep(std::time::Duration::from_millis(1));
        }
        let operation = app
            .world()
            .resource::<Session>()
            .field()
            .events
            .world
            .movie
            .as_ref()
            .unwrap()
            .operation
            .clone();
        assert!(!app.world().resource::<Session>().ready_for_field);
        assert_eq!(
            app.world().resource::<movie::Playback>().resource,
            Some(resource)
        );
        while app.world().resource::<movie::Playback>().active {
            app.world_mut().run_system_once(movie::controls).unwrap();
            app.world_mut().run_system_once(movie::update).unwrap();
            crate::audio_output::attach_players(app.world_mut(), &mixer)?;
            let movie = app.world().resource::<movie::Playback>();
            if movie.is_presenting() {
                movie.wait_for_audio(534)?;
                for _ in 0..534 * 2 {
                    output.next().context("offline movie output stopped")?;
                }
            }
            if playback >= 2 && movie.presented_frame.is_some() {
                break;
            }
            ensure!(
                start.elapsed() < std::time::Duration::from_secs(60),
                "field movie playback stalled"
            );
            std::thread::sleep(std::time::Duration::from_millis(1));
        }
        super::super::movie::tests::verify_surface(&mut app);
        if playback < 2 {
            let movie = app.world().resource::<movie::Playback>();
            assert!(movie.completed_naturally);
            assert_eq!(movie.presented_frame, movie.final_frame);
        } else {
            assert!(operation.is_pending());
            app.world_mut()
                .resource_mut::<ButtonInput<KeyCode>>()
                .press(KeyCode::Enter);
            app.world_mut().run_system_once(movie::controls).unwrap();
        }
        assert!(!app.world().resource::<movie::Playback>().active);
        assert_eq!(
            operation.progress().outcome,
            Some(resonance_events::Outcome::Completed(None))
        );
        app.world_mut().run_system_once(movie_handoff).unwrap();
        assert!(app.world().resource::<Session>().ready_for_field);
        app.world_mut()
            .resource_mut::<Session>()
            .field_mut()
            .step(Default::default())?;
        app.world_mut()
            .resource_mut::<ButtonInput<KeyCode>>()
            .reset_all();
    }
    Ok(())
}

#[test]
#[ignore = "requires RESONANCE_TEST_ASSETS; named save admission, all mounts, menu save and Iselia round trip"]
fn named_world_checkpoint_restores_all_mounts_without_running_field_entry() -> Result<()> {
    use super::super::saves::SceneCheckpoint;
    use resonance_content::overworld::{Mount, Position, TravelState, World};
    let root = crate::test_support::installed_assets()?;
    let mut cache = super::super::loading::Cache::default();
    let diagnostics = resonance_content::diagnostics::Diagnostics::new(true);
    let library = resonance_content::library::Library::open(&root, &[])?;
    let package = Arc::new(crate::overworld::Package::capture(
        &library,
        &mut cache,
        || false,
        diagnostics.clone(),
    )?);
    let prepared = package.world.clone();
    assert!(
        prepared
            .files
            .keys()
            .all(|p| !p.starts_with("assets/") && !p.ends_with(".preload.json"))
    );
    assert!(diagnostics.entries().is_empty());
    let mut resident = crate::loading::Resident::default();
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
        let mut persistent = resonance_events::PersistentState {
            party: Some(resonance_events::party::Party::new(
                data,
                Default::default(),
            )?),
            ..Default::default()
        };
        persistent
            .memory
            .write(0x40, symphonia_script::Width::S32, 14_000_000)?;
        let state = TravelState {
            world: World::Sylvarant,
            position: Position::from_map([9770., 24160., 0.])?,
            heading: 1.25,
            camera_yaw: 2.5,
            alternate_perspective: true,
            map_display: resonance_content::overworld::MapDisplay::Full,
            mount,
            altitude: if is_airborne(mount) { 600. } else { 0. },
        };
        let session = resonance_game::overworld::Session::enter(
            prepared.assets(state.world, &persistent)?,
            state.clone(),
            persistent,
            resonance_game::clock::PlayTime::resume(12345),
        )?;
        let state = session.travel.state().clone();
        let mut saved = session.checkpoint()?;
        saved.progress.party.gald = u32::MAX;
        saved.progress.party.members[0].tp = u16::MAX;
        let saved = SceneCheckpoint::World(saved);
        let bytes = resonance_formats::save::encode(&header, &saved)?;
        let (_, decoded): (_, SceneCheckpoint) =
            resonance_formats::save::decode(&bytes)?.into_parts();
        let SceneCheckpoint::World(saved) = decoded else {
            panic!("world save decoded as a field")
        };
        let mut restored = if mount == Mount::Foot {
            let pending =
                crate::loading::Pending::start(root.clone(), Some(bytes), None, &resident)?;
            crate::test_support::await_preparation(&pending)?
        } else {
            Session::load_world_prepared(
                package.clone(),
                resonance_game::Checkpoint::World(saved),
                &mut Default::default(),
                || false,
            )?
        };
        let scene = restored.overworld().unwrap();
        let party = scene.session.events.world.party.as_ref().unwrap();
        assert_eq!(party.gald, 99_999_999);
        assert_eq!(party.members[0].tp, party.members[0].maximum_vitals()[1]);
        assert_eq!(scene.session.travel.state(), &state);
        assert_eq!(scene.session.play_time.total(), 12345);
        assert_eq!(scene.session.events.tick(), session.events.tick());
        assert!(matches!(restored.scene, Scene::World(..)));
        assert!(!restored.ready_for_field);
        assert!(restored.pending_movie.is_none());
        assert!(restored.audio.is_some());
        let world = &mut restored.overworld_mut().unwrap().session;
        let tick = world.events.tick();
        world.step(resonance_game::overworld::Input {
            menu: FieldInput {
                pressed_buttons: [Button::Menu].into(),
                ..Default::default()
            },
            ..Default::default()
        })?;
        assert!(world.menu.is_some());
        assert!(!world.player_has_control());
        assert!(world.checkpoint().is_err());
        for _ in 0..20 {
            world.step(resonance_game::overworld::Input {
                travel: resonance_game::overworld::travel::Input {
                    cycle_map: true,
                    toggle_perspective: true,
                    ..Default::default()
                },
                ..Default::default()
            })?;
        }
        assert_eq!(world.travel.state(), &state);
        assert_eq!(world.events.tick(), tick);
        let menu_save = world.menu.as_ref().unwrap().checkpoint.clone().unwrap();
        let menu_bytes = resonance_formats::save::encode(&header, &menu_save)?;
        let (_, saved): (_, SceneCheckpoint) =
            resonance_formats::save::decode(&menu_bytes)?.into_parts();
        let SceneCheckpoint::World(saved) = saved else {
            panic!("world menu wrote a field save")
        };
        assert_eq!(saved.state()?, &state);
        world.step(resonance_game::overworld::Input {
            menu: FieldInput {
                pressed_buttons: [Button::Cancel].into(),
                ..Default::default()
            },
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
            let scene = restored.overworld_mut().unwrap();
            scene.session.events.set_global(16, 900_000)?;
            // The original world script selects ISA_T00 from the south;
            // octants 6/7 instead enter the northern ISA_T02 map (332).
            assert!(
                scene.session.events.enter_landmark(
                    &native_key(
                        scene
                            .session
                            .events
                            .resources()
                            .namespace()
                            .map_err(anyhow::Error::msg)?,
                        2
                    )?,
                    2
                )?
            );
            for _ in 0..120 {
                scene.session.step(Default::default())?;
                if scene.session.events.world.field_transition.is_some() {
                    break;
                }
            }
            let request = restored
                .events()
                .world
                .field_transition
                .clone()
                .context("Iselia entry did not request a field")?;
            assert_eq!(request.map, native_field(&root, 330));
            // A failed asynchronous preparation leaves both the request and its
            // source session intact, and does not automatically retry each frame.
            let mut owner = bevy::prelude::World::new();
            owner.insert_resource(super::super::loading::Resident::default());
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
            assert_eq!(
                restored
                    .field()
                    .events
                    .world
                    .party
                    .as_ref()
                    .unwrap()
                    .travel
                    .overworld
                    .as_ref(),
                Some(&state)
            );
            for _ in 0..120 {
                restored.field_mut().step(Default::default())?;
                if restored.field().player_has_control() {
                    break;
                }
            }
            assert!(
                restored.field().player_has_control(),
                "Iselia arrival did not release control"
            );
            // Original ISA_T00's confirmed south exit is registry (2,1000).
            assert!(restored.field_mut().events.trigger(1000, true)?);
            for _ in 0..120 {
                restored.field_mut().step(Default::default())?;
                if restored.events().world.world_transition.is_some() {
                    break;
                }
            }
            let request = restored
                .events()
                .world
                .world_transition
                .clone()
                .context("Iselia exit did not request the world")?;
            assert!(
                restored.world_package().is_none(),
                "field entry drops the previous world preparation"
            );
            let library = restored
                .events()
                .resources()
                .namespace()
                .map_err(anyhow::Error::msg)?
                .clone();
            let assets = restored.events().persistent_assets()?;
            let models = crate::overworld::Package::required_models(
                &library,
                restored
                    .events()
                    .world
                    .party
                    .as_ref()
                    .context("world return lost its party")?,
                &assets,
            )?;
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
