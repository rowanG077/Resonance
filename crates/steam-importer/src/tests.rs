//! Small end-to-end checks for an installed source or an already cooked library.
//! Source conversion uses private temporary output; cooked-library checks are read-only.
use super::*;
use resonance_content::{
    library::Library,
    resources::{Catalogue, Key, NativeBindings, Resource},
};
use std::{
    collections::{BTreeMap, BTreeSet},
    path::PathBuf,
    sync::LazyLock,
};

fn json<T: serde::de::DeserializeOwned>(root: &Path, path: &str) -> Result<T> {
    resonance_importer::read_cooked_json(root, path)
}

// Partial cooks can check their own published records before unrelated media
// and battle references are available for complete Library admission.
fn catalogue<T: Resource>(root: &Path, path: &str) -> Result<Catalogue<T>> {
    let bindings: NativeBindings<T> = json(root, path)?;
    let entries = bindings
        .iter()
        .map(|(_, key)| Ok((key.clone(), json(root, &key.entry_path())?)))
        .collect::<Result<BTreeMap<_, _>>>()?;
    Catalogue::new(entries)
}

// Share the immutable executable and archive index. Each test cooks into its own directory.
pub(crate) fn english_source() -> Result<&'static source::Source> {
    static SOURCE: LazyLock<Result<source::Source>> = LazyLock::new(|| {
        let root = std::env::var_os("RESONANCE_TEST_STEAM").context("set RESONANCE_TEST_STEAM")?;
        source::Source::open(Path::new(&root))
    });
    SOURCE
        .as_ref()
        .map_err(|error| anyhow::anyhow!("{error:#}"))
}

// Admit the read-only library once. Each consumer takes its own media snapshots.
pub(crate) fn cooked_library() -> Result<&'static Library> {
    static LIBRARY: LazyLock<Result<Library>> = LazyLock::new(|| {
        let root = PathBuf::from(
            std::env::var_os("RESONANCE_TEST_LIBRARY").context("set RESONANCE_TEST_LIBRARY")?,
        );
        Library::open(&root, &[])
            .with_context(|| format!("open cooked test library {}", root.display()))
    });
    LIBRARY
        .as_ref()
        .map_err(|error| anyhow::anyhow!("{error:#}"))
}

#[test]
#[ignore = "requires RESONANCE_TEST_STEAM pointing to an installed Steam copy"]
fn installed_ui_preserves_menu_and_font_texels_at_authored_size() -> Result<()> {
    use resonance_content::font::DialogueArt;
    use resonance_content::menu::{MenuArt, Sprite, casino};

    fn encode(pixels: &image::RgbaImage) -> Result<Vec<u8>> {
        resonance_asset_writer::gpu::encode_rgba8(pixels.width(), pixels.height(), pixels.as_raw())
    }
    let source = english_source()?;
    let output = tempfile::tempdir()?;
    let root = output.path();
    dialogue::cook(source, root)?;
    let dialogue: DialogueArt = json(root, DialogueArt::PATH)?;
    assert_eq!(
        dialogue.selection.row_offsets,
        [0, 5, 9, 12, 14, 12, 9, 5, 0]
    );

    let atlas = menu_art::sprites(source)?;
    items::cook(source, root, &atlas)?;
    cooking::cook(source, root, &atlas)?;
    // The empty inventory slot has artwork but no item document.
    let empty_slot = atlas.icon(Sprite::ItemImages, 0)?;
    // Compare source pixels before lossy BC7 encoding and then check the published bytes.
    let expected = encode(&atlas.pixels)?;
    let pixels = atlas.pixels.clone();
    menu_art::cook(source, root, atlas)?;
    let menu: MenuArt = json(root, "ui/menu.jsonc")?;
    let ornate = &menu.windows[&1];
    let blade = menu.texture(ornate.cursor.context("missing ornate blade")?)?;
    assert_eq!([blade.width, blade.height], [32, 32]);
    assert_eq!(ornate.cursor_trail_alpha, 128);
    assert_eq!(ornate.right_flourish_inset, [25, 37]);
    assert_eq!(menu.windows[&2].right_flourish_inset, [23, 36]);
    ensure!(
        resonance_importer::output::read(&root.join(&blade.path))?
            == encode(&ui_images::read(source, "MENUSTYLE1TEX_PIC013.TOTEXB_D")?)?,
        "ornate cursor does not match the source blade"
    );
    let texture = menu.texture(MenuArt::ATLAS_TEXTURE)?;
    ensure!(
        resonance_importer::output::read(&root.join(&texture.path))? == expected,
        "menu atlas does not match packed texels"
    );
    assert_eq!(menu.sprites.item_category_size, Some([24, 24]));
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
    let matches = |[x, y, w, h]: [u32; 4], image: &image::RgbaImage, name: &str| -> Result<()> {
        ensure!(
            (w * 2, h * 2) == image.dimensions(),
            "packed dimensions differ for {name}"
        );
        ensure!(
            image::imageops::crop_imm(&pixels, x * 2, y * 2, w * 2, h * 2).to_image() == *image,
            "packed texels differ for {name}"
        );
        Ok(())
    };
    let recipes: NativeBindings<resonance_content::cooking::Recipe> =
        json(root, "bindings/recipes.jsonc")?;
    for (role, bank) in [
        (Sprite::Portraits, "FACETEX.PAC"),
        (Sprite::Items, "ITEMKINDICONTEX.PAC"),
        (Sprite::Recipes, "COOKTEX.PAC"),
    ] {
        let data = source.require(bank)?;
        let package = package::Package::parse(&data)?;
        for index in 0..package.len() {
            let name = package.reference(index)?.context("missing sprite")?;
            let rect = if role == Sprite::Recipes {
                let recipe: resonance_content::cooking::Recipe =
                    json(root, &recipes.target(index as u32)?.entry_path())?;
                let icon = recipe.icon.context("missing recipe icon")?;
                assert_eq!(icon.image, texture.path);
                icon.rect
            } else {
                menu.sprite(role, index)?
            };
            matches(rect, &ui_images::read(source, name)?, name)?;
        }
    }
    let items: NativeBindings<resonance_content::items::Entry> =
        json(root, "bindings/items.jsonc")?;
    let read = |i| ui_images::read(source, &format!("MN_ITEMTEXDAT_PIC{i:03}_PIC000.TOTEXB_D"));
    matches(empty_slot.rect, &read(0)?, "empty inventory slot")?;
    for (index, key) in items.iter() {
        let item: resonance_content::items::Entry = json(root, &key.entry_path())?;
        let icon = item.icon.context("missing item icon")?;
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

    dialogue_font::cook(source, root)?;
    let font: resonance_content::font::BitmapFont = json(root, dialogue_font::PATH)?;
    let (_, atlas) = dialogue_font::atlas(source)?;
    let texture = resonance_importer::output::read(&root.join(&font.texture))?;
    assert!(resonance_asset_writer::gpu::is_native_compressed(&texture)?);
    assert_eq!(
        resonance_asset_writer::texture::dimensions(&texture)?,
        [atlas.width(), atlas.height()]
    );
    let latin = ui_images::read(source, "PAL_FONTB0.TOTEXB_D")?;
    for (character, slot) in [('é', u32::from(b'\xe9') + 160), ('‘', 37), ('’', 38)] {
        let [x, y, w, h] = font.glyphs[&character].rect;
        assert_eq!([w, h], [24, 24]);
        assert_eq!(
            image::imageops::crop_imm(&atlas, x * 2, y * 2, 48, 48).to_image(),
            image::imageops::crop_imm(&latin, slot % 16 * 48, slot / 16 * 48, 48, 48).to_image()
        );
    }
    assert_eq!(font.glyphs[&'’'].advance, font.glyphs[&'\''].advance);
    let kanji = ui_images::read(source, "FONTDATA_PIC019.TOTEXB_D")?;
    let [x, y, _, _] = font.glyphs[&'佇'].rect;
    assert_eq!(
        image::imageops::crop_imm(&atlas, x * 2, y * 2, 48, 48).to_image(),
        image::imageops::resize(
            &*image::imageops::crop_imm(&kanji, 0, 9 * 24, 24, 24),
            48,
            48,
            image::imageops::FilterType::Nearest
        )
    );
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
        assert!(
            material.color.is_some() && material.multiply.is_some(),
            "field {field}"
        );
    }
    let key = resonance_importer::authoring::source_key::<Model>(
        symphonia_constants::FieldModelId::CyanRing,
    )?;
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
        let mut snapshot = library.snapshot();
        let key = library.native_key::<resonance_content::field::document::Definition>(id)?;
        let (definition, field) =
            resonance_content::field::document::capture_scene(&mut snapshot, &key, || false)
                .with_context(|| format!("field {id}"))?;
        ensure!(!field.actors.is_empty(), "field {id} has no actors");
        ensure!(
            !definition.audio.is_empty(),
            "field {id} lost its audio selections"
        );
        definition.audio.resolve(&mut snapshot)?;
        for movie in &definition.movies {
            resonance_content::movie::capture(&mut snapshot, movie)?;
        }
        if id == 419 {
            // The Katz replay menu includes both openings and every story movie.
            for selector in (0..=13).filter(|&id| id != 9) {
                let movie = library.native_key::<resonance_content::movie::Definition>(selector)?;
                assert!(definition.movies.contains(&movie), "missing {movie}");
            }
            for (story, replay) in [(1, 16), (8, 23)] {
                let movie = |id| {
                    let key = library.native_key::<resonance_content::movie::Definition>(id)?;
                    library.snapshot().capture_resource(&key)
                };
                let story = movie(story)?;
                let replay = movie(replay)?;
                assert_eq!(story.file, replay.file);
                assert_eq!(story.audio, replay.audio);
                assert!(story.subtitles.is_some() && replay.subtitles.is_none());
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
            assert_eq!(
                water.reflection_only_actors,
                [resonance_content::field::scenery_actor(12)]
            );
            ensure!(
                field.parts.iter().any(|part| part.resource == 12
                    && !part.bone_names.is_empty()
                    && !part.materials.is_empty()),
                "field {id} lost the Ymir reflection"
            );
        }
        if id == 184 {
            ensure!(
                field
                    .parts
                    .iter()
                    .flat_map(|part| &part.clips)
                    .any(|clip| clip.animation_resource.is_some()),
                "Tower of Salvation lost its event-driven scenery motion"
            );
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
    let mut snapshot = library.snapshot();
    resonance_content::preparation::gameplay(&mut snapshot, &diagnostics, &|| false)?;
    let files = resonance_content::prepared::Files::from_snapshot(snapshot, || false, diagnostics)?;
    let session = resonance_content::session::SessionData::load(&files)?;
    let monsters = session.catalogue::<Monster>()?;
    let figurines = session.catalogue::<Figurine>()?;
    assert_eq!(monsters.len(), 257);
    assert_eq!(figurines.len(), 297);
    let last_monster = library.native_key::<Monster>(256)?;
    let last_figurine = library.native_key::<Figurine>(296)?;
    assert!(library.native_key::<Monster>(257).is_err());
    assert!(library.native_key::<Figurine>(297).is_err());
    let menus = session.rules.as_ref().context("missing menu rules")?;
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
    let (program, _) = script::scripts()?.compile(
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
        library: Some(library.clone()),
        session_data: Some(std::sync::Arc::new(session)),
        ..Default::default()
    };
    let mut world = resonance_events::GameWorld::default();
    world.party = Some(party);
    let events = resonance_events::EventRuntime::with_state(
        std::sync::Arc::new(program),
        std::sync::Arc::new(resources),
        world,
        Default::default(),
    )?;
    for (index, expected) in [0, 0, 1, 0, 0, 1].into_iter().enumerate() {
        assert_eq!(
            events
                .memory()
                .read(0x100 + index as u16 * 4, symphonia_script::Width::S32)?,
            expected
        );
    }
    Ok(())
}

#[test]
#[ignore = "requires RESONANCE_TEST_LIBRARY pointing to the cooked Steam library"]
fn cooked_audio_recordings_load_through_shared_players() -> Result<()> {
    let root = PathBuf::from(
        std::env::var_os("RESONANCE_TEST_LIBRARY").context("set RESONANCE_TEST_LIBRARY")?,
    );
    check_audio(cooked_library()?, &root)
}

#[test]
#[ignore = "requires RESONANCE_TEST_STEAM and temporary space for both audio languages"]
fn steam_audio_languages_share_one_voice_catalogue() -> Result<()> {
    let source = english_source()?;
    let temp = tempfile::tempdir()?;
    let root = temp.path().join("audio-library");
    resonance_importer::cook_library(&source.root, &root, |stage| {
        resonance_importer::descriptor::cook(stage)?;
        cook_audio(source, stage, &mut pass_logger(5))
    })?;
    check_audio(&Library::open(&root, &[])?, &root)
}

fn check_audio(library: &Library, root: &Path) -> Result<()> {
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
        let recording = resonance_audio::recording::Prepared::from_source(
            resonance_content::music::capture(&mut snapshot, path, &|| false)?,
        )?;
        looping += usize::from(recording.repeat().is_some());
        let mut player = recording.start(32000)?;
        for _ in 0..320 {
            assert!(player.next_frame()?.is_some());
        }
    }
    assert!(looping > 0);
    let mappings = &bindings.voices;
    let speech_count = mappings.iter().count();
    assert!(mappings.iter().count() > 10000);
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
        assert_eq!(
            mappings.target(u32::from(selector))?.as_str(),
            format!("audio/sounds/speech/btlstr/line-{row:04}")
        );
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
                    let recording = resonance_audio::recording::Prepared::from_source(
                        voice.open_stream(&path)?,
                    )?;
                    assert!(recording.frames() > 0);
                }
                speech::Source::Silence { silence, .. } => {
                    silence.validate()?;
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
        let path = sounds
            .get(key)?
            .effect_file()
            .context("expected an effect")?;
        resonance_audio::effect::Definition::read(path, &mut read)?.prepare_in(
            Some(mix.field_reverbs()),
            &mut read,
            &mut cache,
        )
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
    let bindings = library
        .document::<BTreeMap<characters::Key, NativeBindings<document::PartyDefinition>>>(
            "bindings/party-models.jsonc",
        )?;
    let groups = library.document::<BTreeMap<String, field::ModelGroup>>(field::MODEL_GROUPS)?;
    let party = groups.get("party").context("missing field party roster")?;
    let field_models = library.catalogue::<field::Model>()?;
    let mut body_meshes = BTreeSet::new();
    let diagnostics = Diagnostics::new(true);
    let mut snapshot = library.snapshot();
    let mut count = 0;
    for character in 1..=9 {
        let owner = library.native_key::<characters::Entry>(character)?;
        for costume in 0..7u8 {
            let selector = costume_resource(character, costume);
            let field_key = party.native_models.target(selector)?;
            assert!(party.models.iter().any(|entry| &entry.model == field_key));
            let field = field_models.get(field_key)?;
            assert_eq!(field.character.as_ref(), Some(&owner));
            assert_eq!(field.native_resource, Some(selector));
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
            let key = bindings
                .get(&owner)
                .context("missing party models")?
                .target(u32::from(costume))?;
            let (_, model) = document::capture_party(&mut snapshot, key, &diagnostics, &|| false)?;
            assert_eq!(model.parts.len(), 2);
            assert!(model.parts[1].outline_color.is_some());
            assert!(
                model.parts[0]
                    .clips
                    .iter()
                    .any(|clip| clip.resource_slot == 0)
            );
            assert!(!model.body.attachments.is_empty());
            assert_eq!(
                model.body.attachments.len(),
                model
                    .body
                    .skeleton
                    .bones
                    .iter()
                    .filter(|bone| bone.name.to_ascii_lowercase().starts_with("kk"))
                    .count(),
            );
            if character == 1 {
                assert!(
                    model.parts[0]
                        .clips
                        .iter()
                        .any(|clip| clip.resource_slot == 100)
                );
            }
            if character == 2 {
                assert!(model.wings.is_some());
            }
            count += model.parts[0].clips.len();
        }
    }
    assert_eq!(body_meshes.len(), 55);
    assert!(!diagnostics.has_errors());
    eprintln!("Loaded 63 battle body selections with {count} bound motions");
    Ok(())
}

#[test]
#[ignore = "requires RESONANCE_TEST_STEAM pointing to an installed Steam copy"]
fn enemy_portrait_is_cooked_without_a_particle_reference() -> Result<()> {
    use resonance_content::battle_effect::document::Definition;
    let source = english_source()?;
    let output = tempfile::tempdir()?;
    battle_effects::cook_enemies(source, output.path(), output.path(), Some(&[21]))?;
    let effects: Definition = json(
        output.path(),
        &format!(
            "battle/enemies/{}/effects/effects.jsonc",
            monsters::symbol(21)
        ),
    )?;
    assert!(effects.templates.iter().all(|declaration| {
        declaration
            .particle_visual()
            .ok()
            .and_then(|visual| visual.texture.slot())
            != Some(14)
    }));
    let icon = &effects.artwork.context("missing enemy artwork")?.textures[&14][0].images[0];
    assert_eq!(icon.size, [32, 32]);
    let bytes = resonance_importer::authoring::read_document(output.path(), &icon.path)?;
    assert_eq!(
        resonance_asset_writer::texture::dimensions(&bytes)?,
        [32, 32]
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
    use resonance_content::{
        action::{Definition, Execution, Release, TechniqueEvent as Event, WeaponModel},
        arte,
        battle_martial::Presentation,
        battle_voice::{Choice, Sound},
    };
    use resonance_importer::output;
    use symphonia_constants::{BattleStream, PartyCharacterId};
    let english = english_source()?;
    let base = tempfile::tempdir()?;
    techniques::cook(english, base.path(), &technique_sound)?;
    let resident = tempfile::tempdir()?;
    let focused = techniques::casts(english, resident.path(), None)?;
    let bindings: NativeBindings<arte::document::Entry> =
        json(base.path(), arte::document::BINDINGS)?;
    let spells = techniques::spell_actions(&english.executable)?;
    // Both Genis and the knights have Fire Ball. Enemy rows use the first matching arte.
    assert_eq!(
        &spells[&symphonia_constants::ResidentSpellId::FireBall.raw()],
        bindings.target(66)?
    );
    let mut unavailable = Vec::new();
    let mut counts = [0; 4];
    for (id, key) in bindings.iter() {
        let entry: arte::document::Entry = json(base.path(), &key.entry_path())?;
        let path = entry.action.entry_path();
        let action: Definition = json(base.path(), &path)?;
        action.validate().with_context(|| format!("action {key}"))?;
        match action.execution {
            Execution::Technique {
                track,
                variants,
                alternates,
                weapon_model,
            } => {
                counts[0] += 1;
                assert_eq!(
                    entry.skill.is_some(),
                    matches!(id, 51 | 153 | 200 | 228 | 249 | 260 | 261)
                );
                assert_eq!(
                    weapon_model,
                    match id {
                        35..=39 | 50 => Some(WeaponModel::Techniques(0)),
                        261 => Some(WeaponModel::Skill(14)),
                        _ => None,
                    }
                );
                match id {
                    29 => assert!(alternates.keys().copied().eq([1])),
                    40 => {
                        assert!(alternates.keys().copied().eq([2]));
                        assert!(matches!(alternates[&2].presentation.as_deref(),
                            Some([(0, Presentation::Notice { text, duration: 90 })]) if text == "Toss Hammer"));
                        assert!(alternates[&2].events.contains(&(
                            7,
                            Event::Voice(Some(technique_sound(Sound::Stream(177))?))
                        )));
                    }
                    259 => {
                        assert!(alternates.keys().copied().eq([3]));
                        assert_eq!(track.effect, Some(137));
                        assert_eq!(alternates[&3].effect, Some(138));
                    }
                    _ => assert!(alternates.is_empty()),
                }
                if id == 45 {
                    // Ring Whirlwind's second take overlaps a shared selector.
                    let second = battle_voices::stream_id(179)?;
                    assert!(track.events.contains(&(
                        0,
                        Event::WeightedVoice(Choice {
                            first_chance: 75,
                            sounds: [
                                Some(technique_sound(Sound::Stream(144))?),
                                Some(technique_sound(Sound::Stream(second))?),
                            ],
                        })
                    )));
                }
                if matches!(id, 223 | 224) {
                    let steal = track.steal.as_ref().context("missing steal attempt")?;
                    assert_eq!(steal.gald, id == 224);
                    assert_eq!(steal.luck_divisor.get(), 10);
                    assert_eq!(
                        steal.success_voice,
                        Some(technique_sound(BattleStream::ColetteStealSuccess.into())?)
                    );
                    assert_eq!(
                        steal.failure_voice,
                        Some(technique_sound(BattleStream::ColetteStealFailure.into())?)
                    );
                    assert!(
                        steal
                            .success_events
                            .contains(&(steal.attempt_at, Event::ReactionArmor(60)))
                    );
                    let bonus = steal.bonus.as_ref().context("missing steal bonus")?;
                    assert!(bonus.at < steal.attempt_at);
                    assert_eq!(bonus.odds.minimum_uses, 200);
                    assert_eq!(bonus.odds.base_percent, 10);
                    assert_eq!(bonus.odds.luck_divisor.get(), 10);
                    assert_eq!(bonus.odds.max_count.get(), 3);
                }
                if id == 257 {
                    use resonance_content::{battle_action::HitElement, menu_data::Element};
                    let pow: arte::document::Entry =
                        json(base.path(), &bindings.target(40)?.entry_path())?;
                    let action: Definition = json(base.path(), &pow.action.entry_path())?;
                    let Execution::Technique {
                        track: pow,
                        alternates,
                        ..
                    } = action.execution
                    else {
                        anyhow::bail!("missing Pow Hammer technique");
                    };
                    let choice = pow.lucky_alternate.context("missing Toss Hammer roll")?;
                    assert_eq!(choice.minimum_uses, 200);
                    assert_eq!(choice.minimum_uses, entry.menu.elemental_uses);
                    assert_eq!(
                        choice.luck_divisor.get(),
                        1u16 << english.executable.byte(0x408417)?
                    );
                    let toss = &alternates[&choice.alternate];
                    assert!(track.lucky_alternate.is_none() && toss.lucky_alternate.is_none());
                    let birth = english.executable.byte(0x4085b7)?;
                    let mut impact = None;
                    for (index, row) in [(0, pow.as_ref()), (1, track.as_ref()), (2, toss)] {
                        assert!(row.hammer.is_none() && row.launches.is_empty());
                        let mut throws = row.events.iter().filter_map(|(_, event)| match event {
                            Event::EmitProjectile {
                                definition,
                                hit,
                                feedback,
                            } => Some((definition, hit, feedback)),
                            _ => None,
                        });
                        let (definition, hit, feedback) =
                            throws.next().context("missing single hammer throw")?;
                        assert!(throws.next().is_none());
                        assert_eq!(
                            definition.bindings.birth_effect.member,
                            birth.wrapping_add(index)
                        );
                        if index == 1 {
                            assert_eq!(hit.element, HitElement::Element(Element::Ice));
                        }
                        assert!(hit.sound.is_none() && hit.effect.is_none());
                        let feedback = feedback.context("missing hammer feedback")?;
                        assert!(feedback.on_guard);
                        assert_eq!(*impact.get_or_insert(feedback), feedback);
                    }
                }
                if matches!(id, 41 | 42) {
                    use resonance_content::battle_martial::{HammerPattern, ProjectileCondition};
                    let hammer = track.hammer.as_ref().context("missing repeated hammers")?;
                    assert!(track.lucky_alternate.is_none() && track.launches.len() >= 2);
                    assert!(matches!(
                        (id, &hammer.pattern),
                        (41, HammerPattern::Volley { .. }) | (42, HammerPattern::Ring { .. })
                    ));
                    let [toss, ice] = hammer.variants.as_slice() else {
                        anyhow::bail!("missing repeated hammer variants");
                    };
                    assert!(matches!(toss.when, ProjectileCondition::Luck { .. }));
                    assert!(matches!(ice.when, ProjectileCondition::Element { .. }));
                    let birth =
                        english
                            .executable
                            .byte(if id == 41 { 0x408748 } else { 0x4089ad })?;
                    assert_eq!(hammer.fallback.birth_effect, birth);
                    assert_eq!(toss.projectile.birth_effect, birth.wrapping_add(2));
                    assert_eq!(ice.projectile.birth_effect, birth.wrapping_add(1));
                }
                if matches!(id, 4 | 209 | 255 | 256) {
                    use resonance_content::{battle_action::HitElement, menu_data::Element};
                    for row in std::iter::once(track.as_ref()).chain(variants.values()) {
                        assert!(row.launches.is_empty());
                        if matches!(id, 4 | 209) {
                            let pulses = &row.shockwaves;
                            assert!(!pulses.is_empty());
                            assert!(pulses.windows(2).all(|p| p[0].at < p[1].at));
                            for (i, pulse) in pulses.iter().enumerate() {
                                let operand = if i < 2 { 0x406f81 } else { 0x406f82 };
                                assert_eq!(pulse.hit.recoil, english.executable.byte(operand)?);
                            }
                        } else {
                            assert!(row.shockwaves.is_empty());
                            assert!(row.events.iter().any(|(_, event)| matches!(
                                event,
                                Event::Projectile { hit: Some(_), .. }
                            )));
                            for (_, event) in &row.events {
                                if let Event::Contact(contact) = event {
                                    assert_eq!(
                                        contact.hit.element,
                                        HitElement::Element(Element::Earth)
                                    );
                                }
                            }
                        }
                    }
                }
                if id == 30 {
                    assert!(track.manual_trails && track.presentation.is_none());
                }
                if id == 207 {
                    assert!(
                        variants
                            .keys()
                            .map(|key| key.as_str())
                            .eq(["battle/profiles/kratos"])
                    );
                    let kratos =
                        resonance_importer::authoring::source_key(PartyCharacterId::Kratos)?;
                    for (row, line) in [(track.as_ref(), 505), (&variants[&kratos], 749)] {
                        assert!(row.events.contains(&(
                            0,
                            Event::Voice(Some(technique_sound(Sound::Stream(line))?))
                        )));
                        assert!(
                            row.events
                                .contains(&(8, Event::sound(technique_sound(Sound::Cue(826))?)))
                        );
                    }
                }
                if id == 228 {
                    assert!(
                        track
                            .presentation
                            .context("missing Falcon's Crest presentation")?
                            .contains(&(
                                130,
                                Presentation::Notice {
                                    text: "Falcon's Crest".into(),
                                    duration: 90
                                }
                            ))
                    );
                }
            }
            Execution::Cast { release } => {
                assert!(entry.rules.capabilities.spell);
                let index = match *release {
                    Release::Scene { .. } => 1,
                    Release::Resident { .. } => 2,
                    Release::Support { spell } => {
                        use resonance_content::battle_scene::RecipientEffect;
                        if id == 142 {
                            assert_eq!(spell.effect, RecipientEffect::Common { member: 42 });
                        } else {
                            assert!(matches!(spell.effect, RecipientEffect::Techniques { .. }));
                        }
                        3
                    }
                };
                counts[index] += 1;
                assert_eq!(focused.contains(&id), index >= 2);
                if focused.contains(&id) {
                    assert_eq!(
                        output::read(&base.path().join(&path))?,
                        output::read(&resident.path().join(&path))?
                    );
                }
            }
            Execution::Unavailable => unavailable.push(id),
            _ => anyhow::bail!("unexpected action for {key}"),
        }
    }
    assert_eq!(counts, [143, 81, 10, 20]);
    assert_eq!(
        unavailable,
        [31, 32, 33, 47, 49, 53, 54, 55, 61, 87, 158, 166, 174]
    );
    translations::stage(Language::French, base.path(), |stage| {
        techniques::cook(
            &english.localized(Language::French),
            stage,
            &technique_sound,
        )
        .map(drop)
    })?;
    let notices: BTreeMap<String, String> = json(
        base.path(),
        "localization/french/battle/artes/falcons-crest/action.jsonc",
    )?;
    assert_eq!(
        notices["/execution/track/presentation/6/1/notice/text"],
        "Emblème du faucon"
    );
    let toss: BTreeMap<String, String> = json(
        base.path(),
        "localization/french/battle/artes/pow-hammer/action.jsonc",
    )?;
    assert_eq!(
        toss["/execution/alternates/2/presentation/0/1/notice/text"],
        "Lancer de marteau"
    );
    Ok(())
}

#[test]
#[ignore = "requires RESONANCE_TEST_STEAM pointing to an installed Steam copy"]
fn installed_gameplay_menu_tables_prepare_in_all_languages() -> Result<()> {
    use resonance_content::{
        arte, characters, grade, menu::Sprite, menu_data, overworld, strategy as orders,
    };
    let base = tempfile::tempdir()?;
    let english = english_source()?;
    let font = dialogue_font::cook(english, base.path())?;
    let diagnostics = resonance_content::diagnostics::Diagnostics::new(true);
    let mut journal_keys = None;
    for language in Language::ALL {
        let source = &english.localized(language);
        let stage;
        let (output, (atlas, _)) = if language == Language::English {
            (
                &base,
                cook_tables(english, base.path(), &technique_sound, &mut |_| {})?,
            )
        } else {
            stage = tempfile::tempdir()?;
            let tables = localization::tables(source, base.path(), stage.path(), &technique_sound)?;
            (&stage, tables)
        };
        // These are the only regional cells in the shared icon sheet.
        for index in [1, 3] {
            let name = format!("TSGAGETEX_PIC{index:03}.TOTEXB_D");
            let frame = ui_images::read(source, &name)?;
            assert_eq!(
                frame == ui_images::read(english, &name)?,
                matches!(language, Language::English | Language::German),
                "{language:?} {name}"
            );
            let [x, y, w, h] = atlas.icon(Sprite::Technique, index)?.rect;
            assert_eq!(frame.dimensions(), (w, h));
            assert_eq!(
                image::imageops::crop_imm(&atlas.pixels, x * 2, y * 2, w * 2, h * 2).to_image(),
                image::imageops::resize(&frame, w * 2, h * 2, image::imageops::FilterType::Nearest),
                "{language:?} {name}"
            );
        }
        let ui = menu_labels::read(source)?;
        assert_eq!(ui["blackjack_help_6"].split("{page}").count(), 3);
        assert!(ui["slots_help"].contains("{spin}"));
        menu_settings::cook(source, output.path())?;
        cook_menu_text(source, output.path(), &font, &mut |_| {})?;
        world_landmarks::cook(source, output.path())?;
        let rename: menu_data::RenameData = json(output.path(), menu_data::RENAME_PATH)?;
        rename.validate()?;
        let strategy: orders::Document = json(output.path(), orders::PATH)?;
        let characters =
            catalogue::<characters::Entry>(output.path(), "bindings/characters.jsonc")?;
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
        let shop: grade::Shop = json(output.path(), menu_data::GRADE_SHOP_PATH)?;
        shop.validate()?;
        assert_eq!(shop.options.len(), 26);
        let items =
            catalogue::<resonance_content::items::Entry>(output.path(), "bindings/items.jsonc")?;
        assert_eq!(items.len(), 530);
        let crafting: menu_data::crafting::document::Document =
            json(output.path(), menu_data::CRAFTING_PATH)?;
        assert!(crafting.labels.texts().all(|text| !text.is_empty()));
        let vendors = catalogue::<menu_data::crafting::Vendor>(
            output.path(),
            "bindings/crafting-vendors.jsonc",
        )?;
        assert_eq!(vendors.len(), 22);
        let synopsis: menu_data::SynopsisData = json(output.path(), menu_data::SYNOPSIS_PATH)?;
        synopsis.validate()?;
        assert_eq!(synopsis.entries.len(), menu_data::SYNOPSIS_COUNT);
        assert_eq!(
            journal_keys.get_or_insert_with(|| synopsis.mappings.clone()),
            &synopsis.mappings,
            "{language:?} changed saved journal event keys"
        );
        let locations =
            catalogue::<overworld::Landmark>(output.path(), overworld::document::LOCATIONS)?;
        let landmarks = overworld::Landmarks::from_catalogue(&locations)?;
        assert_eq!(
            landmarks
                .worlds
                .iter()
                .flatten()
                .filter(|entry| entry.guidepost.is_some())
                .count(),
            12
        );
        let world_map: menu_data::world_map::document::Document =
            json(output.path(), menu_data::WORLD_MAP_PATH)?;
        let fields = field_directory::bindings(output.path())?;
        for (field, location) in world_map.field_locations {
            fields.original(&field)?;
            locations.get(&location)?;
        }
        let shops = catalogue::<menu_data::world_map::Shop>(output.path(), "bindings/shops.jsonc")?;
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
        let presentation: serde_json::Value = json(output.path(), menu_data::PRESENTATION_PATH)?;
        let labels: BTreeMap<String, String> =
            serde_json::from_value(presentation["labels"].clone())?;
        for (key, label) in &labels {
            ensure!(
                !label.is_empty() && label.chars().all(|ch| !ch.is_control() || ch == '\n'),
                "invalid {language:?} shared menu caption {key}: {label:?}"
            );
        }
        let captions: menu_data::ItemCaptions =
            serde_json::from_value(presentation["items"].clone())?;
        assert_eq!(captions.item_categories.len(), 48);
        assert_eq!(captions.inventory_categories.len(), 9);
        let confirm = menu_data::MenuSpan::Button { sprite: 6 };
        let cancel = menu_data::MenuSpan::Button { sprite: 8 };
        assert_eq!(
            captions.item_group_prompt.unwrap().single_line()?.first(),
            Some(&confirm)
        );
        let manual: menu_data::TrainingManual = json(output.path(), menu_data::MANUAL_PATH)?;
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
        assert!(
            synopsis
                .entries
                .values()
                .any(|entry| !entry.updates.is_empty())
        );
        if language == Language::French {
            use symphonia_constants::TechniqueId;
            for (id, name) in [
                (TechniqueId::GraveBladeLloyd, "Lame tombale"),
                (TechniqueId::StormDance, "Danse orageuse"),
            ] {
                let key = techniques::logical_key(id.raw().into())?;
                let entry: arte::document::Entry = json(output.path(), &key.entry_path())?;
                assert_eq!(entry.text["name"], name);
            }
        }
        if language == Language::English {
            // All languages use the same crafting recipes from the executable.
            let recipes: BTreeSet<_> = vendors
                .values()
                .flat_map(|vendor| vendor.recipes.keys())
                .collect();
            ensure!(!recipes.is_empty(), "missing crafting recipes");
            for key in recipes {
                let recipe: menu_data::crafting::Recipe = json(output.path(), &key.entry_path())?;
                items.get(&recipe.result)?;
                for (ingredient, count) in recipe.ingredients {
                    items.get(&ingredient)?;
                    assert!(count > 0);
                }
            }
            assert_eq!(synopsis.record(0)?.title, "Light of the Oracle");
            assert_eq!(synopsis.months["january"], "Jan");
            let mut unicode = strategy.clone();
            unicode.keyboard["rows"][0] = serde_json::json!("éあCDEFGHIJ");
            let captions = unicode.captions(&diagnostics)?;
            assert_eq!(captions.keyboard()?.chars().count(), 90);
            assert!(captions.keyboard()?.starts_with("éあ"));
            unicode.keyboard["rows"][0] = serde_json::json!("short");
            assert!(unicode.captions(&diagnostics).is_err());
        }
    }
    Ok(())
}
