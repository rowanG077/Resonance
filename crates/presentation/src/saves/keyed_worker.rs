//! One installed integration gate for the actual save, preview and load workers.
use super::*;
use crate::test_support::prelude::*;
use crate::test_support::write_layer;
use resonance_content::sound;
use resonance_content::{
    library::Mod,
    resources::{Key, Resource},
};
use resonance_game::menu::Mode;

fn publish<T: Resource>(root: &std::path::Path, name: &str, definition: &T) -> Result<Key<T>> {
    let key = Key::new(name)?;
    write_layer(
        root,
        &key.entry_path(),
        serde_json::to_vec_pretty(definition)?,
    )?;
    Ok(key)
}

fn first<T: Resource>(library: &Library) -> Result<&T> {
    library
        .catalogue()?
        .values()
        .next()
        .with_context(|| format!("missing {} fixture", T::FAMILY))
}

fn load(app: &mut App) -> Result<new_game::Session> {
    super::start(app.world_mut(), Command::Load(0))?;
    let Some(new_game::Request::Preparing(new_game::Source::Menu, task)) =
        app.world_mut().remove_resource::<new_game::Request>()
    else {
        anyhow::bail!("load worker missing");
    };
    crate::test_support::await_preparation(&task)
}

fn replace_menu(app: &mut App, page: Page) {
    let mut session = app.edit_resource::<new_game::Session>();
    session.field_mut().menu = Some(Menu::new(page, None, false));
}

fn refresh_metadata(app: &App, library: &Library) -> Result<()> {
    let resident = app.read_resource::<loading::Resident>();
    resident
        .files
        .install(Arc::new(resonance_content::prepared::Files::from_snapshot(
            library.snapshot(),
        )?));
    Ok(())
}

fn shifted<T: Resource>(before: &Library, after: &Library, key: &Key<T>) -> Result<()> {
    (before.catalogue::<T>()?.resolve(key)? != after.catalogue::<T>()?.resolve(key)?)
        .require_with(|| format!("fixture did not shift {key}"))
}
/// Wait for save and preview jobs without advancing the simulation clock.
fn finish_menu(app: &mut App) {
    app.wait(
        180,
        "save menu worker timed out",
        |app| {
            !app.world().contains_resource::<super::Pending>()
                && app
                    .world()
                    .get_resource::<Previews>()
                    .is_none_or(|p| p.reads.is_empty())
        },
        |app| super::update(app.world_mut()),
    );
}

fn list(app: &mut App) -> Result<Mut<'_, Menu>> {
    super::update(app.world_mut());
    finish_menu(app);
    super::current(app.world_mut()).context("save browser disappeared")
}

fn app(root: &Path, store: Store) -> App {
    let mut app = App::new();
    app.insert_resource(Persistence { store })
        .insert_resource(crate::test_support::run_options(root))
        .init_resource::<loading::Resident>();
    app
}

fn check_audio(
    session: &mut new_game::Session,
    resident: &loading::Resident,
    effect_key: &sound::Key,
    voice_key: &sound::Key,
    shifted_effect: sound::Key,
) -> Result<()> {
    use resonance_events::{
        AudioCommand::Named,
        NamedAudioCommand::{Sound, Voice},
    };
    let tick = session.events.tick();
    let effect = |sound| Sound {
        sound,
        pan: 64,
        volume: 127,
        slot: None,
        repeat: false,
    };
    let voice = Voice {
        sound: effect_key.clone(),
        sample_rate: Some(24000),
        completion: None,
    };
    session
        .audio_assets()
        .owners()
        .iter()
        .any(|(key, _)| key == effect_key.as_str())
        .require("expected the saved effect in the restored bank")?;
    for (command, expected_error) in [
        (effect(shifted_effect), None),
        (
            effect(voice_key.clone()),
            Some((voice_key, "Effect playback")),
        ),
        (voice, Some((effect_key, "RecordedVoice playback"))),
    ] {
        session.events.world.audio_commands.push(Named(command));
        let queued = format!("{:?}", session.events.world.audio_commands);
        let result = crate::test_support::until(180, 10, "selected audio worker timed out", || {
            Ok(session.media_ready(resident)?.then_some(()))
        });
        if let Some((key, role)) = expected_error {
            let error = result.expect_err("wrong playback role was accepted");
            let diagnostic = format!("{error:#}");
            (diagnostic.contains(key.as_str()) && diagnostic.contains(role))
                .require_with(|| format!("invalid audio role was not diagnosed: {diagnostic}"))?;
        } else {
            result?;
        }
        observe!(
            session.events.tick() => tick, format!("{:?}", session.events.world.audio_commands) => queued,
        );
        session.events.world.audio_commands.pop();
    }
    Ok(())
}

scenarios! {
    failed_listing_requires_a_successful_retry_before_selecting_a_slot(root = tempfile::tempdir()?) {
        {
            let blocked = root.path().join("saves");
            std::fs::write(&blocked, b"not a directory")?;
            let mut app = app(root.path(), Store::new(root.path()));
            app.insert_resource(title::TitleMenu(Menu::new(Page::Slots(Mode::Save), None, true)));
            let mut menu = list(&mut app)?;
        } => [menu.slots.is_none(), !menu.busy];
        {
            std::fs::remove_file(blocked)?;
            menu.step(resonance_game::field::tap(resonance_events::input::Button::Accept));
        } => [menu.busy, menu.ui.get("menu::slots_state::answer", -1) => -1];
        { let menu = list(&mut app)?; } => [menu.slots.as_ref().unwrap().is_empty()];
    }

    #[ignore = "requires RESONANCE_TEST_ASSETS; actual save/preview/load workers, no output devices"]
    packed_keys_survive_catalogue_reallocation_in_preview_and_full_loading(i = Install::new()?) {
        {
            use resonance_content::{movie, music, overworld::document::cinematics};
            use resonance_events::{AssetCell, SavedProgress};
            use symphonia_script::{Width::*, authored::{AssetReference, ScriptValue}};
            let sounds = i.base.catalogue::<sound::Definition>()?;
            let effect = sounds.values().find(|s| s.is_effect()).context("effect")?;
            let voice = sounds.values().find(|s| matches!(s, sound::Definition::Voice { .. })).context("voice")?;
            let music = first::<music::Definition>(&i.base)?;
            let movie = first::<movie::Definition>(&i.base)?;
            let mut cinematic = first::<cinematics::Presentation>(&i.base)?.clone();
            cinematic.completion = default();
            let root = i.work.path();
            let effect_key = publish(root, "audio/sounds/zz-save-worker/effect", effect)?;
            let voice_key = publish(root, "audio/sounds/zz-save-worker/voice", voice)?;
            let music_key = publish(root, "audio/music/zz-save-worker", music)?;
            let movie_key = publish(root, "movies/zz-save-worker", movie)?;
            let cinematic_key = publish(root, "world/cinematics/zz-save-worker", &cinematic)?;
            let open = || Library::open(&i.root, &[Mod {name: "save-worker".into(), root: root.into()}]);
            let before = open()?;
            let files = Arc::new(resonance_content::prepared::Files::from_snapshot(before.snapshot())?);
            let data = resonance_content::session::SessionData::load(&files)?;
            let mut checkpoint = crate::test_support::field_checkpoint(&data)?;

            // A removed mod can leave history after the last copy of its item was used.
            let spent = resonance_content::items::Key::new("items/retired")?;
            let viewed = Key::new("skits/retired")?;
            let seen = Key::new("monsters/retired")?;
            let party = &mut checkpoint.progress.party;
            party.found_items.insert(spent.clone());
            party.recent_items.push(spent.clone());
            party.viewed_skits.insert(viewed.clone());
            party.monsters.insert(seen.clone(), default());
            let cells = [
                (0x340, S8, "sound", effect_key.as_str()),
                (0x341, S8, "sound", voice_key.as_str()),
                (0x342, S16, "music", music_key.as_str()),
                (0x344, S32, "movie", movie_key.as_str()),
                (0x349, S8, "world_cinematic", cinematic_key.as_str()),
            ];
            let progress = &mut checkpoint.progress;
            progress.script_assets = cells.iter().map(|&(offset, width, family, key)| AssetCell {
                offset, width, asset: AssetReference { family: family.into(), key: key.into() }.into(),
            }).collect();
            progress.script_state.insert("worker/film".into(), ScriptValue::Asset(progress.script_assets[3].asset.clone()));
            let mut session = new_game::Session::start(&before, Some(&checkpoint))?;
            let saved = SceneCheckpoint::Field(session.field().checkpoint()?);
            session.field_mut().menu = Some(Menu::new(Page::Slots(Mode::Save), Some(saved), true));
            let saves = tempfile::tempdir()?;
            let store = Store::new(saves.path());
            let mut app = app(&i.root, store.clone());
            app.read_resource::<loading::Resident>().files.install(files);
            app.insert_resource(session);
            super::update(app.world_mut());
            finish_menu(&mut app);
            super::start(app.world_mut(), Command::Save(0))?;
            // Completion must not reach a replacement browser.
            replace_menu(&mut app, Page::Main);
            finish_menu(&mut app);
            let main = app.read_resource::<new_game::Session>().menu().unwrap();
            let wire = store.read(&super::slot_id(0)?)?;
            let save = resonance_formats::save::decode::<SceneCheckpoint>(&wire)?;
        } => [
            main.notice.is_none(), main.slots.is_none(), save.screenshot.is_none(),
            save.state.progress().script_assets.len() => 5,
        ];
        {
            // New resources change all the runtime catalogue ordinals.
            let shifted_effect = publish(root, "audio/sounds/aa-save-shift", effect)?;
            publish(root, "audio/music/aa-save-shift", music)?;
            publish(root, "movies/aa-save-shift", movie)?;
            publish(root, "world/cinematics/aa-save-shift", &cinematic)?;
            let after = open()?;
            shifted(&before, &after, &effect_key)?;
            shifted(&before, &after, &voice_key)?;
            shifted(&before, &after, &music_key)?;
            shifted(&before, &after, &movie_key)?;
            shifted(&before, &after, &cinematic_key)?;
            refresh_metadata(&app, &after)?;
            // Warming the next six files must leave 013 unread.
            for row in [11, 12] {
                store.write_new(&slot_id(row)?, &wire)?;
            }
            replace_menu(&mut app, Page::Slots(Mode::Load));
            super::current(app.world_mut()).unwrap().prime_page()?;
            let menu = list(&mut app)?;
        } => [
            matches!(menu.save_slot(11).unwrap(), Slot::Saved { .. }),
            matches!(menu.save_slot(12).unwrap(), Slot::Loading(_)),
            matches!(menu.save_slot(0).unwrap(), Slot::Saved { .. }),
        ];
        {
            let mut loaded = load(&mut app)?;
            let history = &loaded.field().checkpoint()?.progress.party;
        } => [
            history.found_items.contains(&spent), history.recent_items.contains(&spent),
            history.viewed_skits.contains(&viewed), history.monsters.contains_key(&seen),
        ];
        {
            for (offset, width, family, key) in cells {
                let value = loaded.events.memory().read_value(offset, width)?;
                let asset = value.asset_ref().context("field entry erased a packed resource")?;
                observe!(asset.family => family, asset.key => key);
            }
            check_audio(&mut loaded, app.read_resource(), &effect_key, &voice_key, shifted_effect)?;
        } => [!loaded.files().contains_key(&movie.file)];
        {
            std::fs::remove_file(root.join(movie_key.entry_path()))?;
            refresh_metadata(&app, &open()?)?;
            super::start(app.world_mut(), Command::ReadSlots)?;
            finish_menu(&mut app);
            let menu = super::current(app.world_mut()).unwrap();
        } => [matches!(menu.save_slot(0).unwrap(), Slot::Saved { .. })];
        {
            let mut loaded = load(&mut app)?;
            let progress = loaded.field().checkpoint()?.progress;
        } => [progress.script_assets.len() => 4, !progress.script_state.contains_key("worker/film")];
        {
            let mut restored: SavedProgress = serde_json::from_slice(&serde_json::to_vec(&progress)?)?;
            let returned = resonance_content::session::SessionData::prepare(&after, &default())?;
            restored.recover(&returned)?;
        } => [
            restored.script_assets.len() => 5,
            restored.script_state["worker/film"].asset_ref().unwrap().key => movie_key.as_str(),
        ];
        {
            // Fixture preparation must reactivate both forms of the movie key
            // before selecting scene assets and settling the loaded field.
            publish(root, "movies/zz-save-worker", movie)?;
            let bytes = crate::saves::fixture::field(&open()?, loaded.field().checkpoint()?)?;
            let fixture = resonance_formats::save::decode::<SceneCheckpoint>(&bytes)?;
            let captured = fixture.state.progress();
        } => [
            captured.script_assets => restored.script_assets,
            captured.script_state => restored.script_state,
        ];
        {
            // A real zero write to an unavailable movie must defeat later restoration.
            loaded.events.set_global(0x344 / 4, 0)?;
            let mut cleared = loaded.field().checkpoint()?.progress;
            cleared.recover(&returned)?;
        } => [cleared.script_assets.len() => 4, cleared.script_state.contains_key("worker/film")];
    }

    #[ignore = "requires RESONANCE_TEST_ASSETS; load a clear slot through the browser"]
    clear_slot_uses_current_grade_shop_when_the_old_setup_field_disappears(i = Install::new()?) {
        {
            use resonance_events::{SavedProgress, party::Party};
            use resonance_game::field::{FieldInput, tap};
            let data = resonance_content::session::SessionData::prepare(&i.base, &default())?;
            let mut progress = SavedProgress::new(Party::new(&data, default())?);
            progress.party.new_game_plus.cleared = true;
            progress.party.game_clears = 1;
            progress.party.grade_hundredths = 100_000;
            progress.write_global(&data, 0x10, 1)?;
            let clear = FieldCheckpoint {
                field: Key::new("fields/retired-setup")?,
                new_game_plus: true, position: [0.; 3], heading: 0., camera: None,
                progress, played_ticks: 9000, allow_incomplete_scripts: false,
            };
            let store = Store::new(i.work.path());
            store.write_new(&slot_id(0)?, &crate::test_support::encode_field_save("Clear", "Game cleared", clear)?)?;
            let mut app = app(&i.root, store);
            refresh_metadata(&app, &i.base)?;
            app.insert_resource(title::TitleMenu::load(&default()));
            super::current(app.world_mut()).unwrap().prime_page()?;
            let menu = list(&mut app)?;
        } => [matches!(menu.save_slot(0).unwrap(), Slot::Saved { .. })];
        {
            let mut session = load(&mut app)?;
        } => [session.field_key() => Some(&data.initial.new_game_plus_field)];
        {
            let field = session.field_mut();
            let accept = FieldInput {
                skip_dialogue: true,
                ..tap(resonance_events::input::Button::Accept)
            };
            for _ in 0..600 {
                if field.menu.is_some() { break; }
                field.step(accept)?;
            }
        } => [field.menu.as_ref().map(Menu::page) => Some(Page::GradeShop)];
    }
}
