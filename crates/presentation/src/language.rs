//! Apply text and audio preferences when Options closes. Scripts and live scene
//! state stay in place while a fresh library supplies messages, catalogues and media.
use crate::model_asset::{self, Model};
use crate::prelude::*;
use crate::{
    RunOptions, audio, config::Preferences, field_audio, field_weapons, loading, new_game, saves,
    session_screen,
};
use anyhow::{Context as ContextExt, Result};
use bevy::{
    image::{CompressedImageFormatSupport, CompressedImageFormats},
    prelude::*,
};
use resonance_content::{
    library::Snapshot, menu_data::CustomizeSettings, preparation::ASSET_LIMIT, prepared::Files,
    sound, startup,
};

#[derive(Resource, Deref)]
pub(super) struct Pending {
    #[deref]
    task: loading::Task<Prepared>,
    prepared: Option<Prepared>,
}

impl Pending {
    fn new(task: loading::Task<Prepared>) -> Self {
        Self {
            task,
            prepared: None,
        }
    }

    fn poll(&mut self, world: &World) -> Result<Option<Prepared>> {
        if self.prepared.is_none() {
            self.prepared = self.task.result().transpose()?;
        }
        if let Some(prepared) = &self.prepared
            && let Some(server) = world.get_resource::<AssetServer>()
            && !prepared.replacements.ready(server)?
        {
            return Ok(None);
        }
        Ok(self.prepared.take())
    }
}

#[derive(Default)]
struct Replacements {
    images: Vec<(Handle<Image>, Image)>,
    models: Vec<(Handle<Model>, Handle<Model>)>,
}

impl Replacements {
    fn ready(&self, server: &AssetServer) -> Result<bool> {
        for (_, next) in &self.models {
            if !model_asset::asset_ready(server, next.id().untyped())? {
                return Ok(false);
            }
        }
        // A late completion at a live handle would publish the previous language
        // over the replacement, even for an image we already decoded ourselves.
        let images = self.images.iter().map(|(live, _)| live.id().untyped());
        let models = self.models.iter().map(|(live, _)| live.id().untyped());
        Ok(!images
            .chain(models)
            .any(|id| server.load_state(id).is_loading()))
    }
}

pub(super) struct Prepared {
    library: Library,
    replacements: Replacements,
    equipment: field_weapons::Language,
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
    World(crate::overworld::Package),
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
    let result = if world.contains_resource::<Pending>() {
        current = library.clone();
        let Some(result) = world
            .resource_scope(|world, mut pending: Mut<Pending>| pending.poll(world))
            .transpose()
        else {
            return;
        };
        world.remove_resource::<Pending>();
        // Live devices keep sampling while the field and world clocks are
        // stopped. Discard taps from the loading screen, preserving holds.
        if !world.contains_resource::<saves::ScenarioInput>()
            && let Some(mut controls) = world.get_resource_mut::<crate::input::Controls>()
        {
            controls.clear_actions();
            controls.consume_travel();
        }
        result.and_then(|data| {
            let next = data.library.clone();
            apply(world, data)?;
            if let Err(error) = world.resource_mut::<Preferences>().accept_languages(&next) {
                saves::report(
                    world,
                    Err(error.context("Language applied, but config.toml could not be saved")),
                );
            }
            Ok(())
        })
    } else {
        let Some((text, audio)) = requested_change(library, &preferences.settings) else {
            return;
        };
        if busy(world) {
            return;
        }
        current = library.clone();
        prepare(world, library.clone(), text.to_owned(), audio.to_owned())
            .map(|task| world.insert_resource(Pending::new(task)))
    };
    if let Err(error) = result {
        // An unavailable translation should not break the next launch or
        // trigger another preparation on every frame.
        world
            .resource_mut::<Preferences>()
            .reject_languages(&current);
        if let Some(mut session) = world.get_resource_mut::<new_game::Session>() {
            if let Some(party) = &mut session.events.world.party {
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
        || !loading::startup::ready(world)
    {
        return true;
    }
    let Some(session) = world.get_resource::<new_game::Session>() else {
        return world
            .get_resource::<crate::Events>()
            .is_some_and(|events| events.0.authored_task_active());
    };
    let events = &session.events;
    let active = match &session.scene {
        new_game::Scene::Field(field) => {
            field.session.authored_event_pending()
                || field.session.active_skit.is_some()
                || field.session.service.is_some()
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
        snapshot.check()?;
        if !replaced.contains(name) {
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
        snapshot.check()?;
        if !replaced.contains(path) {
            snapshot.read(path, ASSET_LIMIT)?;
        }
    }
    if resonance_content::credits::Manifest::captured(files) {
        resonance_content::credits::document::capture(&mut snapshot)?;
    }
    let audio = capture_audio(&mut snapshot)?;
    let files = Files::from_snapshot(snapshot)?;
    Ok((Arc::new(files), audio))
}

/// Decode path-bound assets from the same capture as the active and retained
/// scenes. An edit during preparation cannot give the renderer a second version.
fn replacements(
    server: Option<&AssetServer>,
    resident: &loading::Resident,
    mut snapshot: Snapshot,
    changed_media: &BTreeSet<String>,
    formats: CompressedImageFormats,
) -> Result<Replacements> {
    let Some(server) = server else {
        return Ok(default());
    };
    let mut replacements = Replacements::default();
    let mut models = Vec::new();
    for path in changed_media {
        let address = crate::texture::model_path(path);
        if let Some(handle) = server.get_handle::<Image>(&address) {
            let bytes = snapshot.read(path, ASSET_LIMIT)?;
            let replacement = crate::texture::decode(path, &default(), formats, bytes.to_vec())?;
            replacements.images.push((handle, replacement));
        }
        if let Some(handle) = server.get_handle::<Model>(address) {
            snapshot.read(path, ASSET_LIMIT)?;
            models.push((handle, path));
        }
    }
    if !models.is_empty() {
        // A load under the live path would reuse its old GLB and primitive handles.
        let (tasks, path) = resident.preview(Arc::new(Files::from_snapshot(snapshot)?));
        let loader = model_asset::Loader::new(server, tasks).paths(&path);
        replacements.models = models
            .into_iter()
            .map(|(live, name)| (live, loader.asset(name)))
            .collect();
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
    for path in manifest.iter().flat_map(startup::Artwork::images) {
        let handle = match server.get_handle::<Image>(path.to_owned()) {
            Some(handle) if server.is_loaded(handle.id()) => handle,
            _ => server.add(crate::texture::decode(
                path,
                &default(),
                formats,
                snapshot.read(path, ASSET_LIMIT)?.to_vec(),
            )?),
        };
        images.push(handle);
    }
    Ok(crate::Art::new(&manifest, images))
}

fn prepare(
    world: &World,
    previous: Library,
    text: String,
    audio: String,
) -> Result<loading::Task<Prepared>> {
    let options = world.resource::<RunOptions>();
    let root = options.assets.clone();
    let mods = options.mods.clone();
    let reader = world
        .resource::<loading::Resident>()
        .clone_without_library();
    let diagnostics = reader.diagnostics.clone();
    let formats = world
        .get_resource::<CompressedImageFormatSupport>()
        .map_or(CompressedImageFormats::NONE, |supported| supported.0);
    let title = world.resource::<session_screen::Title>();
    let has_title_audio = title.audio.is_some();
    let title = title.files.clone().context("missing title content")?;
    let server = world.get_resource::<AssetServer>().cloned();
    let title_detached = world
        .get_resource::<crate::Art>()
        .map(|art| art.images.iter().any(|image| image.path().is_none()));
    let resident = world.get_resource::<crate::field_ui::Resident>().cloned();
    let equipment = field_weapons::Language::inputs(world);
    let mut field = None;
    let mut overworld = None;
    if let Some(session) = world.get_resource::<new_game::Session>() {
        let bank = session.audio_assets();
        match &session.scene {
            new_game::Scene::Field(scene) => {
                field = Some((scene.package.clone(), bank.clone()));
            }
            new_game::Scene::World(scene, _) => {
                overworld = Some(crate::overworld::Selection::active(
                    scene,
                    bank.selection(),
                )?);
            }
        }
    }
    loading::Task::spawn("language settings", move |cancelled| {
        let library = Library::open_paths_with_languages(&root, &mods, &text, &audio)?;
        (library.language() == text)
            .require_with(|| format!("text language {text} is unavailable"))?;
        (library.audio_language() == audio)
            .require_with(|| format!("audio language {audio} is unavailable"))?;
        previous
            .document_paths()
            .eq(library.document_paths())
            .require("the installed content changed, restart to load the new catalogues")?;
        let changed_media = library.changed_localized_media(&previous);
        let (common, mut audio) =
            loading::startup::Common::capture(library.clone(), diagnostics.clone(), cancelled)?;
        // Share first reads while each scene keeps just its own dependencies.
        let capture = library
            .prepare(diagnostics, cancelled)
            .with_common(&common.menu.files)?
            .concurrent();
        let mut title_art = None;
        let title = recapture(capture.view(), &title, |snapshot| {
            let (definition, _) = startup::capture(snapshot, false)?;
            let audio = has_title_audio
                .then(|| audio::PlaybackAssets::capture(snapshot, &definition))
                .transpose()?;
            if let (Some(server), Some(detached)) = (&server, title_detached)
                && (previous
                    .document::<startup::Definition>(startup::PATH)?
                    .artwork
                    != definition.artwork
                    || detached
                        && definition
                            .artwork
                            .iter()
                            .flat_map(startup::Artwork::images)
                            .any(|path| changed_media.contains(path)))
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
        let title_menus = common.menu.scripts_for(&title.0)?;
        let mut overlays = Vec::new();
        let scene = if let Some((package, previous)) = field {
            let files = &package.menu().files;
            let (files, bank) = recapture(capture.view(), files, |snapshot| {
                overlays = crate::field_ui::OverlayChange::capture(
                    &package.assets.overlays,
                    files,
                    snapshot,
                    formats,
                )?;
                let definition = snapshot.capture_resource(&package.assets.key)?;
                let mut bank = audio.capture_named(&definition.audio, snapshot)?;
                audio.augment(&mut bank, previous.selection(), snapshot)?;
                Ok(bank)
            })?;
            Scene::Field(files, bank)
        } else if let Some(selection) = overworld {
            Scene::World(selection.from_snapshot(capture.view(), Some(&common), &mut audio)?)
        } else {
            Scene::Title
        };
        let equipment =
            field_weapons::Language::changed(equipment, &previous, capture.view(), &changed_media)?;
        let replacements = replacements(
            server.as_ref(),
            &reader,
            capture.finish()?,
            &changed_media,
            formats,
        )?;
        let ui = crate::field_ui::Language::prepare(
            &previous,
            &library,
            &changed_media,
            &common.menu.files,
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
            equipment,
            common,
            audio,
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
    let mut models = Vec::new();
    for (live, next) in prepared.replacements.models {
        let model = world
            .resource_mut::<Assets<Model>>()
            .remove(next.id())
            .context("missing replacement model")?;
        models.push((live, model));
    }
    let library = prepared.library;
    let scene = prepared.scene;
    let (title, title_audio) = prepared.title;
    let title_menus = prepared.title_menus;
    let common = prepared.common;
    (matches!(scene, Scene::Title) != world.contains_resource::<new_game::Session>())
        .require("scene changed during language switch")?;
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
            content: library.clone().into(),
            ..events.resources().as_ref().clone()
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
            (new_game::Scene::World(scene, audio), Scene::World(updated)) => {
                scene.change_language(updated.world)?;
                *audio = updated.audio.clone();
                updated.audio
            }
            _ => anyhow::bail!("scene changed during language switch"),
        };
        bank.install_voice_clocks(&mut session.events.world);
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
    if let Some(art) = prepared.title_art {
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
    prepared.equipment.install(world);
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
        prepared.audio,
        files,
    );
    // Redirected overlay images load from the newly installed field snapshot.
    crate::field_effects::change_language(world, &prepared.overlays);
    prepared.ui.install(world, &library, &prepared.overlays);
    // Bound instances keep their immutable layouts. New admissions at the
    // same logical name receive the newly decoded meshes and skin together.
    for (handle, replacement) in models {
        if let Some(mut model) = world.resource_mut::<Assets<Model>>().get_mut(&handle) {
            *model = replacement;
        }
    }
    for (handle, mut replacement) in prepared.replacements.images {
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
    use resonance_content::music;
    let root = crate::test_support::Overlay::base()?;
    root.write("_packed/song.flac", b"song")?;
    root.write("_packed/localized.flac", b"localized song")?;
    root.write("_packed/line.flac", b"dub")?;
    root.write(
        "audio.collection.jsonc",
        br#"{
            "music#song":{"source":"_packed/song.flac"},
            "effects#chime":{"source":"_packed/song.flac"},
            "localization/japanese/music#song":{"source":"_packed/localized.flac"},
            "takes#line":{"silence":{"frames":20,"sample_rate":32000,"channels":1}},
            "localization/japanese/takes#line":{"source":"_packed/line.flac"}
        }"#,
    )?;
    let english = root.library()?;
    let japanese = Library::open_with_languages(&root.path(), &[], "english", "japanese")?;
    let song = |snapshot: &mut Snapshot| music::capture(snapshot, "music#song");
    let capture = english.snapshot().concurrent();
    capture.view().read("effects#chime", ASSET_LIMIT)?;
    song(&mut capture.view())?;
    let common = Files::from_snapshot(capture.finish()?)?;
    let mut snapshot = english.snapshot().with_common(&common)?;
    assert!(snapshot.resolve("takes#line")?.silence().is_some());
    let files = Files::from_snapshot(snapshot)?;
    assert!(!files.contains_key("music#song"));
    let (dub, stream) = recapture(japanese.snapshot(), &files, song)?;
    assert_eq!(stream.len()?, b"localized song".len() as u64);
    assert_eq!(&*dub.read("effects#chime")?, b"song");
    assert_eq!(&*dub.read("takes#line")?, b"dub");
    assert!(!dub.contains_key("music#song"));
    let (original, _) = recapture(english.snapshot(), &dub, song)?;
    assert_eq!(&*original.read("effects#chime")?, b"song");
    assert!(original.resolve("takes#line")?.silence().is_some());
    assert!(!original.contains_key("takes#line"));
    assert!(!original.contains_key("music#song"));
    Ok(())
}

#[test]
#[ignore = "requires multilingual Steam content in RESONANCE_TEST_ASSETS"]
fn switch_language_preserves_active_field_and_menu() -> Result<()> {
    use crate::{field_ui, field_weapons::EquipmentCache, new_game::Session};
    use resonance_events::input::Button;
    use resonance_game::menu::{Menu, Page};
    let root = crate::test_support::installed_assets()?;
    let custom = crate::test_support::Overlay::new()?;
    // The village has no spoken lines. Borrow the first classroom line so
    // the same field and the same mixer can exercise both dubs.
    custom.write(
        "fields/iselia-0332/field.patch.jsonc",
        r#"{"audio":{"speech":["audio/sounds/speech/sce-001-009/line-0000"]}}"#,
    )?;
    use crate::test_support::{TestApp, observe};
    use bevy::image::{ImageFilterMode, ImageSampler};
    use resonance_formats::ktx2::encode_rgba8;
    // Two live surfaces start with identical bytes. Only one is localized.
    let small = encode_rgba8(2, 2, &[127; 16])?;
    let large = encode_rgba8(13, 17, &[69; 13 * 17 * 4])?;
    for name in ["fonts/dialogue/french.ktx2", "_packed/french.ktx2"] {
        custom.write(name, &small)?;
    }
    for name in [
        "gel.ktx2",
        "caption.ktx2",
        "highlight.ktx2",
        "_packed/sign.ktx2",
        "localization/french/ui/controls/input-prompts.ktx2",
    ] {
        custom.write(name, &large)?;
    }
    for (name, patch) in [
        (
            "fonts/dialogue/font",
            r#"{"/texture":"fonts/dialogue/french.ktx2","/width":2000,"/glyphs/0/rect/0":2}"#,
        ),
        (
            "items/apple-gel/item",
            r#"{"/icon/image":"gel.ktx2","/icon/size":[13,17],"/icon/rect":[1,3,12,14]}"#,
        ),
        (
            "ui/controls/input-prompts",
            r#"{"/size":[13,17],"/icons":{"button":[2,3,4,5]},"/pressed":{}}"#,
        ),
        (
            "overlays/fields/iselia-0332/local-01/overlay",
            r#"{"/2/images/0":"caption.ktx2","/2/sampler":{"mag_filter":"nearest"}}"#,
        ),
        (
            "ui/dialogue",
            r#"{"/textures/0/image":"gel.ktx2","/textures/1/image":"fonts/dialogue/french.ktx2","/cursor/image":"gel.ktx2"}"#,
        ),
        (
            "ui/title/title",
            r#"{"/artwork/2/top":245.0,"/artwork/2/selected_image":{"image":"highlight.ktx2","size":[13,17]}}"#,
        ),
    ] {
        custom.write(format!("localization/french/{name}.jsonc"), patch)?;
    }
    custom.write(
        "signs.collection.jsonc",
        r#"{
        "signs#north": {"source":"_packed/sign.ktx2"},
        "signs#south": {"source":"_packed/sign.ktx2"},
        "localization/french/signs#north": {"source":"_packed/french.ktx2"}
    }"#,
    )?;
    // A translated GLB can have the same logical path and a new skeleton.
    let mesh = "battle/party/fixture/meshes/body.glb";
    for (prefix, owner) in [("", "lloyd"), ("localization/french/", "colette")] {
        let path = root.join(format!("battle/party/{owner}/default/meshes/body.glb"));
        custom.write(format!("{prefix}{mesh}"), std::fs::read(path)?)?;
    }
    // A translated prop can keep the same slots and skeleton at a new position.
    let blade = "meshes/equipment/wooden-blade/meshes/part-0-layer-0.glb";
    let bytes = std::fs::read(root.join(blade))?;
    let mut translated = gltf::binary::Glb::from_slice(&bytes)?;
    let mut document: serde_json::Value = serde_json::from_slice(&translated.json)?;
    document["nodes"][4]["translation"][1] = 39.6242.into();
    translated.json = serde_json::to_vec(&document)?.into();
    custom.write(format!("localization/french/{blade}"), translated.to_vec()?)?;
    let mut options = crate::test_support::run_options(&root);
    options.mods.push(custom.path());
    let library = Library::open_paths(&root, &options.mods)?;
    library
        .languages()
        .iter()
        .any(|language| language.id == "french")
        .require("this test requires a multilingual Steam import")?;
    let title = crate::title_field::prepare(&library, false, Default::default())?;
    let mut app = App::new();
    loading::install(&mut app, Some(&library));
    crate::test_support::image_plugins(&mut app);
    model_asset::install(&mut app);
    app.init_asset::<Mesh>()
        .init_asset::<crate::TitleText>()
        .init_resource::<crate::scene::SampledImages>()
        .init_resource::<EquipmentCache>()
        .init_resource::<Preferences>();
    app.world_mut()
        .resource_mut::<Preferences>()
        .use_library_defaults(&library)?;
    app.read_resource::<loading::Resident>()
        .files
        .install(title.files.clone());
    let button = title
        .scene
        .art
        .iter()
        .find(|art| art.choice == Some(resonance_content::startup::Choice::NewGame))
        .unwrap();
    let selected = button.selected_image.as_ref().unwrap();
    let english_button = (button.top, [selected.width, selected.height]);
    let server = app.read_resource::<AssetServer>().clone();
    let handle = server.load::<Image>(button.image.path.clone());
    let mut signs = library.snapshot();
    let names = ["signs#north", "signs#south"];
    for name in names {
        signs.read(name, ASSET_LIMIT)?;
    }
    signs.read(mesh, ASSET_LIMIT)?;
    let signs = Files::from_snapshot(signs)?;
    let _scope = app
        .read_resource::<loading::Resident>()
        .scope(Arc::new(signs));
    let actor = server.load::<Model>(mesh);
    let [north, south] = names.map(|name| server.load::<Image>(crate::texture::model_path(name)));
    let mut sign_update = Replacements::default();
    sign_update.images.push((north.clone(), Image::default()));
    assert!(!sign_update.ready(&server)?);
    app.wait(
        30,
        "title button, signs or actor did not load",
        |app| {
            [&handle, &north, &south]
                .iter()
                .all(|&h| app.read_resource::<Assets<Image>>().contains(h))
                && app.read_resource::<Assets<Model>>().contains(&actor)
        },
        App::update,
    );
    let english = app.asset(&actor).layout();
    assert!(sign_update.ready(&server)?);
    assert_eq!(english.bones.len(), 68);
    assert_eq!(app.asset(&north).width(), 13);
    let original = app.asset(&handle).data.clone();
    let world = app.world_mut();
    world.insert_resource(options);
    world.insert_resource(crate::Art::new(&title.scene.art, vec![]));
    world.insert_resource(title.scene);
    world.insert_resource(session_screen::Title {
        files: Some(title.files),
        menu_scripts: title.menu_scripts,
        events: Some(title.events),
        audio: Some(title.audio),
    });
    let data = resonance_content::session::SessionData::prepare(&library, &default())?;
    let mut saved = crate::test_support::field_checkpoint(&data)?;
    let settings = &mut saved.progress.party.settings.preferences;
    settings.text_language = "french".into();
    settings.audio_language = "japanese".into();
    settings.volumes.music = 0;
    settings.volumes.effects = 0;
    let mut session = Session::start(&library, Some(&saved))?;
    let mut playback =
        field_audio::validation::Playback::new(session.audio_assets().clone(), session.field_mut());
    world.insert_resource(playback.control());
    let mut spoken_line = |world: &mut World| -> Result<_> {
        let line = symphonia_constants::VoiceArchiveReference::EventScenes001Through009.raw();
        world
            .resource_mut::<Session>()
            .events
            .world
            .audio_commands
            .push(resonance_events::AudioCommand::voice(line));
        assert!(field_audio::prepare_handoff(world)?);
        let pcm = (0..resonance_audio::SOURCE_RATE / 2)
            .map(|_| playback.next_output_frame().context("voice mixer stopped"))
            .collect::<Result<Vec<_>>>()?;
        assert!(pcm.iter().flatten().any(|sample| sample.abs() > 0.01));
        Ok(pcm)
    };
    let files = session.files();
    world
        .resource::<loading::Resident>()
        .files
        .install(files.clone());
    let resident = field_ui::Resident::default();
    let mut effects = Assets::default();
    world.insert_resource(crate::field_effects::Artwork::load(
        session.field_package(),
        &crate::model_asset::Loader::new(&server, Default::default()),
        &mut effects,
        None,
    )?);
    world.insert_resource(effects);
    let artwork = field_ui::Artwork::load_with(
        session.field_assets(),
        &server,
        &mut world.resource_mut::<Assets<Image>>(),
        CompressedImageFormats::NONE,
        &files,
        &resident,
    )?;
    let original_gel = artwork.item_sprite("items/apple-gel")?;
    let original_button = artwork.input_sprite("button");
    let image = |path: &'static str| server.get_handle::<Image>(path).unwrap();
    let original_cursor = artwork.cursor_surface().native().0;
    assert_eq!(original_cursor[0], image("ui/cursors/gold-blade.ktx2").id());
    let caption = image("overlays/fields/iselia-0332/local-01/texture-2.ktx2");
    let caption_slot = artwork
        .prepared_layers()
        .position(|(material, _)| material.native().0[0] == caption.id())
        .context("caption was not bound")?;
    let caption_images = |art: &field_ui::Artwork| {
        art.prepared_layers()
            .nth(caption_slot)
            .unwrap()
            .0
            .native()
            .0
    };
    let title_menu = field_ui::MenuOverlay::load_with(
        |path| Ok(files.read(path)?.to_vec()),
        &library,
        &server,
        files.diagnostics(),
        &resident,
    )?;
    world.insert_resource(artwork);
    world.insert_resource(title_menu);
    world.insert_resource(resident);
    let mut menu = Menu::new(
        Page::Main,
        Some(resonance_game::Checkpoint::Field(saved)),
        true,
    );
    menu.ui.set("menu::main_state::selected", 3);
    session.field_mut().menu = Some(menu);
    let previous = session.events.program().clone();
    let tick = session.events.world.tick;
    let progress = serde_json::to_value(session.events.save_progress()?)?;
    let service = session.events.field_scripts()?.memory_tutorial.clone();
    let owner = service.start(&mut session.events, &[])?;
    world.insert_resource(session);
    let english_voice = spoken_line(world)?;
    crate::config::update(world);
    update(world);
    assert!(!world.contains_resource::<Pending>());
    world
        .resource_mut::<Session>()
        .events
        .cancel_authored(owner)?;
    let height = |data: &model_asset::Data| data.nodes[data.bones[4]].transform.translation.y;
    let original_blade = EquipmentCache::instantiate_blade(&mut app)?;
    let blade_handle = server.get_handle::<Model>(blade).context("missing blade")?;
    let world = app.world_mut();
    update(world);
    assert!(world.contains_resource::<Pending>());
    // Both input buffers update on render frames while simulation is suspended.
    world.init_resource::<ButtonInput<KeyCode>>();
    world.init_resource::<crate::input::Controls>();
    let sample = |world: &mut World, pressed: bool| {
        let mut keys = world.resource_mut::<ButtonInput<KeyCode>>();
        if pressed {
            keys.press(KeyCode::Space);
        } else {
            keys.release(KeyCode::Space);
        }
        world.run_once(crate::input::gather);
        world.resource_mut::<ButtonInput<KeyCode>>().clear();
    };
    world
        .resource_mut::<ButtonInput<KeyCode>>()
        .press(KeyCode::ArrowRight);
    sample(world, true);
    sample(world, false);
    let buffered = world.resource::<crate::input::Controls>().field;
    assert!(buffered.pressed(Button::Accept));
    let finish = |app: &mut App| {
        app.wait(
            180,
            "language change timed out",
            |app| !app.world().contains_resource::<Pending>(),
            |app| {
                app.update();
                app.run_once(field_weapons::prepare);
                update(app.world_mut());
            },
        );
    };
    finish(&mut app);
    assert!(english_voice != spoken_line(app.world_mut())?);
    let french = app.asset(&actor).layout();
    let selected = app.asset(&blade_handle).layout();
    assert_ne!(height(&original_blade), height(&selected));
    assert_eq!(height(&selected), 39.6242);
    assert!(Arc::ptr_eq(
        &EquipmentCache::instantiate_blade(&mut app)?,
        &selected
    ));
    observe!(english.bones.len() => 68, french.bones.len() => 70);
    let world = app.world_mut();
    let confirm = |world: &mut World| {
        let field = world.resource_mut::<crate::input::Controls>().consume();
        let map = world
            .resource_mut::<crate::input::Controls>()
            .consume_travel();
        observe!(field.direction => [1., 0.], map.travel.stick => field.direction);
        (field.pressed(Button::Accept), map.confirm)
    };
    assert_eq!(confirm(world), (false, false));
    sample(world, true);
    assert_eq!(confirm(world), (true, true));
    let button = |app: &mut App| {
        app.update();
        let world = app.world_mut();
        let mut quads = world.query::<(&crate::TitleQuad, &Visibility)>();
        let art = world.resource::<crate::Art>();
        let (quad, visibility) = quads
            .iter(world)
            .find(|(quad, _)| art.slots[quad.0].row == 0)
            .unwrap();
        assert_eq!(*visibility, Visibility::Hidden);
        let slot = art.slots[quad.0];
        assert_ne!(slot.images[0], slot.images[1]);
        let image = &art.images[slot.images[1] as usize];
        (
            (slot.top, slot.sizes[1].map(|size| size as u32)),
            world.asset(image).size(),
        )
    };
    assert_eq!(button(&mut app), ((245., [13, 17]), UVec2::new(13, 17)));
    let world = app.world_mut();
    let session = world.resource::<Session>();
    let events = &session.events;
    observe! {
        tick => events.world.tick,
        progress => serde_json::to_value(events.save_progress()?)?,
        previous.same_scenario(events.program()),
        previous.messages() != events.program().messages(),
        !Arc::ptr_eq(service.program(), events.field_scripts()?.memory_tutorial.program()),
        Arc::ptr_eq(events.resources(), session.field_package().resources()),
    }
    let images = world.resource::<Assets<Image>>();
    let art = world.resource::<field_ui::Artwork>();
    let (rect, gel) = art.item_sprite("items/apple-gel")?;
    let [pointer, _, frame, shading] = art.cursor_surface().native().0;
    let [source, sampling, ..] = caption_images(art);
    let menu_images = world.resource::<field_ui::MenuOverlay>();
    let filter = |id: AssetId<Image>, mode| {
        matches!(&images.get(id).unwrap().sampler,
        ImageSampler::Descriptor(s) if s.mag_filter==mode)
    };
    observe! {
        images.get(&north).unwrap().width() => 2,
        images.get(&south).unwrap().width() => 13,
        art.input_sprite("button") => ([2,3,4,5],[13,17]),
        art.font().width => 2000, art.font().glyphs[&' '].rect[0] => 2,
        images.get(art.font_image()).unwrap().width() => 2,
        images.get(pointer).unwrap().width() => 13,
        images.get(frame).unwrap().width() => 13,
        images.get(shading).unwrap().width() => 2,
        filter(frame,ImageFilterMode::Linear),
        menu_images.images().any(|id| id.id()==pointer),
        menu_images.images().any(|id| id==art.font_image()),
        rect => [1,3,12,14], images.get(&gel).unwrap().size() => UVec2::new(13,17),
        session.files().contains_key("caption.ktx2"),source => image("caption.ktx2").id(),
        filter(sampling,ImageFilterMode::Nearest),
        menu_images.images().any(|id|id==&gel),
    }
    let title_surfaces = world.resource::<Assets<crate::materials::TitleSurface>>();
    assert!(title_surfaces.iter().any(|(_, surface)| {
        surface
            .color
            .as_ref()
            .is_some_and(|handle| handle.id() == source)
    }));
    assert!(
        original != images.get(&handle).unwrap().data,
        "title texture is still English"
    );
    let menu = session.menu().unwrap();
    let resources = menu.resources.as_ref().unwrap();
    let active = resources.files.library().unwrap();
    let title = world
        .resource::<session_screen::Title>()
        .events
        .as_ref()
        .unwrap()
        .resources();
    let save_data = world.resource::<loading::Resident>().save_data(&root)?;
    observe! {
        menu.ui.get("menu::main_state::selected",0) => 3,
        active.language() => "french", active.audio_language() => "japanese",
        title.namespace().unwrap().language() => "french",
        Arc::ptr_eq(&resources.session,session.data()),
        Arc::ptr_eq(&resources.session,&save_data),
    }
    // Start a real capture in the outgoing library. It must neither publish
    // while replacements are being prepared nor survive the switch.
    let active = active.clone();
    world.insert_resource(EquipmentCache::default());
    world.run_once(field_weapons::prepare);
    assert!(!world.resource::<EquipmentCache>().is_empty());
    let reverse = prepare(world, active, "english".into(), "english".into())?;
    world.insert_resource(Pending::new(reverse));
    finish(&mut app);
    assert!(english_voice == spoken_line(app.world_mut())?);
    assert!(app.read_resource::<EquipmentCache>().is_empty());
    let restored = EquipmentCache::instantiate_blade(&mut app)?;
    assert_eq!(height(&restored), height(&original_blade));
    observe!(french.bones.len() => 70, app.asset(&actor).layout().bones.len() => 68);
    assert_eq!(button(&mut app).0, english_button);
    let world = app.world_mut();
    let art = world.resource::<field_ui::Artwork>();
    assert_eq!(art.input_sprite("button"), original_button);
    assert_eq!(art.item_sprite("items/apple-gel")?, original_gel);
    let menu_images = world.resource::<field_ui::MenuOverlay>();
    observe!(
        caption_images(art)[0] => caption.id(),
        menu_images.images().all(|id| id != &gel),
    );
    Ok(())
}
