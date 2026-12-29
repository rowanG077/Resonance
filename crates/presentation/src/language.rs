//! Apply text and audio preferences when Options closes. Scripts and live scene
//! state stay in place while a fresh library supplies messages, catalogues and media.
use crate::{
    RunOptions, audio, config::Preferences, field_audio, loading, new_game, saves, session_screen,
};
use anyhow::{Context as ContextExt, Result, ensure};
use bevy::{
    image::{CompressedImageFormatSupport, CompressedImageFormats},
    prelude::*,
};
use resonance_content::{
    library::{Library, Snapshot},
    menu_data::CustomizeSettings,
    preparation::ASSET_LIMIT,
    prepared::Files,
    sound, startup,
};
use std::{collections::BTreeSet, sync::Arc};

pub(super) type Pending = loading::Task<Prepared>;
pub(super) struct Prepared {
    library: Library,
    replacements: Vec<(Handle<Image>, Image)>,
    common: Arc<loading::startup::Common>,
    audio: field_audio::Cache,
    ui: crate::field_ui::Language,
    overlays: Vec<crate::field_ui::OverlayChange>,
    title: (Arc<Files>, Option<audio::PlaybackAssets>),
    title_menus: Arc<resonance_game::menu::script::Catalog>,
    title_art: Option<crate::Art>,
    scene: Scene,
}

enum Scene {
    Title,
    Field(Arc<Files>, Arc<field_audio::Assets>),
    World(Arc<crate::overworld::Package>),
}

/// Keep the player's saved preference for each selector hidden by this installation.
pub(super) fn restore_choices(settings: &mut CustomizeSettings, library: &Library) {
    if library.languages().len() > 1 {
        library.language().clone_into(&mut settings.text_language);
    }
    if library.audio_languages().len() > 1 {
        library
            .audio_language()
            .clone_into(&mut settings.audio_language);
    }
}

pub(super) fn requested_change<'a>(
    library: &'a Library,
    settings: &'a CustomizeSettings,
) -> Option<(&'a str, &'a str)> {
    let text = if library.languages().len() > 1 {
        settings.text_language.as_str()
    } else {
        library.language()
    };
    let audio = if library.audio_languages().len() > 1 {
        settings.audio_language.as_str()
    } else {
        library.audio_language()
    };
    (library.language() != text || library.audio_language() != audio).then_some((text, audio))
}

pub(super) fn update(world: &mut World) {
    let Some(library) = world
        .get_resource::<loading::Resident>()
        .and_then(|resident| resident.library.as_ref())
    else {
        return;
    };
    let Some(preferences) = world.get_resource::<Preferences>() else {
        return;
    };
    let current;
    let result = if let Some(pending) = world.get_resource::<Pending>() {
        let result = match pending.poll() {
            Ok(None) => return,
            Ok(Some(ready)) => ready,
            Err(error) => Err(error),
        };
        current = library.clone();
        world.remove_resource::<Pending>();
        // Live devices keep sampling while the field and world clocks are
        // stopped. Discard taps from the loading screen, preserving holds.
        if !world.contains_resource::<saves::ScenarioInput>() {
            if let Some(mut controls) = world.get_resource_mut::<crate::field_view::Controls>() {
                controls.clear_actions();
            }
            if let Some(mut controls) = world.get_resource_mut::<crate::overworld::Controls>() {
                controls.consume();
            }
        }
        result.and_then(|data| apply(world, data))
    } else {
        let Some((text, audio)) = requested_change(library, &preferences.settings) else {
            return;
        };
        if busy(world) {
            return;
        }
        current = library.clone();
        prepare(world, library.clone(), text.to_owned(), audio.to_owned())
            .map(|task| world.insert_resource(task))
    };
    if let Err(error) = result {
        // An unavailable translation should not break the next launch or
        // trigger another preparation on every frame.
        let mut preferences = world.resource_mut::<Preferences>();
        let mut settings = preferences.settings.clone();
        restore_choices(&mut settings, &current);
        if let Err(error) = preferences.commit(settings) {
            warn!("Cannot restore language settings in config.toml: {error:#}");
        }
        if let Some(mut session) = world.get_resource_mut::<new_game::Session>() {
            if let Some(party) = &mut session.events_mut().world.party {
                restore_choices(&mut party.settings.preferences, &current);
            }
            if let Some(checkpoint) = session.menu_mut().and_then(|menu| menu.checkpoint.as_mut()) {
                restore_choices(
                    &mut checkpoint.progress_mut().party.settings.preferences,
                    &current,
                );
            }
        }
        saves::report(world, Err(error.context("Cannot switch language settings")));
    }
}

/// Wait for scene scripts and nested menus to return before replacing their
/// compiled templates.
fn busy(world: &World) -> bool {
    if world.contains_resource::<saves::title::TitleMenu>()
        || world.contains_resource::<new_game::Request>()
        || world.contains_resource::<crate::overworld::warm::Candidate>()
        || world.contains_resource::<loading::Pending>()
        || world.contains_resource::<loading::FieldPending>()
        || world.contains_resource::<loading::WorldPending>()
        || !loading::startup::ready(world)
    {
        return true;
    }
    let Some(session) = world.get_resource::<new_game::Session>() else {
        return world
            .get_resource::<crate::Events>()
            .is_some_and(|events| events.0.authored_task_active());
    };
    let events = session.events();
    let active = match &session.scene {
        new_game::Scene::Field(field) => {
            field.session.authored_event_pending()
                || field.session.active_skit.is_some()
                || field.session.shop.is_some()
                || field.session.crafting.is_some()
                || field.session.casino.is_some()
        }
        new_game::Scene::World(scene, _) => {
            events.authored_task_active()
                || scene.session.active_skit.is_some()
                || scene.session.cinematic.is_some()
        }
    };
    active
        || session
            .menu()
            .is_some_and(|menu| !menu.can_change_language())
        || session.media_capturing()
        || events.world.blocked_by_movie()
        || events.battle_pending()
        || events.world.field_transition.is_some()
        || events.world.world_transition.is_some()
        || events.world.screen_request.is_some()
        || !events.world.resource_requests.is_empty()
}

/// Preserve the scene's exact selection, including script-loaded resources.
fn recapture<T>(
    mut snapshot: Snapshot,
    files: &Files,
    cancelled: &impl Fn() -> bool,
    capture_audio: impl FnOnce(&mut Snapshot) -> Result<T>,
) -> Result<(Arc<Files>, T)> {
    // A prepared speech key may now point to a different recording or silence.
    // Resolve these from the new bank without retaining both dubs. Other media
    // can still be needed by the scene independently of its audio bank.
    let sounds = snapshot.library().catalogue::<sound::Definition>()?;
    let mut replaced = BTreeSet::new();
    for (key, voice) in files.catalogue::<sound::Definition>()?.iter() {
        if let Some((source, _)) = voice.voice()
            && let Some(path) = source.path()
            && files.contains_key(&key.entry_path())
            && sounds
                .get(key)?
                .voice()
                .and_then(|(source, _)| source.path())
                != Some(path)
        {
            replaced.insert(path);
        }
    }
    for (name, previous) in files.bindings() {
        ensure!(!cancelled(), "language preparation cancelled");
        if !replaced.contains(name.as_str()) {
            let selected = snapshot.resolve(name)?;
            // Only replay resident reads. A song can share its original FLAC
            // with a sound, then switch to a different stream below.
            if selected.silence().is_none()
                && (previous.silence().is_some() || files.contains_key(name))
            {
                snapshot.read(name, ASSET_LIMIT)?;
            }
        }
    }
    for path in files.keys() {
        if path.contains('#') || snapshot.contains_key(path) {
            continue;
        }
        ensure!(!cancelled(), "language preparation cancelled");
        if !replaced.contains(path.as_str()) {
            snapshot.read(path, ASSET_LIMIT)?;
        }
    }
    if resonance_content::credits::Manifest::captured(files) {
        resonance_content::credits::document::capture(&mut snapshot, cancelled)?;
    }
    let audio = capture_audio(&mut snapshot)?;
    let files = Files::from_snapshot(snapshot, cancelled, files.diagnostics().clone())?;
    Ok((Arc::new(files), audio))
}

/// Decode path-bound images from the same capture as the active and retained
/// scenes. An edit during preparation cannot give the renderer a second version.
fn images(
    server: Option<&AssetServer>,
    mut snapshot: Snapshot,
    changed_media: &BTreeSet<String>,
    formats: CompressedImageFormats,
) -> Result<Vec<(Handle<Image>, Image)>> {
    let Some(server) = server else {
        return Ok(Vec::new());
    };
    let mut replacements = Vec::new();
    for path in changed_media {
        if let Some(handle) = server.get_handle::<Image>(crate::texture::model_path(path)) {
            let bytes = snapshot.read(path, ASSET_LIMIT)?;
            let replacement = crate::texture::decode(path, &default(), formats, bytes.to_vec())?;
            replacements.push((handle, replacement));
        }
    }
    Ok(replacements)
}

/// A field's asset reader cannot see title-only redirects. Decode them from
/// the retained title snapshot before committing either scene.
fn title_artwork(
    manifest: resonance_content::TitleAssets,
    snapshot: &mut Snapshot,
    server: &AssetServer,
    formats: CompressedImageFormats,
) -> Result<crate::Art> {
    let mut images = Vec::new();
    for image in crate::Art::textures(&manifest) {
        let path = &image.path;
        let handle = match server.get_handle::<Image>(path.clone()) {
            Some(handle) if server.is_loaded(handle.id()) => handle,
            _ => server.add(crate::texture::decode(
                path,
                &default(),
                formats,
                snapshot.read(path, ASSET_LIMIT)?.to_vec(),
            )?),
        };
        images.push(crate::TitleImage {
            handle,
            size: [image.width, image.height],
        });
    }
    Ok(crate::Art { manifest, images })
}

fn prepare(world: &World, previous: Library, text: String, audio: String) -> Result<Pending> {
    let options = world.resource::<RunOptions>();
    let root = options.assets.clone();
    let mods = options.mods.clone();
    let diagnostics = world.resource::<loading::Resident>().diagnostics.clone();
    let formats = world
        .get_resource::<CompressedImageFormatSupport>()
        .map_or(CompressedImageFormats::NONE, |supported| supported.0);
    let title = world.resource::<session_screen::Title>();
    let has_title_audio = title.audio.is_some();
    let title = title.files.clone().context("missing title content")?;
    let server = world.get_resource::<AssetServer>().cloned();
    let title_detached = world
        .get_resource::<crate::Art>()
        .map(|art| art.images.iter().any(|image| image.handle.path().is_none()));
    let resident = world.get_resource::<crate::field_ui::Resident>().cloned();
    let mut field = None;
    let mut overworld = None;
    if let Some(session) = world.get_resource::<new_game::Session>() {
        let bank = session.audio_assets();
        match &session.scene {
            new_game::Scene::Field(scene) => {
                let package = &scene.package;
                field = Some((
                    package.files.clone(),
                    package.assets.key.clone(),
                    package.assets.overlays.clone(),
                    bank.clone(),
                ));
            }
            new_game::Scene::World(scene, _) => {
                let mut assets = scene.session.events.persistent_assets()?;
                assets.extend(bank.references());
                let models = scene.required_models(&assets)?;
                overworld = Some((assets, models));
            }
        }
    }
    Pending::spawn("language settings", move |stop| {
        let library = Library::open_paths_with_languages(&root, &mods, &text, &audio)?;
        ensure!(
            library.language() == text,
            "text language {text} is unavailable"
        );
        ensure!(
            library.audio_language() == audio,
            "audio language {audio} is unavailable"
        );
        ensure!(
            previous.document_paths().eq(library.document_paths()),
            "the installed content changed, restart to load the new catalogues"
        );
        let changed_media = library.changed_localized_media(&previous);
        let (common, audio) =
            loading::startup::Common::capture(library.clone(), diagnostics.clone(), stop.clone())?;
        let cancelled = || stop.load(std::sync::atomic::Ordering::Relaxed);
        let mut cache = loading::Cache { audio, ..default() };
        cache.common.install(common.clone());
        // Share first reads while each scene keeps just its own dependencies.
        let capture = library.snapshot_with(&common.files)?.concurrent();
        let mut title_art = None;
        let title = recapture(capture.view(), &title, &cancelled, |snapshot| {
            let (definition, _) = startup::capture(snapshot, false, &cancelled)?;
            let audio = has_title_audio
                .then(|| {
                    audio::PlaybackAssets::capture(
                        snapshot,
                        &definition,
                        diagnostics.clone(),
                        &cancelled,
                    )
                })
                .transpose()?;
            if let (Some(server), Some(detached)) = (&server, title_detached)
                && (previous
                    .document::<startup::Definition>(startup::PATH)?
                    .artwork
                    != definition.artwork
                    || detached
                        && crate::Art::textures(&definition.artwork)
                            .any(|texture| changed_media.contains(&texture.path)))
            {
                title_art = Some(title_artwork(
                    definition.artwork,
                    snapshot,
                    server,
                    formats,
                )?);
            }
            Ok(audio)
        })?;
        let title_menus = loading::startup::Common::menu_scripts(Some(&common), &title.0)?;
        let mut overlays = Vec::new();
        let scene = if let Some((files, key, banks, previous)) = field {
            let (files, bank) = recapture(capture.view(), &files, &cancelled, |snapshot| {
                overlays =
                    crate::field_ui::OverlayChange::capture(&banks, &files, snapshot, formats)?;
                let definition = snapshot.capture_resource(&key)?;
                let mut bank = cache.audio.capture_named(
                    &definition.audio,
                    snapshot,
                    diagnostics,
                    cancelled,
                )?;
                let references = previous.references().collect::<Vec<_>>();
                cache
                    .audio
                    .augment_named(&mut bank, &references, snapshot, &cancelled)?;
                Ok(bank)
            })?;
            Scene::Field(files, bank)
        } else if let Some((assets, models)) = overworld {
            Scene::World(Arc::new(crate::overworld::Package::from_snapshot(
                capture.view(),
                &mut cache,
                None,
                &assets,
                &models,
                cancelled,
                diagnostics,
            )?))
        } else {
            Scene::Title
        };
        let replacements = images(server.as_ref(), capture.finish()?, &changed_media, formats)?;
        let ui = crate::field_ui::Language::prepare(
            &previous,
            &library,
            &changed_media,
            &common.files,
            match &scene {
                Scene::Field(files, _) => Some(files),
                _ => None,
            },
            formats,
            resident.as_ref(),
        )?;
        Ok(Prepared {
            library,
            replacements,
            common,
            audio: cache.audio,
            ui,
            overlays,
            title,
            title_menus,
            title_art,
            scene,
        })
    })
}

fn apply(world: &mut World, prepared: Prepared) -> Result<()> {
    let Prepared {
        library,
        replacements,
        common,
        audio,
        ui,
        overlays,
        title: (title, title_audio),
        title_menus,
        title_art,
        scene,
    } = prepared;
    ensure!(
        matches!(scene, Scene::Title) != world.contains_resource::<new_game::Session>(),
        "scene changed during language switch"
    );
    let selector = matches!(scene, Scene::Title)
        .then(|| {
            let session = world
                .get_resource::<crate::Menu>()
                .map(|m| m.0)
                .unwrap_or_default();
            let ui = world
                .get_resource::<saves::title::Selector>()
                .map(|s| s.ui().clone())
                .unwrap_or_default();
            saves::title::Selector::open(title_menus.clone(), session, ui)
        })
        .transpose()?;
    // Returning to the title starts a fresh VM. The visible title, if any,
    // keeps its current clock and background animation.
    let mut title_events = world
        .resource::<session_screen::Title>()
        .events
        .as_ref()
        .map(resonance_events::EventRuntime::fresh)
        .transpose()?;
    if let Some(events) = &mut title_events {
        let scene = world.resource::<crate::title_field::Scene>();
        let program = resonance_content::scenario::program(&title, &scene.assets.script)?;
        let resources = Arc::new(resonance_events::ResourceLibrary {
            library: Some(library.clone()),
            ..events.resources().clone()
        });
        events.change_language(program.clone(), resources.clone())?;
        if !world.contains_resource::<new_game::Session>()
            && let Some(mut live) = world.get_resource_mut::<crate::Events>()
        {
            live.0.change_language(program, resources)?;
        }
    }
    // All fallible preparation precedes changing the active scene.
    let files = if let Some(mut session) = world.get_resource_mut::<new_game::Session>() {
        let bank = match (&mut session.scene, scene) {
            (new_game::Scene::Field(field), Scene::Field(files, bank)) => {
                let package = Arc::make_mut(&mut field.package);
                package.change_language(&mut field.session, files, &common)?;
                package.audio = bank.clone();
                bank
            }
            (new_game::Scene::World(scene, package), Scene::World(updated)) => {
                scene.session.change_language(&updated.world)?;
                scene.package = updated.world.clone();
                *package = updated;
                package.audio.clone()
            }
            _ => anyhow::bail!("scene changed during language switch"),
        };
        bank.install_voice_clocks(&mut session.events_mut().world);
        session.select_audio(bank);
        session.files()
    } else {
        title.clone()
    };
    if let Some(assets) = &title_audio {
        if let Some(mut sounds) = world.get_resource_mut::<audio::MenuSounds>()
            && let Some(control) = &mut sounds.control
        {
            control.select_cues(assets);
        }
        if let Some(mut pending) = world.get_resource_mut::<crate::PendingAudio>()
            && pending.0.is_some()
        {
            pending.0 = Some(assets.clone());
        }
    }
    let mut retained = world.resource_mut::<session_screen::Title>();
    retained.audio = title_audio;
    retained.files = Some(title);
    retained.menu_scripts = title_menus;
    retained.events = title_events;
    if let Some(selector) = selector {
        world.insert_resource(selector);
    }
    if let Some(art) = title_art {
        let visibility = if world.contains_resource::<new_game::Session>() {
            Visibility::Hidden
        } else {
            Visibility::Inherited
        };
        let mesh = world
            .resource_mut::<Assets<Mesh>>()
            .add(Rectangle::new(1., 1.));
        let quads = art.quads(mesh, &mut world.resource_mut::<Assets<crate::TitleText>>());
        world.despawn_all::<With<crate::TitleQuad>>();
        world.spawn_batch(quads.into_iter().map(|quad| (quad, visibility)));
        world.insert_resource(art);
    }
    loading::party::reset(world);
    if world
        .resource::<loading::Resident>()
        .library
        .as_ref()
        .is_some_and(|active| active.language() != library.language())
    {
        crate::model_preview::reset(world);
    }
    info!(
        "Changed language settings to text={}, audio={}",
        library.language(),
        library.audio_language()
    );
    world.resource_mut::<loading::Resident>().change_language(
        library.clone(),
        common,
        audio,
        files,
    );
    // Redirected overlay images load from the newly installed field snapshot.
    crate::field_effects::change_language(world, &overlays);
    ui.install(world, &library, &overlays);
    for (handle, mut replacement) in replacements {
        if let Some(mut image) = world.resource_mut::<Assets<Image>>().get_mut(&handle) {
            // Preserve each live material's sampling and residency settings.
            replacement.sampler = image.sampler.clone();
            replacement.asset_usage = image.asset_usage;
            *image = replacement;
        }
    }
    Ok(())
}

#[test]
fn recapture_keeps_named_music_streamed_when_a_voice_changes_to_or_from_silence() -> Result<()> {
    use resonance_content::{library, music};
    use std::fs;

    let root = tempfile::tempdir()?;
    let root = root.path();
    fs::write(
        root.join(library::DESCRIPTOR),
        serde_json::to_vec(&library::Descriptor {
            version: library::VERSION,
            game: library::GAME.into(),
        })?,
    )?;
    fs::create_dir(root.join("_packed"))?;
    fs::write(root.join("_packed/song.flac"), b"song")?;
    fs::write(root.join("_packed/localized.flac"), b"localized song")?;
    fs::write(root.join("_packed/line.flac"), b"dub")?;
    fs::write(
        root.join("audio.collection.jsonc"),
        br#"{
            "music#song":{"source":"_packed/song.flac"},
            "effects#chime":{"source":"_packed/song.flac"},
            "localization/japanese/music#song":{"source":"_packed/localized.flac"},
            "takes#line":{"silence":{"frames":20,"sample_rate":32000,"channels":1}},
            "localization/japanese/takes#line":{"source":"_packed/line.flac"}
        }"#,
    )?;
    let english = Library::open(root, &[])?;
    let japanese = Library::open_with_languages(root, &[], "english", "japanese")?;
    let song = |snapshot: &mut Snapshot| music::capture(snapshot, "music#song", &|| false);
    let capture = english.snapshot().concurrent();
    capture.view().read("effects#chime", ASSET_LIMIT)?;
    song(&mut capture.view())?;
    let common = Files::from_snapshot(capture.finish()?, || false, default())?;
    let mut snapshot = english.snapshot_with(&common)?;
    assert!(snapshot.resolve("takes#line")?.silence().is_some());
    let files = Files::from_snapshot(snapshot, || false, default())?;
    assert!(!files.contains_key("music#song"));
    let (dub, stream) = recapture(japanese.snapshot(), &files, &|| false, song)?;
    assert_eq!(stream.len()?, b"localized song".len() as u64);
    assert_eq!(&*dub.read("effects#chime")?, b"song");
    assert_eq!(&*dub.read("takes#line")?, b"dub");
    assert!(!dub.contains_key("music#song"));
    let (original, _) = recapture(english.snapshot(), &dub, &|| false, song)?;
    assert_eq!(&*original.read("effects#chime")?, b"song");
    assert!(original.resolve("takes#line")?.silence().is_some());
    assert!(!original.contains_key("takes#line"));
    assert!(!original.contains_key("music#song"));
    Ok(())
}

#[test]
#[ignore = "requires multilingual Steam content in RESONANCE_TEST_ASSETS"]
fn switch_language_preserves_active_field_and_menu() -> Result<()> {
    use crate::{field_ui, field_view, new_game::Session, overworld};
    use bevy::ecs::system::RunSystemOnce;
    use resonance_events::input::Button;
    use resonance_game::menu::{Menu, Page};
    let root = crate::test_support::installed_assets()?;
    let custom = tempfile::tempdir()?;
    resonance_content::library::init_mod(custom.path())?;
    let localized = custom.path().join("localization/french/fonts/dialogue");
    std::fs::create_dir_all(&localized)?;
    std::fs::write(
        localized.join("font.jsonc"),
        r#"{
        "/texture": "fonts/dialogue/french.ktx2",
        "/width": 2000, "/glyphs/0/position/0": 2
    }"#,
    )?;
    std::fs::create_dir_all(custom.path().join("fonts/dialogue"))?;
    std::fs::write(
        custom.path().join("fonts/dialogue/french.ktx2"),
        resonance_asset_writer::ktx2::encode_rgba8(2, 2, &[127; 16])?,
    )?;
    let gel = custom.path().join("localization/french/items/apple-gel");
    std::fs::create_dir_all(&gel)?;
    std::fs::write(
        gel.join("item.jsonc"),
        r#"{"/icon/image":"gel.ktx2","/icon/size":[13,17],"/icon/rect":[1,3,12,14]}"#,
    )?;
    std::fs::write(
        custom.path().join("gel.ktx2"),
        resonance_asset_writer::ktx2::encode_rgba8(13, 17, &[69; 13 * 17 * 4])?,
    )?;
    let controls = custom.path().join("localization/french/ui/controls");
    std::fs::create_dir_all(&controls)?;
    std::fs::copy(
        custom.path().join("gel.ktx2"),
        controls.join("input-prompts.ktx2"),
    )?;
    std::fs::write(
        controls.join("input-prompts.jsonc"),
        r#"{"/size":[13,17],"/icons":{"button":[2,3,4,5]},"/pressed":{}}"#,
    )?;
    let overlay = custom
        .path()
        .join("localization/french/overlays/fields/iselia-0332/local-01");
    std::fs::create_dir_all(&overlay)?;
    std::fs::write(
        overlay.join("overlay.jsonc"),
        r#"{"/2/images/0":"caption.ktx2","/2/sampler":{"mag_filter":"nearest"}}"#,
    )?;
    std::fs::copy(
        custom.path().join("gel.ktx2"),
        custom.path().join("caption.ktx2"),
    )?;
    let buttons = custom.path().join("localization/french/ui/title");
    std::fs::create_dir_all(&buttons)?;
    std::fs::write(
        custom.path().join("localization/french/ui/dialogue.jsonc"),
        r#"{"/symbols/image":"gel.ktx2","/shading/image":"fonts/dialogue/french.ktx2","/cursor/image":"gel.ktx2"}"#,
    )?;
    std::fs::write(
        buttons.join("title.jsonc"),
        r#"{"/artwork/2/top":245.0,"/artwork/2/selected_image":{"image":"highlight.ktx2","size":[13,17]}}"#,
    )?;
    std::fs::copy(
        custom.path().join("gel.ktx2"),
        custom.path().join("highlight.ktx2"),
    )?;
    // Two live surfaces start with identical bytes. Only one is localized.
    std::fs::create_dir(custom.path().join("_packed"))?;
    std::fs::copy(
        custom.path().join("gel.ktx2"),
        custom.path().join("_packed/sign.ktx2"),
    )?;
    std::fs::copy(
        custom.path().join("fonts/dialogue/french.ktx2"),
        custom.path().join("_packed/french.ktx2"),
    )?;
    std::fs::write(
        custom.path().join("signs.collection.jsonc"),
        r#"{
        "signs#north": {"source":"_packed/sign.ktx2"},
        "signs#south": {"source":"_packed/sign.ktx2"},
        "localization/french/signs#north": {"source":"_packed/french.ktx2"}
    }"#,
    )?;
    let mut options = crate::test_support::run_options(&root);
    options.mods.push(custom.path().to_owned());
    let library = Library::open_paths(&root, &options.mods)?;
    ensure!(
        library
            .languages()
            .iter()
            .any(|language| language.id == "french"),
        "this test requires a multilingual Steam import"
    );
    let title = crate::title_field::prepare(&library, false, Default::default())?;
    let mut app = App::new();
    loading::install(&mut app, Some(&library));
    app.add_plugins((MinimalPlugins, AssetPlugin::default()))
        .init_asset::<Image>()
        .init_asset::<Mesh>()
        .init_asset::<crate::TitleText>()
        .register_asset_loader(crate::texture::Loader(CompressedImageFormats::NONE))
        .init_resource::<Preferences>();
    *app.world()
        .resource::<loading::Resident>()
        .files
        .write()
        .unwrap() = Some(title.files.clone());
    let button = title
        .art
        .iter()
        .find(|art| art.choice == Some(resonance_content::startup::Choice::NewGame))
        .unwrap();
    let selected = button.selected_image.as_ref().unwrap();
    let english_button = (button.top, [selected.width, selected.height]);
    let handle = app
        .world()
        .resource::<AssetServer>()
        .load::<Image>(button.image.path.clone());
    let mut signs = library.snapshot();
    signs.read("signs#north", ASSET_LIMIT)?;
    signs.read("signs#south", ASSET_LIMIT)?;
    let _scope = app
        .world()
        .resource::<loading::Resident>()
        .scope(Arc::new(Files::from_snapshot(
            signs,
            || false,
            Default::default(),
        )?));
    let [north, south] = ["signs#north", "signs#south"].map(|name| {
        app.world()
            .resource::<AssetServer>()
            .load::<Image>(crate::texture::model_path(name))
    });
    let start = std::time::Instant::now();
    while [&handle, &north, &south]
        .iter()
        .any(|&h| !app.world().resource::<Assets<Image>>().contains(h))
    {
        ensure!(
            start.elapsed().as_secs() < 30,
            "title button or signs did not load"
        );
        app.update();
        std::thread::sleep(std::time::Duration::from_millis(1));
    }
    let world = app.world_mut();
    assert_eq!(
        world
            .resource::<Assets<Image>>()
            .get(&north)
            .unwrap()
            .width(),
        13
    );
    let original = world
        .resource::<Assets<Image>>()
        .get(&handle)
        .unwrap()
        .data
        .clone();
    world.insert_resource(options);
    world.insert_resource(title.scene);
    world.insert_resource(crate::Art {
        manifest: title.art,
        images: Vec::new(),
    });
    world.insert_resource(session_screen::Title {
        files: Some(title.files),
        menu_scripts: title.menu_scripts,
        events: Some(title.events),
        audio: Some(title.audio),
    });
    let mut snapshot = library.snapshot();
    resonance_content::preparation::records(&mut snapshot, &|| false)?;
    let mut saved = crate::test_support::field_checkpoint(&Files::from_snapshot(
        snapshot,
        || false,
        Default::default(),
    )?)?;
    saved.progress.party.settings.preferences.text_language = "french".into();
    saved.progress.party.settings.preferences.audio_language = "japanese".into();
    let mut session = Session::capture_start(
        &library,
        Some(saved.clone()),
        None,
        &mut default(),
        Default::default(),
        || false,
    )?;
    let files = session.files();
    *world.resource::<loading::Resident>().files.write().unwrap() = Some(files.clone());
    let resident = field_ui::Resident::default();
    let mut materials = Assets::<field_ui::Surface>::default();
    let server = world.resource::<AssetServer>().clone();
    let mut effects = Assets::default();
    world.insert_resource(crate::field_effects::Artwork::load(
        session.field_assets(),
        &server,
        &mut Assets::default(),
        &mut effects,
        &files,
        None,
    )?);
    world.insert_resource(effects);
    let artwork = field_ui::Artwork::load_with(
        session.field_assets(),
        &server,
        &mut materials,
        &mut world.resource_mut::<Assets<Image>>(),
        CompressedImageFormats::NONE,
        &files,
        &resident,
    )?;
    let original_gel = artwork.item_sprite("items/apple-gel")?;
    let original_button = artwork.input_sprite("button");
    let cursor = server
        .get_handle::<Image>("ui/cursors/gold-blade.ktx2")
        .unwrap();
    let dialogue = materials
        .iter()
        .find(|(_, surface)| {
            let [source, _, frame, _] = surface.native().0;
            source == cursor.id() && frame != source
        })
        .unwrap()
        .0;
    let caption = server
        .get_handle::<Image>("overlays/fields/iselia-0332/local-01/texture-2.ktx2")
        .unwrap();
    let caption_surface = materials
        .iter()
        .find(|(_, surface)| surface.native().0[0] == caption.id())
        .unwrap()
        .0;
    let title_menu = field_ui::MenuOverlay::load_with(
        |path| Ok(files.read(path)?.to_vec()),
        &library,
        &server,
        &mut materials,
        files.diagnostics(),
        &resident,
    )?;
    world.insert_resource(artwork);
    world.insert_resource(title_menu);
    world.insert_resource(materials);
    world.insert_resource(resident);
    let mut menu = Menu::new(
        Page::Main,
        Some(resonance_game::Checkpoint::Field(saved)),
        true,
    );
    menu.ui.set("menu::main_state::selected", 3);
    session.field_mut().menu = Some(menu);
    let previous = session.events().program().clone();
    let tick = session.events().world.tick;
    let progress = serde_json::to_value(session.events().save_progress()?)?;
    let service = session.field_package().services.memory_tutorial.clone();
    let owner = service.start(session.events_mut())?;
    world.insert_resource(session);
    crate::config::update(world);
    update(world);
    assert!(!world.contains_resource::<Pending>());
    world
        .resource_mut::<Session>()
        .events_mut()
        .cancel_authored(owner)?;
    update(world);
    assert!(world.contains_resource::<Pending>());
    // Both live samplers run on render frames while simulation is suspended.
    world.init_resource::<ButtonInput<KeyCode>>();
    world.init_resource::<field_view::Controls>();
    world.init_resource::<overworld::Controls>();
    let sample = |world: &mut World| {
        world.run_system_once(field_view::gather_controls).unwrap();
        world.run_system_once(overworld::controls).unwrap();
        world.resource_mut::<ButtonInput<KeyCode>>().clear();
    };
    let mut keys = world.resource_mut::<ButtonInput<KeyCode>>();
    keys.press(KeyCode::ArrowRight);
    keys.press(KeyCode::Space);
    sample(world);
    world
        .resource_mut::<ButtonInput<KeyCode>>()
        .release(KeyCode::Space);
    sample(world);
    let buffered = world.resource::<field_view::Controls>().current();
    assert!(buffered.pressed(Button::Accept));
    while let Some(task) = world.get_resource::<Pending>() {
        ensure!(
            task.started.elapsed().as_secs() < 180,
            "language change timed out"
        );
        std::thread::sleep(std::time::Duration::from_millis(10));
        update(world);
    }
    let confirm = |world: &mut World| {
        let field = world.resource_mut::<field_view::Controls>().consume();
        let map = world.resource_mut::<overworld::Controls>().consume();
        assert_eq!(field.direction, [1., 0.]);
        assert_eq!(map.travel.stick, field.direction);
        (field.pressed(Button::Accept), map.confirm)
    };
    assert_eq!(confirm(world), (false, false));
    world
        .resource_mut::<ButtonInput<KeyCode>>()
        .press(KeyCode::Space);
    sample(world);
    assert_eq!(confirm(world), (true, true));
    let button = |app: &mut App| {
        app.update();
        let world = app.world_mut();
        let (quad, visibility) = world
            .query::<(&crate::TitleQuad, &Visibility)>()
            .iter(world)
            .find(|(quad, _)| quad.row == Some(0))
            .unwrap();
        assert_eq!(*visibility, Visibility::Hidden);
        let art = world.resource::<crate::Art>();
        let image = &art.images[quad.selected_index.unwrap()];
        let images = world.resource::<Assets<Image>>();
        (
            (quad.top, image.size),
            images.get(&image.handle).unwrap().size(),
        )
    };
    assert_eq!(button(&mut app), ((245., [13, 17]), UVec2::new(13, 17)));
    let world = app.world_mut();
    let session = world.resource::<Session>();
    assert_eq!(tick, session.events().world.tick);
    assert_eq!(
        progress,
        serde_json::to_value(session.events().save_progress()?)?
    );
    assert!(previous.same_scenario(session.events().program()));
    assert!(previous.messages() != session.events().program().messages());
    assert!(!Arc::ptr_eq(
        &service,
        &session.field_package().services.memory_tutorial
    ));
    let images = world.resource::<Assets<Image>>();
    let translated = images.get(&handle).unwrap();
    assert_eq!(images.get(&north).unwrap().width(), 2);
    assert_eq!(images.get(&south).unwrap().width(), 13);
    let art = world.resource::<field_ui::Artwork>();
    assert_eq!(art.input_sprite("button"), ([2, 3, 4, 5], [13, 17]));
    assert_eq!(art.font.width, 2000);
    assert_eq!(art.font.glyphs[&' '].rect[0], 2);
    assert_eq!(images.get(art.font_image()).unwrap().width(), 2);
    let surfaces = world.resource::<Assets<field_ui::Surface>>();
    let [pointer, _, frame, shading] = surfaces.get(dialogue).unwrap().native().0;
    assert_eq!(images.get(pointer).unwrap().width(), 13);
    assert_eq!(images.get(frame).unwrap().width(), 13);
    assert_eq!(images.get(shading).unwrap().width(), 2);
    assert!(
        matches!(&images.get(frame).unwrap().sampler, bevy::image::ImageSampler::Descriptor(s) if s.mag_filter == bevy::image::ImageFilterMode::Linear)
    );
    assert!(
        world
            .resource::<field_ui::MenuOverlay>()
            .images()
            .any(|id| id.id() == pointer)
    );
    assert!(
        world
            .resource::<field_ui::MenuOverlay>()
            .images()
            .any(|image| image == art.font_image())
    );
    let (rect, gel) = art.item_sprite("items/apple-gel")?;
    assert_eq!(rect, [1, 3, 12, 14]);
    assert_eq!(images.get(&gel).unwrap().size(), UVec2::new(13, 17));
    let binding = |world: &World| {
        world
            .resource::<Assets<field_ui::Surface>>()
            .get(caption_surface)
            .unwrap()
            .native()
            .0
    };
    let [source, sampling, ..] = binding(world);
    assert!(session.files().contains_key("caption.ktx2"));
    assert_eq!(
        source,
        server.get_handle::<Image>("caption.ktx2").unwrap().id()
    );
    assert!(
        world
            .resource::<Assets<crate::materials::TitleSurface>>()
            .iter()
            .any(|(_, surface)| {
                surface
                    .color
                    .as_ref()
                    .is_some_and(|image| image.id() == source)
            })
    );
    assert!(
        matches!(&images.get(sampling).unwrap().sampler, bevy::image::ImageSampler::Descriptor(s) if s.mag_filter == bevy::image::ImageFilterMode::Nearest)
    );
    assert!(
        world
            .resource::<field_ui::MenuOverlay>()
            .images()
            .any(|id| id == &gel)
    );
    assert!(
        original != translated.data,
        "title texture is still English"
    );
    let menu = session.menu().unwrap();
    assert_eq!(menu.ui.get("menu::main_state::selected", 0), 3);
    let resources = menu.resources.as_ref().unwrap();
    let active = resources.files.library().unwrap();
    assert_eq!(active.language(), "french");
    assert_eq!(active.audio_language(), "japanese");
    let title = world.resource::<session_screen::Title>();
    assert_eq!(
        title
            .events
            .as_ref()
            .unwrap()
            .resources()
            .library
            .as_ref()
            .unwrap()
            .language(),
        "french"
    );
    assert!(Arc::ptr_eq(&resources.session, session.data()));
    assert!(Arc::ptr_eq(
        &resources.session,
        &world.resource::<loading::Resident>().save_data(&root)?
    ));
    let reverse = prepare(world, active.clone(), "english".into(), "english".into())?;
    apply(world, crate::test_support::await_preparation(&reverse)?)?;
    assert_eq!(button(&mut app).0, english_button);
    let world = app.world_mut();
    let art = world.resource::<field_ui::Artwork>();
    assert_eq!(art.input_sprite("button"), original_button);
    assert_eq!(art.item_sprite("items/apple-gel")?, original_gel);
    assert_eq!(binding(world)[0], caption.id());
    assert!(
        world
            .resource::<field_ui::MenuOverlay>()
            .images()
            .all(|id| id != &gel)
    );
    Ok(())
}
