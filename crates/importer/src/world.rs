//! Native world logic, terrain, models and cinematics publish named resources.
use crate::prelude::*;
use crate::preview_model;
use resonance_content::overworld::{self as world, document};

mod actors;
mod cinematics;
pub(crate) mod encounters;
mod movement;
mod terrain;
mod visuals;
pub(crate) use cinematics::localized;
pub(crate) use visuals::marker_key;

pub(crate) fn cook(
    source: &Source,
    library: &Path,
    models: &crate::field_models::Models,
) -> Result<()> {
    let image = source.executable.as_ref();
    library.save("world/movement.jsonc", &movement::read(image)?)?;
    library.save("world/encounters.jsonc", &encounters::read(image)?)?;
    let native = image.text(0x870980)?;
    let (_, script) = crate::script::cook(
        source,
        library,
        "world",
        symphonia_script::compiler::scenario::Context::World,
        |source| {
            source
                .read_encoded(native)?
                .context("missing world scenario")
        },
    )?;
    terrain::cook(source, library, image)?;
    actors::cook(models)?;
    visuals::cook(source, library, image)?;
    assemble(source, library, &script)
}

pub(crate) fn float(image: &PeImage, address: u32) -> Result<f32> {
    native!(pe image; value: f32 @ address => value.is_finite(), "nonfinite world parameter");
    Ok(value)
}
pub(crate) fn double(image: &PeImage, address: u32) -> Result<f32> {
    native!(pe image; value: double @ address => value.is_finite(), "nonfinite world parameter");
    Ok(value)
}
/// Travelling party models are driven by player motion. Scenery and
/// independent actors play their first clip automatically.
fn publish_model(
    library: &Path,
    key: &document::ModelKey,
    mut parts: Vec<resonance_content::ScenePart>,
    rider: Option<document::ModelKey>,
    marker: Option<u8>,
) -> Result<()> {
    for part in &mut parts {
        part.autoplay = rider.is_none() && !part.clips.is_empty();
    }
    let marker_presentation = match marker {
        Some(1) => document::MarkerPresentation::Portal,
        Some(17) => document::MarkerPresentation::FieldPoint,
        _ => Default::default(),
    };
    library.publish(
        key,
        &document::Model {
            parts,
            rider,
            marker_presentation,
        },
    )
}

/// Travel and scene actors use the same four slots in their motion packages.
fn motion_indices(image: &PeImage) -> Result<[usize; 4]> {
    let slots = [0x4ae5c8, 0x4ae5ca, 0x4ae5d0, 0x4ae5d2];
    read_array(|i| {
        let one_based = image.half(slots[i])?;
        one_based
            .checked_sub(1)
            .map(usize::from)
            .context("invalid native world motion slot")
    })
}

fn motions<'a>(package: &'a Package<'_>, indices: &[usize; 4]) -> Result<Vec<(u16, &'a str)>> {
    preview_model::motions(indices.len(), |slot| {
        let member = indices[slot];
        if member < package.len() {
            package.reference(member)
        } else {
            Ok(None)
        }
    })
}

// The fog color stores red separately and packs green and blue together.
fn fog_color(image: &PeImage, red: u32, green_blue: u32) -> Result<[u8; 3]> {
    let r = image.slice(red, 2)?;
    native!(gb = image.slice(green_blue, 7)? =>
        r[0] == 0xb3 && gb[..4] == [0x66, 0xc7, 0x44, 0x24], "unexpected world fog instructions");
    Ok([r[1], gb[5], gb[6]])
}

fn stack_array(image: &PeImage, origin: i32, runs: &[(u32, usize, usize)]) -> Result<Vec<u8>> {
    let mut bytes = Vec::new();
    for &(start, count, stride) in runs {
        ensure!(matches!(stride, 7 | 10), "invalid world stack-array stride");
        for index in 0..count {
            let instruction = image.slice(start + (index * stride) as u32, stride)?;
            let displacement = if stride == 10 {
                ensure!(instruction[..2] == [0xc7, 0x85], "expected EBP disp32 MOV");
                word(instruction, 2)? as i32
            } else {
                ensure!(instruction[..2] == [0xc7, 0x45], "expected EBP disp8 MOV");
                i32::from(instruction[2] as i8)
            };
            requirements!("unordered world stack array" =>
                displacement == origin + bytes.len() as i32
            );
            bytes.extend_from_slice(&instruction[stride - 4..]);
        }
    }
    Ok(bytes)
}
/// Publish the world entry point only after all referenced owners exist.
fn assemble(source: &Source, library: &Path, script: &crate::script::Script) -> Result<()> {
    use crate::audio_fields::{Recordings, services};
    use symphonia_constants::MusicId;
    let mut media = script.media()?;
    let scenes = cinematics::rules(&source.executable, &mut media.effects)?;
    let banks = Recordings::read(source, library, media.effects.iter().copied())?;
    media
        .voices
        .retain(|voice| voice.is_none_or(|id| id >= 1 << 16));
    media.voices.extend(&script.voices);
    let mut selected = banks.scene(media, None)?;
    // Travel services emit fixed aliases for Rheairds, ship and portal departure.
    for id in [24, 25, 26] {
        let key = banks
            .effects
            .find(id)
            .with_context(|| format!("unmapped media ID {id}"))?;
        selected.effects.insert(key.clone());
    }
    for id in services() {
        selected.effects.insert(banks.effects.target(id)?.clone());
    }
    for id in [
        MusicId::TheLandOfSylvarant,
        MusicId::WalkingOnTetheAlla,
        MusicId::TripOnTheShip,
        MusicId::AviatorsRheaBird,
    ] {
        selected
            .music
            .insert(banks.music.target(u32::from(id.raw()))?.clone());
    }
    cinematics::cook(source, library, scenes, &banks, &mut selected)?;
    let image = source.executable.as_ref();
    let sky_fog_colors = [
        fog_color(image, 0x4b739b, 0x4b73a1)?,
        fog_color(image, 0x4b757d, 0x4b757f)?,
    ];
    let definition = document::Definition {
        script: "world/scenario.sym".into(),
        audio: selected,
        rheairds_item: Some(crate::items::source_key(58)?),
        movement: "world/movement.jsonc".into(),
        encounters: "world/encounters.jsonc".into(),
        continents: [
            (
                resonance_content::overworld::World::Sylvarant,
                "world/sylvarant/continent.jsonc".into(),
            ),
            (
                resonance_content::overworld::World::TetheAlla,
                "world/tethe-alla/continent.jsonc".into(),
            ),
        ]
        .into(),
        dust: std::array::from_fn(|index| format!("world/effects/dust-{index}.ktx2")),
        skies: [
            document::ModelKey::new("world/models/skies/normal")?,
            document::ModelKey::new("world/models/skies/late")?,
        ],
        sky_fog_colors,
    };
    definition.validate()?;
    library.save(document::PATH, &definition)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    #[ignore = "requires RESONANCE_TEST_LIBRARY with cooked world owners; loads the complete world package"]
    fn cooked_world_owners_prepare_through_shared_reader() -> Result<()> {
        let library = crate::tests::cooked_library()?;
        let mut snapshot = library.snapshot();
        let (definition, world) = document::capture(&mut snapshot, &|| false)?;
        world.validate_content(|_| true)?;
        observe!(
            world.worlds.iter().map(Vec::len).collect::<Vec<_>>() => [108, 108],
            world.worlds.iter().flatten().filter(|tile| tile.alternate.is_some()).count() => 12,
            world.visuals.native_actors.iter().count() => 29,
            world.visuals.sky_fog_colors => [[208, 208, 224], [226, 193, 238]],
            world.visuals.cinematics.is_empty(),
        );
        let cinematics = library
            .document::<NativeBindings<document::Presentation>>(document::cinematics::BINDINGS)?;
        assert_eq!(cinematics.iter().count(), 14);
        for (id, key) in cinematics.iter() {
            let scenes = document::cinematics::capture(&mut snapshot, key, &|| false)?;
            observe!(scenes[key].presentation.fog_color => (id == 521).then_some([156, 166, 176]));
        }
        definition.audio.resolve(&mut snapshot)?;
        Ok(())
    }
}
