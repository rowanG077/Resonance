//! One installed integration gate for the actual save, preview and load workers.
use super::*;
use resonance_content::{
    library::{Library, Mod},
    prepared::Files,
    resources::{Key, Resource},
};
use std::sync::Arc;

fn publish<T: Resource>(root: &std::path::Path, key: &Key<T>, definition: &T) -> Result<()> {
    let path = root.join(key.entry_path());
    std::fs::create_dir_all(path.parent().unwrap())?;
    Ok(std::fs::write(
        path,
        serde_json::to_vec_pretty(definition)?,
    )?)
}
fn metadata(library: &Library) -> Result<Arc<Files>> {
    let mut snapshot = library.snapshot();
    resonance_content::preparation::records(&mut snapshot, &|| false)?;
    Ok(Arc::new(Files::from_snapshot(
        snapshot,
        || false,
        Default::default(),
    )?))
}
fn shifted<T: Resource>(before: &Library, after: &Library, key: &Key<T>) -> Result<()> {
    ensure!(
        before.catalogue::<T>()?.resolve(key)? != after.catalogue::<T>()?.resolve(key)?,
        "fixture did not shift {key}"
    );
    Ok(())
}
fn finish_menu(app: &mut App) -> Result<()> {
    let deadline = Instant::now() + std::time::Duration::from_secs(180);
    while app.world().contains_resource::<super::Pending>()
        || app
            .world()
            .get_resource::<Previews>()
            .is_some_and(|p| !p.reads.is_empty())
    {
        super::update(app.world_mut());
        ensure!(Instant::now() < deadline, "save menu worker timed out");
        std::thread::sleep(std::time::Duration::from_millis(10));
    }
    Ok(())
}

#[test]
fn failed_listing_requires_a_successful_retry_before_selecting_a_slot() -> Result<()> {
    let root = tempfile::tempdir()?;
    let blocked = root.path().join("saves");
    std::fs::write(&blocked, b"not a directory")?;
    let mut app = App::new();
    app.insert_resource(Persistence {
        store: Store::new(root.path()),
    })
    .insert_resource(crate::test_support::run_options(root.path()))
    .init_resource::<loading::Resident>()
    .insert_resource(title::TitleMenu(Menu::new(
        Page::Slots(resonance_game::menu::Mode::Save),
        None,
        true,
    )));
    super::update(app.world_mut());
    finish_menu(&mut app)?;
    let mut menu = super::current(app.world_mut()).unwrap();
    assert!(menu.slots.is_none() && !menu.busy);
    std::fs::remove_file(blocked)?;
    menu.step(resonance_game::field::FieldInput {
        pressed_buttons: [resonance_events::input::Button::Accept].into(),
        ..Default::default()
    });
    assert!(menu.busy && menu.ui.get("menu::slots_state::answer", -1) == -1);
    super::update(app.world_mut());
    finish_menu(&mut app)?;
    let menu = super::current(app.world_mut()).unwrap();
    assert!(menu.slots.as_ref().unwrap().is_empty());
    Ok(())
}

#[test]
#[ignore = "requires RESONANCE_TEST_ASSETS; actual save/preview/load workers, no output devices"]
fn packed_keys_survive_catalogue_reallocation_in_preview_and_full_loading() -> Result<()> {
    use resonance_content::{movie, music, overworld::document::cinematics, sound};
    let root = crate::test_support::installed_assets()?;
    let base = Library::open(&root, &[])?;
    let layer = tempfile::tempdir()?;
    let effect = base
        .catalogue::<sound::Definition>()?
        .values()
        .find(|definition| matches!(definition, sound::Definition::Effect { .. }))
        .context("effect fixture")?
        .clone();
    let voice = base
        .catalogue::<sound::Definition>()?
        .values()
        .find(|definition| matches!(definition, sound::Definition::Voice { .. }))
        .context("voice fixture")?
        .clone();
    let music = base
        .catalogue::<music::Definition>()?
        .values()
        .next()
        .context("music fixture")?
        .clone();
    let movie = base
        .catalogue::<movie::Definition>()?
        .values()
        .next()
        .context("movie fixture")?
        .clone();
    let mut cinematic = base
        .catalogue::<cinematics::Presentation>()?
        .values()
        .next()
        .context("cinematic fixture")?
        .clone();
    cinematic.completion = Default::default();
    let effect_key = sound::Key::new("audio/sounds/zz-save-worker/effect")?;
    let voice_key = sound::Key::new("audio/sounds/zz-save-worker/voice")?;
    let music_key = music::Key::new("audio/music/zz-save-worker")?;
    let movie_key = movie::Key::new("movies/zz-save-worker")?;
    let cinematic_key = cinematics::Key::new("world/cinematics/zz-save-worker")?;
    publish(layer.path(), &effect_key, &effect)?;
    publish(layer.path(), &voice_key, &voice)?;
    publish(layer.path(), &music_key, &music)?;
    publish(layer.path(), &movie_key, &movie)?;
    publish(layer.path(), &cinematic_key, &cinematic)?;
    let open = || {
        Library::open(
            &root,
            &[Mod {
                name: "save-worker".into(),
                root: layer.path().into(),
            }],
        )
    };
    let before = open()?;
    let files = metadata(&before)?;
    let mut checkpoint = crate::test_support::field_checkpoint(&files)?;
    // A removed mod can leave history after the last copy of its item was used.
    let spent = resonance_content::items::Key::new("items/retired")?;
    let viewed = Key::new("skits/retired")?;
    let seen = Key::new("monsters/retired")?;
    let party = &mut checkpoint.progress.party;
    party.found_items.insert(spent.clone());
    party.recent_items.push(spent.clone());
    party.viewed_skits.insert(viewed.clone());
    party.monsters.insert(seen.clone(), Default::default());
    let cells = [
        (0x340, 1, "sound", effect_key.as_str()),
        (0x341, 1, "sound", voice_key.as_str()),
        (0x342, 2, "music", music_key.as_str()),
        (0x344, 4, "movie", movie_key.as_str()),
        (0x349, 1, "world_cinematic", cinematic_key.as_str()),
    ];
    checkpoint.progress.script_assets = cells
        .iter()
        .map(
            |&(offset, width, family, key)| resonance_events::SavedAssetCell {
                offset,
                width,
                asset: symphonia_script::authored::AssetReference {
                    family: family.into(),
                    key: key.into(),
                },
            },
        )
        .collect();
    checkpoint.progress.script_state.insert(
        "worker/film".into(),
        symphonia_script::authored::ScriptValue::Asset(
            checkpoint.progress.script_assets[3].asset.clone(),
        ),
    );
    let mut session = new_game::Session::capture_start(
        &before,
        Some(checkpoint),
        None,
        &mut Default::default(),
        Default::default(),
        || false,
    )?;
    let checkpoint = session.field().checkpoint()?;
    session.field_mut().menu = Some(resonance_game::menu::Menu::new(
        resonance_game::menu::Page::Slots(resonance_game::menu::Mode::Save),
        Some(SceneCheckpoint::Field(checkpoint)),
        true,
    ));
    let saves = tempfile::tempdir()?;
    let store = Store::new(saves.path());
    let mut app = App::new();
    app.insert_resource(Persistence {
        store: store.clone(),
    });
    app.insert_resource(crate::test_support::run_options(&root));
    let resident = loading::Resident::default();
    *resident.files.write().unwrap() = Some(files);
    app.insert_resource(resident);
    app.insert_resource(session);
    super::update(app.world_mut());
    finish_menu(&mut app)?;
    super::start(app.world_mut(), resonance_game::menu::Command::Save(0))?;
    // Replacing the browser during the write must not send its completion
    // into the new menu's uninitialized directory.
    app.world_mut()
        .resource_mut::<new_game::Session>()
        .field_mut()
        .menu = Some(Menu::new(Page::Main, None, false));
    finish_menu(&mut app)?;
    let main = app.world().resource::<new_game::Session>().menu().unwrap();
    assert!(main.notice.is_none() && main.slots.is_none());
    let wire = store.read(&super::slot_id(0)?)?;
    let save = resonance_formats::save::decode::<SceneCheckpoint>(&wire)?;
    // Saving without a render device must still produce a loadable checkpoint.
    assert!(save.screenshot.is_none());
    let saved = save.state;
    ensure!(
        saved.progress().script_assets.len() == 5,
        "save worker lost packed cells"
    );

    // New independently owned resources change every relevant runtime catalogue ordinal.
    publish(
        layer.path(),
        &sound::Key::new("audio/sounds/aa-save-shift")?,
        &effect,
    )?;
    publish(
        layer.path(),
        &music::Key::new("audio/music/aa-save-shift")?,
        &music,
    )?;
    publish(
        layer.path(),
        &movie::Key::new("movies/aa-save-shift")?,
        &movie,
    )?;
    publish(
        layer.path(),
        &cinematics::Key::new("world/cinematics/aa-save-shift")?,
        &cinematic,
    )?;
    let after = open()?;
    shifted(&before, &after, &effect_key)?;
    shifted(&before, &after, &voice_key)?;
    shifted(&before, &after, &music_key)?;
    shifted(&before, &after, &movie_key)?;
    shifted(&before, &after, &cinematic_key)?;
    *app.world()
        .resource::<loading::Resident>()
        .files
        .write()
        .unwrap() = Some(metadata(&after)?);
    // The first page may warm the next six files but must leave 013 unread.
    for row in [11, 12] {
        store.write_new(&slot_id(row)?, &wire)?;
    }
    app.world_mut()
        .resource_mut::<new_game::Session>()
        .field_mut()
        .menu = Some(Menu::new(
        resonance_game::menu::Page::Slots(resonance_game::menu::Mode::Load),
        None,
        false,
    ));
    super::current(app.world_mut()).unwrap().prime_page()?;
    super::update(app.world_mut());
    finish_menu(&mut app)?;
    let menu = super::current(app.world_mut()).unwrap();
    assert!(matches!(menu.save_slot(11).unwrap(), Slot::Saved { .. }));
    assert!(matches!(menu.save_slot(12).unwrap(), Slot::Loading(_)));
    ensure!(
        matches!(menu.save_slot(0).unwrap(), Slot::Saved { .. }),
        "reordered save preview was rejected"
    );
    super::start(app.world_mut(), resonance_game::menu::Command::Load(0))?;
    let loaded = app
        .world_mut()
        .remove_resource::<super::Loading>()
        .context("load worker missing")?;
    let mut loaded = crate::test_support::await_preparation(&loaded.0)?;
    let history = &loaded.field().checkpoint()?.progress.party;
    ensure!(
        history.found_items.contains(&spent)
            && history.recent_items.contains(&spent)
            && history.viewed_skits.contains(&viewed)
            && history.monsters.contains_key(&seen),
        "reloading discarded history from a removed mod"
    );
    for (offset, width, family, key) in cells {
        let width = match width {
            1 => symphonia_script::Width::S8,
            2 => symphonia_script::Width::S16,
            _ => symphonia_script::Width::S32,
        };
        let value = loaded.events().memory().read_value(offset, width)?;
        let asset = value
            .asset_ref()
            .context("field entry erased a packed resource")?;
        ensure!(
            asset.family == family && asset.key == key,
            "field entry changed a packed resource"
        );
    }
    // A runtime key absent from static field declarations stages through the same worker.
    let tick = loaded.events().tick();
    use resonance_events::NamedAudioCommand;
    let effect = |sound| NamedAudioCommand::Sound {
        sound,
        pan: 64,
        volume: 127,
        slot: None,
        repeat: false,
    };
    ensure!(
        loaded
            .audio_assets()
            .owners()
            .iter()
            .any(|(key, _)| key == effect_key.as_str()),
        "expected the saved effect in the restored bank"
    );
    for (command, expected_error) in [
        (effect(sound::Key::new("audio/sounds/aa-save-shift")?), None),
        (
            effect(voice_key.clone()),
            Some((&voice_key, "Effect playback")),
        ),
        (
            NamedAudioCommand::Voice {
                sound: effect_key.clone(),
                sample_rate: Some(24000),
                completion: None,
            },
            Some((&effect_key, "RecordedVoice playback")),
        ),
    ] {
        loaded
            .events_mut()
            .world
            .audio_commands
            .push(resonance_events::AudioCommand::Named(command));
        let queued = format!("{:?}", loaded.events().world.audio_commands);
        let deadline = Instant::now() + std::time::Duration::from_secs(180);
        let result = loop {
            match loaded.media_ready(app.world().resource::<loading::Resident>()) {
                Ok(false) => {}
                result => break result,
            }
            ensure!(Instant::now() < deadline, "selected audio worker timed out");
            std::thread::sleep(std::time::Duration::from_millis(10));
        };
        if let Some((key, role)) = expected_error {
            let diagnostic = format!(
                "{:#}",
                result.expect_err("wrong playback role was accepted")
            );
            ensure!(
                diagnostic.contains(key.as_str()) && diagnostic.contains(role),
                "invalid audio role was not diagnosed: {diagnostic}"
            );
        } else {
            ensure!(result?, "selected audio did not finish preparing");
        }
        ensure!(
            loaded.events().tick() == tick
                && format!("{:?}", loaded.events().world.audio_commands) == queued,
            "audio preparation advanced simulation or consumed its FIFO"
        );
        loaded.events_mut().world.audio_commands.pop();
    }
    // Stored movie/cinematic identities do not prepare their unplayed decoders or actors.
    ensure!(
        !loaded.files().contains_key(&movie.file),
        "unplayed movie captured into scene bytes"
    );
    std::fs::remove_file(layer.path().join(movie_key.entry_path()))?;
    let removed = open()?;
    *app.world()
        .resource::<loading::Resident>()
        .files
        .write()
        .unwrap() = Some(metadata(&removed)?);
    super::start(app.world_mut(), Command::ReadSlots)?;
    finish_menu(&mut app)?;
    ensure!(
        matches!(
            super::current(app.world_mut())
                .unwrap()
                .save_slot(0)
                .unwrap(),
            Slot::Saved { .. }
        ),
        "missing movie blocked the save preview"
    );
    super::start(app.world_mut(), resonance_game::menu::Command::Load(0))?;
    let pending = app.world_mut().remove_resource::<super::Loading>().unwrap();
    let mut loaded = crate::test_support::await_preparation(&pending.0)?;
    let checkpoint = loaded.field().checkpoint()?;
    assert_eq!(checkpoint.progress.script_assets.len(), 4);
    assert!(!checkpoint.progress.script_state.contains_key("worker/film"));
    let wire = serde_json::to_vec(&checkpoint.progress)?;
    let mut restored: resonance_events::SavedProgress = serde_json::from_slice(&wire)?;
    let returned = resonance_content::session::SessionData::load(metadata(&after)?.as_ref())?;
    restored.recover(&returned)?;
    assert_eq!(restored.script_assets.len(), 5);
    assert_eq!(
        restored.script_state["worker/film"]
            .asset_ref()
            .unwrap()
            .key,
        movie_key.as_str()
    );
    // A real zero write to an unavailable movie must defeat later restoration.
    loaded.events_mut().set_global(0x344 / 4, 0)?;
    let mut cleared = loaded.field().checkpoint()?.progress;
    cleared.recover(&returned)?;
    assert_eq!(cleared.script_assets.len(), 4);
    assert!(cleared.script_state.contains_key("worker/film"));
    Ok(())
}
