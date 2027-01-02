//! Small end-to-end checks for an installed source or an already cooked library.
//! Source conversion uses private temporary output; cooked-library checks are read-only.
use super::*;
use crate::prelude::read_table;
use resonance_content::battle_action::Command as Op;
use resonance_content::{Required, cooking::Recipe, items::Entry as Item, movie};
use resonance_content::{
    library::Library,
    resources::{Catalogue, Key, NativeBindings, Resource},
};
use resonance_content::{matching_values, observe};
use resonance_formats::{gpu, texture};
use std::{
    collections::{BTreeMap, BTreeSet},
    path::PathBuf,
    sync::OnceLock,
};

/// An independently damaged copy for each operand. Native value types
/// specify width and endianness just as they do in the valid fixture.
macro_rules! rejects_native {
    ($input:expr, $reader:expr $(, $prefixes:expr)?; $($at:expr => $value:expr),+ $(,)?) => {{
        let bytes = &$input[..];
        let read = $reader;
        $(for end in $prefixes {
            assert!(read(&bytes[..end]).is_err(), "accepted truncated input at {end}");
        })?
        $({
            let (at, value) = ($at, $value);
            let mut bad = bytes.to_vec();
            $crate::battle_fixtures::native_row!(mut bad; at => value);
            assert!(read(&bad).is_err(), "accepted {value:?} at offset {at}");
        })+
    }};
}
pub(crate) use rejects_native;

fn reference_root() -> Result<PathBuf> {
    Ok(std::env::var_os("RESONANCE_TEST_LIBRARY")
        .context("set RESONANCE_TEST_LIBRARY")?
        .into())
}

fn crop(image: &image::RgbaImage, [x, y, w, h]: [u32; 4]) -> image::RgbaImage {
    image::imageops::crop_imm(image, x, y, w, h).to_image()
}

/// Atlas rectangles are in logical menu units, including those for fonts.
fn packed(atlas: &image::RgbaImage, rect: [u32; 4]) -> image::RgbaImage {
    crop(atlas, rect.map(|n| n * 2))
}

fn doubled(image: &image::RgbaImage) -> image::RgbaImage {
    image::imageops::resize(
        image,
        image.width() * 2,
        image.height() * 2,
        image::imageops::FilterType::Nearest,
    )
}

// Partial cooks can check their own published records before unrelated media
// and battle references are available for complete Library admission.
fn catalogue<T: Resource>(root: &Path, path: &str) -> Result<Catalogue<T>> {
    let bindings: NativeBindings<T> = root.load(path)?;
    let entries: BTreeMap<_, _> = read_table(bindings.iter(), |(_, key)| {
        Ok((key.clone(), root.entry(key)?))
    })?;
    Catalogue::new(entries)
}

// Share the immutable executable and archive index. Each test cooks into its own directory.
pub(crate) fn english_source() -> Result<&'static source::Source> {
    static SOURCE: source::Cached<source::Source> = OnceLock::new();
    source::cached(&SOURCE, || {
        let root = std::env::var_os("RESONANCE_TEST_STEAM").context("set RESONANCE_TEST_STEAM")?;
        source::Source::open(Path::new(&root))
    })
}

// Admit the read-only library once. Each consumer takes its own media snapshots.
pub(crate) fn cooked_library() -> Result<&'static Library> {
    static LIBRARY: source::Cached<Library> = OnceLock::new();
    source::cached(&LIBRARY, || {
        let root = reference_root()?;
        Library::open(&root, &[])
            .with_context(|| format!("open cooked test library {}", root.display()))
    })
}

#[test]
#[ignore = "requires RESONANCE_TEST_STEAM pointing to an installed Steam copy"]
fn installed_ui_preserves_menu_and_font_texels_at_authored_size() -> Result<()> {
    use resonance_content::font::DialogueArt;
    use resonance_content::menu::{MenuArt, Sprite, casino};

    fn encode(pixels: &image::RgbaImage) -> Result<Vec<u8>> {
        gpu::encode_rgba8(pixels.width(), pixels.height(), pixels.as_raw())
    }
    let source = english_source()?;
    let output = tempfile::tempdir()?;
    let root = output.path();
    let job = source.stage(root);
    dialogue::cook(job)?;
    let dialogue: DialogueArt = root.load(DialogueArt::PATH)?;
    observe!(dialogue.selection.row_offsets => [0, 5, 9, 12, 14, 12, 9, 5, 0]);

    let atlas = menu_art::sprites(source)?;
    items::cook(job, &atlas)?;
    cooking::cook(job, &atlas)?;
    // The empty inventory slot has artwork but no item document.
    let empty_slot = atlas.icon(Sprite::ItemImages, 0)?;
    // Compare source pixels before lossy BC7 encoding and then check the published bytes.
    let expected = encode(&atlas.pixels)?;
    let pixels = atlas.pixels.clone();
    menu_art::cook(job, atlas)?;
    let menu: MenuArt = root.load("ui/menu.jsonc")?;
    let ornate = &menu.windows[&1];
    let blade = menu.texture(ornate.cursor.context("missing ornate blade")?)?;
    let texture = menu.texture(MenuArt::ATLAS_TEXTURE)?;
    let blade_image = ui_images::read(source, "MENUSTYLE1TEX_PIC013.TOTEXB_D")?;
    let published = |path: &str| output::read(&root.join(path));
    observe!("menu textures";
        blade.size => [32, 32];
        ornate.cursor_trail_alpha => 128;
        ornate.right_flourish_inset => [25, 37];
        menu.windows[&2].right_flourish_inset => [23, 36];
        published(&blade.path)? == encode(&blade_image)?, "ornate cursor differs from source blade";
        published(&texture.path)? == expected, "menu atlas differs from packed texels";
        menu.sprites.item_category_size => Some([24, 24]);
    );
    for (group, index, size) in [
        (Sprite::Blackjack, casino::COLETTE, [198, 256]),
        (Sprite::Slots, casino::CABINET, [1024, 512]),
        (
            Sprite::CasinoPortraits,
            casino::portrait(0, 0, 1),
            [200, 248],
        ),
        (Sprite::CasinoLabels, casino::SPIN, [128, 128]),
    ] {
        let ([_, _, width, height], slot) = menu.sprite_with_texture(group, index)?.unwrap();
        assert_eq!([width, height], size);
        assert_ne!(slot, MenuArt::ATLAS_TEXTURE);
        assert!(root.join(&menu.texture(slot)?.path).is_file());
    }
    let matches = |rect: [u32; 4], image: &image::RgbaImage, name: &str| -> Result<()> {
        observe!(name;
            (rect[2] * 2, rect[3] * 2) => image.dimensions();
            packed(&pixels, rect) == *image, "packed texels differ";
        );
        Ok(())
    };
    let recipes: NativeBindings<Recipe> = root.load("bindings/recipes.jsonc")?;
    for (role, bank) in [
        (Sprite::Portraits, "FACETEX.PAC"),
        (Sprite::Items, "ITEMKINDICONTEX.PAC"),
        (Sprite::Recipes, "COOKTEX.PAC"),
    ] {
        let package = source.package(bank)?;
        for index in 0..package.len() {
            let name = package.name(index, "missing sprite")?;
            let rect = if role == Sprite::Recipes {
                let recipe = root.entry(recipes.target(index as u32)?)?;
                let icon = recipe.icon.context("missing recipe icon")?;
                assert_eq!(icon.image, texture.path);
                icon.rect
            } else {
                menu.sprite(role, index)?
            };
            matches(rect, &ui_images::read(source, name)?, name)?;
        }
    }
    let items: NativeBindings<Item> = root.load("bindings/items.jsonc")?;
    let read = |i| ui_images::read(source, &format!("MN_ITEMTEXDAT_PIC{i:03}_PIC000.TOTEXB_D"));
    matches(empty_slot.rect, &read(0)?, "empty inventory slot")?;
    for (index, key) in items.iter() {
        let item = root.entry(key)?;
        let Some(resonance_content::items::ItemIcon::Image(icon)) = item.icon else {
            anyhow::bail!("missing imported item image for {key}");
        };
        assert_eq!(icon.image, texture.path);
        let mut source_image = read(index)?;
        if let Some(overlay) = match index {
            158 => Some(544),
            154 => Some(236),
            _ => None,
        } {
            image::imageops::overlay(&mut source_image, &read(overlay)?, 0, 0);
        }
        matches(icon.rect, &source_image, key.as_str())?;
    }

    dialogue_font::cook(job)?;
    let font: resonance_content::font::BitmapFont = root.load(dialogue_font::PATH)?;
    let (_, atlas) = dialogue_font::atlas(source)?;
    let texture = crate::output::read(&root.join(&font.texture))?;
    observe!(
        gpu::is_native_compressed(&texture)?,
        texture::dimensions(&texture)? => [atlas.width(), atlas.height()],
    );
    let latin = ui_images::read(source, "PAL_FONTB0.TOTEXB_D")?;
    for (character, slot) in [('é', u32::from(b'\xe9') + 160), ('‘', 37), ('’', 38)] {
        let rect @ [_, _, w, h] = font.glyphs[&character].rect;
        observe!(
            [w, h] => [24, 24],
            packed(&atlas, rect) => crop(&latin, [slot % 16 * 48, slot / 16 * 48, 48, 48]),
        );
    }
    assert_eq!(font.glyphs[&'’'].advance, font.glyphs[&'\''].advance);
    let kanji = ui_images::read(source, "FONTDATA_PIC019.TOTEXB_D")?;
    let [x, y, _, _] = font.glyphs[&'佇'].rect;
    observe!(packed(&atlas, [x, y, 24, 24]) => doubled(&crop(&kanji, [0, 9 * 24, 24, 24])));
    Ok(())
}

#[test]
#[ignore = "requires RESONANCE_TEST_LIBRARY pointing to the cooked Steam library"]
fn cooked_vinheim_teleporter_preserves_transparent_effects() -> Result<()> {
    use resonance_content::field::document::{Definition, Model, Scene};

    let library = cooked_library()?;
    for (field, part, mesh) in [(130, 1, 24), (135, 2, 0)] {
        let key = library.native_key::<Definition>(field)?;
        let scene = library.document::<Scene>(&library.catalogue()?.get(&key)?.scene)?;
        let material = &scene.parts[part].materials[mesh];
        observe!(key; material.color.is_some(); material.multiply.is_some(););
    }
    let key = crate::authoring::source_key::<Model>(symphonia_constants::FieldModelId::CyanRing)?;
    let ring = library.catalogue()?.get(&key)?;
    let [body] = ring.parts.as_slice() else {
        anyhow::bail!("the warp spiral should have one textured body");
    };
    let [surface] = body.materials.as_slice() else {
        anyhow::bail!("the warp spiral should have one surface");
    };
    assert!(surface.blend && surface.color.is_some() && body.outline_color.is_none());
    Ok(())
}

#[test]
#[ignore = "requires RESONANCE_TEST_LIBRARY with a complete Steam cook; read-only"]
fn cooked_fields_prepare_audio_movies_and_event_bindings() -> Result<()> {
    let library = cooked_library()?;
    for id in [1, 8, 37, 184, 332, 340, 374, 419, 519, 520, 521, 531, 535] {
        use resonance_content::field::document::{Definition, capture_scene};
        let mut snapshot = library.snapshot();
        let key = library.native_key::<Definition>(id)?;
        let (definition, field) =
            capture_scene(&mut snapshot, &key).with_context(|| format!("field {id}"))?;
        observe!(key; !field.actors.is_empty(); !definition.audio.is_empty(););
        definition.audio.resolve(&mut snapshot)?;
        for movie in &definition.movies {
            movie::capture(&mut snapshot, movie)?;
        }
        if id == 419 {
            // The Katz replay menu includes both openings and every story movie.
            for selector in (0..=13).filter(|&id| id != 9) {
                let movie = library.native_key::<movie::Definition>(selector)?;
                assert!(definition.movies.contains(&movie), "missing {movie}");
            }
            for (story, replay) in [(1, 16), (8, 23)] {
                let movie = |id| {
                    let key = library.native_key::<movie::Definition>(id)?;
                    library.snapshot().capture_resource(&key)
                };
                let story = movie(story)?;
                let replay = movie(replay)?;
                observe!(story.file;
                    story.file => replay.file;
                    story.audio => replay.audio;
                    story.subtitles.is_some();
                    replay.subtitles.is_none();
                );
            }
        }
        if id == 37 {
            for suffix in ["000", "001", "002"] {
                let name = format!("DOOR_AUTO_PUSH_W175e{suffix}");
                assert!(
                    field.doors.iter().any(|door| !door.pull
                        && field.parts[0].bone_names[usize::from(door.bone)] == name),
                    "{name}"
                );
            }
        }
        if (519..=521).contains(&id) {
            // The importer rebuilds Ymir's missing geometry on the original rig.
            let water = field.water.as_ref().context("missing Ymir water")?;
            observe!(key;
                water.reflection_only_actors => [resonance_content::field::scenery_actor(12)];
                field.parts.iter().any(|part| part.resource == 12 && !part.bone_names.is_empty()
                    && !part.materials.is_empty()), "lost Ymir reflection";
            );
        }
        if id == 184 {
            let mut clips = field.parts.iter().flat_map(|part| &part.clips);
            observe!(key; clips.any(|clip| clip.animation_resource.is_some()),
                "Tower of Salvation lost its event-driven scenery motion";);
        }
    }
    Ok(())
}

#[test]
#[ignore = "requires RESONANCE_TEST_LIBRARY pointing to the cooked Steam library"]
fn cooked_gameplay_definitions_initialize_and_save_party() -> Result<()> {
    use resonance_content::{figurine::Figurine, monster::Monster};
    let library = cooked_library()?;
    let diagnostics = resonance_content::diagnostics::Diagnostics::new(true);
    let mut snapshot = library.prepare(diagnostics, &|| false);
    resonance_content::preparation::gameplay(&mut snapshot)?;
    let files = resonance_content::prepared::Files::from_snapshot(snapshot)?;
    let session = resonance_content::session::SessionData::load(&files)?;
    let monsters = session.catalogue::<Monster>()?;
    let figurines = session.catalogue::<Figurine>()?;
    observe!(monsters.len() => 257, figurines.len() => 297);
    let last_monster = library.native_key::<Monster>(256)?;
    let last_figurine = library.native_key::<Figurine>(296)?;
    assert!(library.native_key::<Monster>(257).is_err());
    assert!(library.native_key::<Figurine>(297).is_err());
    let menus = &session.rules;
    menus.validate_gameplay()?;
    menus.world_map.validate(&menus.items)?;
    let mut party = resonance_events::party::Party::new(&session, Default::default())?;
    party.monsters.entry(last_monster.clone()).or_default().seen = true;
    party.figurines.insert(last_figurine.clone());
    party.validate(&session)?;
    let saved = serde_json::to_vec(&party)?;
    let mut restored: resonance_events::party::Party = serde_json::from_slice(&saved)?;
    restored.validate(&session)?;
    assert!(restored.monsters[&last_monster].seen);
    assert!(restored.figurines.contains(&last_figurine));
    restored.monsters.get_mut(&last_monster).unwrap().variant =
        u8::try_from(monsters.get(&last_monster)?.statistics.len())?;
    assert!(restored.validate(&session).is_err());
    restored.monsters.remove(&last_monster);
    restored.figurines.insert(Key::new("figurines/missing")?);
    assert!(restored.validate(&session).is_err());
    // Execute the ordinary native services against the final catalogue entries.
    // Include record 256 so a byte-sized selector would leave the book incomplete.
    for (key, _) in monsters.iter() {
        party.monsters.entry(key.clone()).or_default().seen = true;
    }
    party.monsters.remove(&last_monster);
    party.figurines = figurines.iter().map(|(key, _)| key.clone()).collect();
    party.figurines.remove(&last_figurine);
    let (program, _) = script::definitions()?.compile(
        "fields/catalogue/scenario.sym",
        r#"script scenario;
        use std::fields;
        use std::monsters;
        use std::figurines;
        events { entry entry; }
        pub task entry() {
            memory::i32[0x100] = native::field_system(fields::FieldSystemCommand::CheckMonsterBook, 0);
            memory::i32[0x104] = native::configure_monster_knowledge(monsters::MonsterId::MithosTheHero, 63);
            memory::i32[0x108] = native::field_system(fields::FieldSystemCommand::CheckMonsterBook, 0);
            memory::i32[0x10C] = native::field_system(fields::FieldSystemCommand::CheckFigurineBook, 0);
            memory::i32[0x110] = native::configure_figurine(figurines::FigurineOperation::SetOwned, figurines::FigurineId::BushBaby);
            memory::i32[0x114] = native::field_system(fields::FieldSystemCommand::CheckFigurineBook, 0);
            end;
        }"#,
    )?;
    let resources = resonance_events::ResourceLibrary {
        content: std::sync::Arc::new(session).into(),
        ..Default::default()
    };
    let mut world = resonance_events::GameWorld::default();
    world.party = Some(party);
    let events = resonance_events::EventRuntime::with_state(
        program.into(),
        resources.into(),
        world,
        Default::default(),
    )?;
    let memory = events.memory();
    for (index, expected) in [0, 0, 1, 0, 0, 1].into_iter().enumerate() {
        observe!(memory.read(0x100 + index as u16 * 4, symphonia_script::Width::S32)? => expected);
    }
    Ok(())
}

#[test]
#[ignore = "requires RESONANCE_TEST_LIBRARY pointing to the cooked Steam library"]
fn cooked_audio_recordings_load_through_shared_players() -> Result<()> {
    let root = reference_root()?;
    check_audio(cooked_library()?, &root)
}

#[test]
#[ignore = "requires RESONANCE_TEST_STEAM and temporary space for both audio languages"]
fn steam_audio_languages_share_one_voice_catalogue() -> Result<()> {
    let source = english_source()?;
    let temp = tempfile::tempdir()?;
    let root = temp.path().join("audio-library");
    crate::publication::cook_library(source.root(), &root, |stage| {
        crate::descriptor::cook(stage)?;
        audio_fields::publish(
            stage,
            &cook_audio(source.stage(stage), &mut pass_logger(5))?,
        )
    })?;
    check_audio(&Library::open(&root, &[])?, &root)
}

fn check_audio(library: &Library, root: &Path) -> Result<()> {
    use resonance_audio::recording::Prepared;
    use resonance_content::{
        battle_voice::Sound,
        field_audio::{document, mix::Mix, speech},
        sound,
    };
    use symphonia_constants::BattleStream;

    // Multiple native selectors can name the same recording.
    fn recording_keys<T: Resource>(bindings: &NativeBindings<T>) -> BTreeSet<&Key<T>> {
        bindings.iter().map(|(_, key)| key).collect()
    }

    let mut snapshot = library.snapshot();
    let mix = Mix::read(&mut snapshot)?;
    mix.validate()?;
    let bindings = document::Bindings::capture(&mut snapshot)?;
    assert_eq!(bindings.music.iter().count(), 111);
    let mut looping = 0;
    for key in recording_keys(&bindings.music) {
        let path = &library.catalogue()?.get(key)?.file;
        let stream = resonance_content::music::capture(&mut snapshot, path)?;
        let recording = Prepared::from_source(stream)?;
        looping += usize::from(recording.repeat().is_some());
        let mut player = recording.start(32000)?;
        for _ in 0..320 {
            assert!(player.next_frame()?.is_some());
        }
    }
    assert!(looping > 0);
    let mappings = &bindings.voices;
    let speech_count = mappings.iter().count();
    assert!(speech_count > 10000);
    mappings.target(0)?;
    // Native row 179 is also the shared theft selector. Arch Wind's
    // recording is itself at the shared Sephie selector, row 1308.
    let Some(Sound::Stream(authored)) = battle_voices::sound(179)? else {
        anyhow::bail!("missing authored battle stream")
    };
    for (selector, row) in [
        (BattleStream::ColetteStealSuccess.raw(), 132),
        (authored, 179),
        (BattleStream::SephieSummon.raw(), 955),
        (BattleStream::ArchWindZelos.raw(), 1308),
    ] {
        let key = mappings.target(u32::from(selector))?;
        observe!(selector; key.as_str() => format!("audio/sounds/speech/btlstr/line-{row:04}"););
    }
    let japanese = Library::open_with_languages(root, &[], "english", "japanese")?;
    assert_eq!(japanese.audio_language(), "japanese");
    for library in [library, &japanese] {
        let sounds = library.catalogue::<sound::Definition>()?;
        for key in recording_keys(mappings) {
            let (source, _) = sounds.get(key)?.voice().context("expected a voice")?;
            // Each snapshot pins its opened streams. Release each voice after reading it.
            let mut voice = library.snapshot();
            match source.resolve(&mut voice)? {
                speech::Source::Wave(path) => {
                    let recording = Prepared::from_source(voice.open_stream(&path)?)?;
                    assert!(recording.frames() > 0);
                }
                speech::Source::Silence { silence, .. } => {
                    silence.validate_speech()?;
                }
            }
        }
    }
    let sounds = library.catalogue::<sound::Definition>()?;
    let count = bindings.sounds.iter().count();
    let mut cache = resonance_audio::package::SampleCache::default();
    let mut prepare = |key: &sound::Key| {
        let mut effect = library.snapshot();
        let mut read = |path: &str, limit| effect.read(path, limit);
        sounds
            .get(key)?
            .clone()
            .prepare_in(Some(mix.field_reverbs()), &mut read, &mut cache)
    };
    for key in recording_keys(&bindings.sounds) {
        prepare(key)?;
    }
    let cues = library.document::<resonance_content::startup::Cues>("audio/menu.jsonc")?;
    let mut studio = resonance_audio::cue::Studio::new(mix.field_reverbs())?;
    for name in ["navigate", "confirm", "back", "error"] {
        studio.play(prepare(&cues.cues[name])?)?;
    }
    let mut audible = false;
    for _ in 0..32000 {
        audible |= studio.next_frame(Err)? != [0; 2];
    }
    assert!(audible);
    eprintln!(
        "Loaded 111 music tracks ({looping} looping), {speech_count} speech bindings and {count} effects; rendered menu cues through the shared mixer"
    );
    Ok(())
}

#[test]
#[ignore = "requires RESONANCE_TEST_LIBRARY pointing to the cooked Steam library"]
fn cooked_party_battle_models_load_through_shared_reader() -> Result<()> {
    use resonance_content::{
        appearance::costume_resource, battle_model::document, characters, diagnostics::Diagnostics,
        field::document as field,
    };
    let library = cooked_library()?;
    type Roster = BTreeMap<characters::Key, NativeBindings<document::PartyDefinition>>;
    let bindings: &Roster = library.document("bindings/party-models.jsonc")?;
    let groups = library.document::<BTreeMap<String, field::ModelGroup>>(field::MODEL_GROUPS)?;
    let party = groups.get("party").context("missing field party roster")?;
    let routes = library.document::<field::ModelMappings>(field::MODELS)?;
    let field_models = library.catalogue::<field::Model>()?;
    let mut body_meshes = BTreeSet::new();
    let diagnostics = Diagnostics::new(true);
    let mut snapshot = library.prepare(diagnostics.clone(), &|| false);
    let mut count = 0;
    for character in 1..=9 {
        let owner = library.native_key::<characters::Entry>(character)?;
        for costume in 0..7u8 {
            let selector = costume_resource(character, costume);
            let field_key = routes.target(selector)?;
            let field = field_models.get(field_key)?;
            observe!(field_key;
                party.iter().any(|entry| entry.route() == Some((selector, field_key)));
                field.character.as_ref() => Some(&owner);
                field.native_resource => Some(selector);
            );
            field.validate_definition()?;
            let body = field.parts.first().context("missing party field body")?;
            body_meshes.insert(&body.mesh);
            if character == 1 && costume == 0 {
                let idle = character_models::source_start_idle()?;
                assert!(body.clips.iter().any(|clip| idle.matches(clip)));
            }
            if character == 4 && costume == 5 {
                let face = body
                    .appearance
                    .as_ref()
                    .context("missing Raine appearance")?;
                assert!(face.eyes.is_some() && face.mouth.is_some());
            }
            let key = crate::prelude::lookup!(bindings[&owner] => "missing party models")?
                .target(u32::from(costume))?;
            let model = document::capture_party(&mut snapshot, key)?;
            observe!(model.parts.len() => 2, model.parts[1].outline_color.is_some());
            let clips = &model.parts[0].clips;
            for slot in [0].into_iter().chain((character == 1).then_some(100)) {
                assert!(
                    clips.iter().any(|clip| clip.resource_slot == slot),
                    "{key}, slot {slot}"
                );
            }
            let attachments = model.body.attachments.len();
            let joints = &model.body.skeleton.bones;
            let markers = joints
                .iter()
                .filter(|bone| bone.name.to_ascii_lowercase().starts_with("kk"));
            observe!(key;
                attachments > 0;
                attachments => markers.count();
                character != 2 || model.wings.is_some();
            );
            count += clips.len();
        }
    }
    observe!(body_meshes.len() => 55, !diagnostics.has_errors());
    eprintln!("Loaded 63 battle body selections with {count} bound motions");
    Ok(())
}

#[test]
#[ignore = "requires RESONANCE_TEST_STEAM pointing to an installed Steam copy"]
fn enemy_portrait_is_cooked_without_a_particle_reference() -> Result<()> {
    use resonance_content::battle_effect::document::Definition;
    let source = english_source()?;
    let output = tempfile::tempdir()?;
    battle_effects::cook_enemies(source.stage(output.path()), Some(&[21]))?;
    let name = monsters::symbol(21);
    let effects: Definition = output
        .path()
        .load(&format!("battle/enemies/{name}/effects/effects.jsonc"))?;
    let icon = &effects.art.context("missing enemy artwork")?.textures[&14][0].images[0];
    let bytes = output.path().bytes(&icon.path)?;
    let mut visuals = effects
        .actors
        .iter()
        .filter_map(|actor| actor.particle_visual().ok());
    observe!(name;
        visuals.all(|visual| visual.texture.slot() != Some(14));
        icon.size => [32, 32];
        texture::dimensions(&bytes)? => [32, 32];
    );
    Ok(())
}

// Table-only cooks skip the recording banks. Give each selector a distinct key so
// the tests can check which takes survive publication, including shared aliases.
fn technique_sound(
    sound: resonance_content::battle_voice::Sound,
) -> Result<resonance_content::sound::Key> {
    use resonance_content::battle_voice::Sound;
    let (bank, id) = match sound {
        Sound::Cue(id) => ("effects", id),
        Sound::Stream(id) => ("speech", id),
        Sound::Named(_) => anyhow::bail!("prepared sound in native technique"),
    };
    resonance_content::sound::Key::new(format!("audio/sounds/{bank}/test-{id}"))
}

#[test]
#[ignore = "requires RESONANCE_TEST_STEAM pointing to an installed Steam copy"]
fn installed_arte_actions_include_all_tracks_and_releases() -> Result<()> {
    use crate::output;
    use resonance_content::{
        action::{Definition, Execution, Release, TechniqueEvent as Event, WeaponModel},
        arte::document::{BINDINGS, Entry},
        battle_action::HitElement,
        battle_martial::{HammerPattern, Presentation, ProjectileCondition},
        battle_scene::RecipientEffect,
        battle_voice::{Choice, Sound},
        menu_data::Element,
    };
    use symphonia_constants::{BattleStream, PartyCharacterId, ResidentSpellId};
    let english = english_source()?;
    let image = english.image();
    let base = tempfile::tempdir()?;
    let root = base.path();
    techniques::cook(english.stage(root), &technique_sound)?;
    let resident = tempfile::tempdir()?;
    let focused = techniques::casts(english.stage(resident.path()), None)?;
    let bindings: NativeBindings<Entry> = root.load(BINDINGS)?;
    // Genis and the knights have Fire Ball. Enemy rows use the first matching arte.
    let spells = &english.artes()?.spells;
    observe!(&spells[&ResidentSpellId::FireBall.raw()] => bindings.target(66)?);

    let mut attacks = BTreeMap::new();
    let mut unavailable = Vec::new();
    let mut counts = [0; 3];
    for (id, key) in bindings.iter() {
        let entry = root.entry(key)?;
        let path = entry.action.entry_path();
        let action: Definition = root.load(&path)?;
        action.validate().with_context(|| format!("action {key}"))?;
        match action.execution {
            Execution::Technique {
                track,
                variants,
                alternates,
                weapon_model,
            } => {
                let model = match id {
                    35..=39 | 50 => Some(WeaponModel::Techniques(0)),
                    261 => Some(WeaponModel::Skill(14)),
                    _ => None,
                };
                let skill = matches!(id, 51 | 153 | 200 | 228 | 249 | 260 | 261);
                let slot = match id {
                    29 => Some(1),
                    40 => Some(2),
                    259 => Some(3),
                    _ => None,
                };
                observe!(key;
                    weapon_model => model;
                    entry.skill.is_some() => skill;
                    alternates.keys().copied().eq(slot);
                    id != 257 || entry.menu.elemental_uses == 200;
                );
                attacks.insert(id, (*track, variants, alternates));
            }
            Execution::Cast { release } => {
                assert!(entry.rules.capabilities.spell);
                let index = match *release {
                    Release::Scene { .. } => 0,
                    Release::Resident { .. } => 1,
                    Release::Support { spell } => {
                        if id == 142 {
                            assert_eq!(spell.effect, RecipientEffect::Common { member: 42 });
                        } else {
                            assert!(matches!(spell.effect, RecipientEffect::Techniques { .. }));
                        }
                        2
                    }
                    Release::Timeline(_) => anyhow::bail!("unexpected timeline for {key}"),
                };
                counts[index] += 1;
                observe!(key; focused.contains(&id) => index != 0;);
                if focused.contains(&id) {
                    let bytes = |root: &Path| output::read(&root.join(&path));
                    observe!(key; bytes(root)? => bytes(resident.path())?;);
                }
            }
            Execution::Unavailable => unavailable.push(id),
            _ => anyhow::bail!("unexpected action for {key}"),
        }
    }
    observe!(
        attacks.len() => 143,
        counts => [81, 10, 20],
        unavailable => [31, 32, 33, 47, 49, 53, 54, 55, 61, 87, 158, 166, 174],
    );

    let track = |id: u32| &attacks[&id].0;
    let speech = |line| technique_sound(Sound::Stream(line)).map(Some);
    let voice = |line| -> Result<_> { Ok(Event::Voice(speech(line)?)) };
    let cue = |id| -> Result<_> { Ok(Event::sound(technique_sound(Sound::Cue(id))?)) };
    let notice = |text: &str| Presentation::Notice {
        text: text.into(),
        duration: 90,
    };
    assert!(track(30).manual_trails && track(30).presentation.is_none());
    let crest = track(228)
        .presentation
        .as_ref()
        .context("missing Falcon's Crest presentation")?;
    assert!(crest.contains(&(130, notice("Falcon's Crest"))));
    let (main, _, alternates) = &attacks[&259];
    observe!(main.callbacks.effect => Some(137), alternates[&3].callbacks.effect => Some(138));

    // Ring Whirlwind's second take overlaps a shared selector.
    let choice = Choice {
        first_chance: 75,
        sounds: [speech(144)?, speech(battle_voices::stream_id(179)?)?],
    };
    observe!(
        track(45)
            .events
            .contains(&(0, Event::WeightedVoice(choice)))
    );
    let (zelos, variants, _) = &attacks[&207];
    let kratos = crate::authoring::source_key(PartyCharacterId::Kratos)?;
    observe!(variants.keys().eq([&kratos]), kratos.as_str() => "battle/profiles/kratos");
    for (row, line) in [(zelos, 505), (&variants[&kratos], 749)] {
        assert!(row.events.contains(&(0, voice(line)?)));
        assert!(row.events.contains(&(8, cue(826)?)));
    }
    for id in [223, 224] {
        let steal = track(id).steal.as_ref().context("missing steal attempt")?;
        let take = |stream: BattleStream| speech(stream.raw());
        let armor = (steal.attempt_at, Event::Command(Op::ReactionArmor(60)));
        let bonus = steal.bonus.as_ref().context("missing steal bonus")?;
        observe!(id;
            steal.gald => id == 224;
            steal.luck_divisor.get() => 10;
            steal.success_voice => take(BattleStream::ColetteStealSuccess)?;
            steal.failure_voice => take(BattleStream::ColetteStealFailure)?;
            steal.success_events.contains(&armor);
            bonus.at < steal.attempt_at;
            bonus.odds.minimum_uses => 200;
            bonus.odds.base_percent => 10;
            bonus.odds.luck_divisor.get() => 10;
            bonus.odds.max_count.get() => 3;
        );
    }

    // Grand Chariot keeps the opening pair's forward offset on the delayed burst.
    let [pair, burst] = track(50).shots.as_slice() else {
        anyhow::bail!("missing Grand Chariot volley or burst")
    };
    let forward = image.float(0x8830a0)?;
    observe!("Grand Chariot";
        pair.launches.len() => 2;
        burst.launches.len() => 1;
        pair.launches.iter().chain(&burst.launches).all(|row| row.offset == [0.,0.,forward]);
        burst.launches[0].at > pair.launches[1].at;
    );

    // Pow, Ice and Toss Hammer each emit a single shot with shared impact feedback.
    let (pow, _, alternates) = &attacks[&40];
    let choice = pow.lucky_alternate.context("missing Toss Hammer roll")?;
    assert_eq!(choice.minimum_uses, 200);
    assert_eq!(choice.luck_divisor.get(), 1u16 << image.byte(0x408417)?);
    let toss = &alternates[&choice.alternate];
    observe!(
        toss.presentation.as_deref() => Some([(0, notice("Toss Hammer"))].as_slice()),
        toss.events.contains(&(7, voice(177)?)),
    );
    let ice = track(257);
    assert!(ice.lucky_alternate.is_none() && toss.lucky_alternate.is_none());
    let birth = image.byte(0x4085b7)?;
    let mut impact = None;
    for (index, row) in [(0, pow), (1, ice), (2, toss)] {
        let mut throws = matching_values!(row.events,
            (_, Event::EmitProjectile { definition, hit, feedback }) => (definition, hit, feedback)
        );
        let (definition, hit, feedback) = throws.next().context("missing hammer throw")?;
        observe!(format_args!("hammer variant {index}");
            row.hammer.is_none();
            row.shots.is_empty() && row.callbacks.seal.is_none() && row.callbacks.contact_burst.is_none();
            throws.next().is_none();
            definition.bindings.birth_effect.member => birth.wrapping_add(index);
            index != 1 || hit.element == HitElement::Element(Element::Ice);
            hit.sound.is_none();
            hit.effect.is_none();
        );
        let feedback = feedback.context("missing hammer feedback")?;
        observe!(feedback.on_guard, *impact.get_or_insert(feedback) => feedback);
    }
    for (id, operand) in [(41, 0x408748), (42, 0x4089ad)] {
        let row = track(id);
        let hammer = row.hammer.as_ref().context("missing repeated hammers")?;
        let [toss, ice] = hammer.variants.as_slice() else {
            anyhow::bail!("missing repeated hammer variants for {id}");
        };
        let birth = image.byte(operand)?;
        observe!(id;
            row.lucky_alternate.is_none();
            hammer.times.len() >= 2;
            matches!((id, &hammer.pattern),
                (41, HammerPattern::Volley { .. }) | (42, HammerPattern::Ring { .. }));
            matches!(toss.when, ProjectileCondition::Luck { .. });
            matches!(ice.when, ProjectileCondition::Element { .. });
            hammer.fallback.birth_effect => birth;
            toss.projectile.birth_effect => birth.wrapping_add(2);
            ice.projectile.birth_effect => birth.wrapping_add(1);
        );
    }

    // The elemental variants replace the original shockwaves with earth contacts.
    for id in [4, 209, 255, 256] {
        let (main, variants, _) = &attacks[&id];
        for row in std::iter::once(main).chain(variants.values()) {
            assert!(
                row.shots.is_empty()
                    && row.callbacks.seal.is_none()
                    && row.callbacks.contact_burst.is_none()
            );
            if matches!(id, 4 | 209) {
                let pulses = &row.callbacks.shockwaves;
                assert!(!pulses.is_empty());
                assert!(pulses.windows(2).all(|p| p[0].at < p[1].at));
                for (i, pulse) in pulses.iter().enumerate() {
                    let operand = if i < 2 { 0x406f81 } else { 0x406f82 };
                    assert_eq!(pulse.hit.recoil.0, image.byte(operand)?);
                }
            } else {
                let contacts =
                    matching_values!(row.events, (_, Event::Contact(c)) => c.hit.element);
                observe!(id;
                    row.callbacks.shockwaves.is_empty();
                    row.events.iter().any(|(_, e)| matches!(e, Event::Projectile { hit: Some(_), .. }));
                    contacts.eq([HitElement::Element(Element::Earth)]);
                );
            }
        }
    }

    for (arte, path, expected) in [
        ("falcons-crest", "track/presentation/6", "Emblème du faucon"),
        (
            "pow-hammer",
            "alternates/2/presentation/0",
            "Lancer de marteau",
        ),
    ] {
        let file = format!("localization/french/battle/artes/{arte}/action.jsonc");
        let text: BTreeMap<String, String> = root.load(&file)?;
        assert_eq!(text[&format!("/execution/{path}/1/notice/text")], expected);
    }
    Ok(())
}

#[test]
#[ignore = "requires RESONANCE_TEST_STEAM and a reference RESONANCE_TEST_LIBRARY"]
fn installed_focused_arte_patches_match_all_languages() -> Result<()> {
    use resonance_content::localization::path;
    use serde_json::Value;

    let english = english_source()?;
    let reference = reference_root()?;
    let stage = tempfile::tempdir()?;
    let root = stage.path();
    let job = english.stage(root);
    techniques::cook(job, &technique_sound)?;
    localization::category(job, Category::MartialAttacks)?;
    // The six enemy owners include both Holy Binds callbacks and a boss
    // with two finishers. The focused stage has no other enemy resources.
    let owners = [215, 226, 234, 235, 239, 241];
    battle_enemies::cook(
        job.with_inputs(reference.as_path()),
        Some(&owners),
        &technique_sound,
    )?;
    let files = root.files()?;
    for language in Language::ALL.into_iter().skip(1) {
        let prefix = path(language, "battle/artes/");
        let mut expected: BTreeMap<String, Value> =
            reference.load(&path(language, "battle.collection.jsonc"))?;
        expected.retain(|key, _| key.starts_with(&prefix));
        for key in files.iter().filter(|key| key.starts_with(&prefix)) {
            assert_eq!(expected.remove(key), Some(root.load(key)?), "{key}");
        }
        assert!(
            expected.is_empty(),
            "missing {language:?} patches: {:?}",
            expected.keys()
        );
    }
    Ok(())
}

#[test]
#[ignore = "requires RESONANCE_TEST_STEAM pointing to an installed Steam copy"]
fn installed_gameplay_menu_tables_prepare_in_all_languages() -> Result<()> {
    use resonance_content::{
        characters, grade, menu::Sprite, menu_data, overworld, strategy as orders,
    };
    let base = tempfile::tempdir()?;
    let english = english_source()?;
    let font = dialogue_font::cook(english.stage(base.path()))?;
    let installed = tempfile::tempdir()?;
    let scripts = script::definitions()?;
    scripts.cook(installed.path())?;
    script::treasure(english.stage(installed.path()))?;
    let menu = "scripts/menu/main.sym";
    let original = std::fs::read_to_string(installed.path().join(menu))?;
    let edited = original.replacen("ui::cue(3)", "ui::cue(2)", 1);
    assert_ne!(original, edited);
    installed.path().save_bytes(menu, edited.as_bytes())?;
    scripts.check_definitions(installed.path())?;
    let diagnostics = resonance_content::diagnostics::Diagnostics::new(true);
    let mut journal_keys = None;
    for language in Language::ALL {
        let source = &english.localized(language);
        let stage;
        let (output, atlas) = if language == Language::English {
            let job = english.stage(base.path()).with_inputs(installed.path());
            let atlas = cook_tables(job, &technique_sound, &mut |_| {})?;
            // Staged files replace installed ones, including screens in a collection.
            observe!(
                !job.output.join("scripts").exists(),
                !job.output.join("menus").exists(),
                job.inputs().bytes(menu)? => edited.as_bytes(),
            );
            (base.path(), atlas)
        } else {
            stage = tempfile::tempdir()?;
            (
                stage.path(),
                localization::tables(source.stage(stage.path()))?,
            )
        };
        let notices =
            resonance_content::localization::path(language, "scripts/field/treasure.messages");
        assert_eq!(
            base.path().bytes(&notices)?,
            installed.path().bytes(&notices)?
        );
        // These are the only regional cells in the shared icon sheet.
        for index in [1, 3] {
            let name = format!("TSGAGETEX_PIC{index:03}.TOTEXB_D");
            let frame = ui_images::read(source, &name)?;
            let rect @ [_, _, w, h] = atlas.icon(Sprite::Technique, index)?.rect;
            let shared = matches!(language, Language::English | Language::German);
            observe!(format_args!("{language:?} {name}");
                (frame == ui_images::read(english,&name)?) => shared;
                frame.dimensions() => (w, h);
                packed(&atlas.pixels, rect) => doubled(&frame);
            );
        }
        let ui = menu_labels::read(source)?;
        assert_eq!(ui["blackjack_help_6"].split("{page}").count(), 3);
        assert!(ui["slots_help"].contains("{spin}"));
        menu_settings::cook(source.stage(output))?;
        cook_menu_text(source.stage(output), &font, &mut |_| {})?;
        let rename: menu_data::RenameData = output.load(menu_data::RENAME_PATH)?;
        rename.validate()?;
        let strategy: orders::Document = output.load(orders::PATH)?;
        let characters = catalogue::<characters::Entry>(output, "bindings/characters.jsonc")?;
        let rules = strategy.prepare(&characters)?;
        let captions = strategy.captions(&diagnostics)?;
        for (name, members) in captions
            .presets
            .context("missing preset captions")?
            .into_iter()
            .zip(rules.presets)
        {
            menu_data::StrategyPreset {
                name: name.clone(),
                members,
            }
            .validate()
            .with_context(|| format!("{language:?} strategy preset {name:?}"))?;
        }
        let shop: grade::Shop = output.load(menu_data::GRADE_SHOP_PATH)?;
        shop.validate()?;
        assert_eq!(shop.options.len(), 26);
        let items = catalogue::<Item>(output, "bindings/items.jsonc")?;
        assert_eq!(items.len(), 530);
        let crafting: menu_data::crafting::document::Document =
            output.load(menu_data::CRAFTING_PATH)?;
        assert!(crafting.labels.texts().all(|text| !text.is_empty()));
        let vendors =
            catalogue::<menu_data::crafting::Vendor>(output, "bindings/crafting-vendors.jsonc")?;
        assert_eq!(vendors.len(), 22);
        let synopsis: menu_data::SynopsisData = output.load(menu_data::SYNOPSIS_PATH)?;
        synopsis.validate()?;
        observe!(format_args!("{language:?}");
            synopsis.entries.len() => menu_data::SYNOPSIS_COUNT;
            journal_keys.get_or_insert_with(|| synopsis.mappings.clone()) => &synopsis.mappings,
                "saved journal event keys changed";
        );
        let locations = catalogue::<overworld::Landmark>(output, overworld::document::LOCATIONS)?;
        let landmarks = overworld::Landmarks::from_catalogue(&locations)?;
        let places = landmarks.worlds.iter().flatten();
        assert_eq!(places.filter(|e| e.guidepost.is_some()).count(), 12);
        let world_map: menu_data::world_map::document::Document =
            output.load(menu_data::WORLD_MAP_PATH)?;
        let fields: NativeBindings<resonance_content::field::document::Definition> =
            base.path().load(resonance_content::library::FIELDS)?;
        for (field, location) in world_map.field_locations {
            fields.original(&field)?;
            locations.get(&location)?;
        }
        let shops = catalogue::<menu_data::world_map::Shop>(output, "bindings/shops.jsonc")?;
        assert_eq!(shops.len(), 52);
        for shop in shops.values() {
            assert!(!shop.stock.is_empty());
            for key in shop.stock.keys() {
                items.get(key)?;
            }
            for key in &shop.visits {
                shops.get(key)?;
            }
        }
        let presentation: serde_json::Value = output.load(menu_data::PRESENTATION_PATH)?;
        let labels: BTreeMap<String, String> =
            serde_json::from_value(presentation["labels"].clone())?;
        for (key, label) in &labels {
            (!label.is_empty() && label.chars().all(|ch| !ch.is_control() || ch == '\n'))
                .require_with(|| {
                    format!("invalid {language:?} shared menu caption {key}: {label:?}")
                })?;
        }
        let captions: menu_data::ItemCaptions =
            serde_json::from_value(presentation["items"].clone())?;
        observe!(captions.item_categories.len() => 48, captions.inventory_categories.len() => 9);
        let confirm = menu_data::MenuSpan::Button { sprite: 6 };
        let cancel = menu_data::MenuSpan::Button { sprite: 8 };
        observe!(captions.item_group_prompt.unwrap().single_line()?.first() => Some(&confirm));
        let manual: menu_data::TrainingManual = output.load(menu_data::MANUAL_PATH)?;
        let contains = |chapter: usize, topic: usize, button| {
            manual.chapters[chapter].topics[topic]
                .paragraphs
                .iter()
                .flat_map(|paragraph| paragraph.lines.iter().flatten())
                .any(|span| span == button)
        };
        assert!(contains(0, 1, &confirm)); // Basic attacks
        assert!(contains(1, 0, &confirm)); // EX Gem confirmation
        assert!(contains(5, 0, &cancel)); // Unison position two
        assert!(synopsis.entries.values().any(|e| !e.updates.is_empty()));
        if language == Language::French {
            use symphonia_constants::TechniqueId;
            for (id, name) in [
                (TechniqueId::GraveBladeLloyd, "Lame tombale"),
                (TechniqueId::StormDance, "Danse orageuse"),
            ] {
                let key = techniques::logical_key(id.raw().into())?;
                let entry = output.entry(&key)?;
                assert_eq!(entry.text.as_ref().unwrap().name, name);
            }
        }
        if language == Language::English {
            use resonance_content::{input::StandardAction::Walk, options};
            let settings: options::Document = output.load(options::PATH)?;
            assert_eq!(settings.labels[Walk.label_key()], "Walk / Free Run");
            // All languages use the same crafting recipes from the executable.
            let recipes: BTreeSet<_> = vendors
                .values()
                .flat_map(|vendor| vendor.recipes.keys())
                .collect();
            (!recipes.is_empty()).require("missing crafting recipes")?;
            for key in recipes {
                let recipe = output.entry(key)?;
                items.get(&recipe.result)?;
                for (ingredient, count) in recipe.ingredients {
                    items.get(&ingredient)?;
                    assert!(count > 0);
                }
            }
            assert_eq!(synopsis.record(0)?.title, "Light of the Oracle");
            assert_eq!(synopsis.months["january"], "Jan");
            let mut unicode = strategy;
            let original = unicode.captions(&diagnostics)?;
            let tail: String = original.keyboard()?.chars().skip(10).collect();
            unicode.keyboard = format!("éあCDEFGHIJ{tail}").into();
            let edited = unicode.captions(&diagnostics)?;
            let keyboard = edited.keyboard()?;
            observe!(keyboard.chars().count() => 90, keyboard.starts_with("éあ"));
            unicode.keyboard = keyboard.chars().take(89).collect::<String>().into();
            assert!(unicode.captions(&diagnostics).is_err());
        }
    }
    Ok(())
}
