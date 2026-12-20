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

pub(crate) fn cook(models: &crate::field_models::Models, banks: &mut AudioBindings) -> Result<()> {
    let job = models.job;
    let source = job.source;
    let image = source.image();
    job.output
        .save("world/movement.jsonc", &movement::read(image)?)?;
    job.output
        .save("world/encounters.jsonc", &encounters::read(image)?)?;
    let native = image.text(0x870980)?;
    let (_, script) = crate::script::cook(
        job,
        "world",
        symphonia_script::compiler::scenario::Context::World,
        |source| {
            source
                .read_encoded(native)?
                .context("missing world scenario")
        },
    )?;
    terrain::cook(job)?;
    actors::cook(models)?;
    visuals::cook(job)?;

    use crate::audio_fields::services;
    use symphonia_constants::MusicId;
    let mut media = script.media()?;
    let scenes = cinematics::rules(source.image(), &mut media.effects)?;
    // Travel and battle entry use cues absent from the scenario.
    media.effects.extend([24, 25, 26]);
    media.effects.extend(services());
    media.music.extend(
        [
            MusicId::TheLandOfSylvarant,
            MusicId::WalkingOnTetheAlla,
            MusicId::TripOnTheShip,
            MusicId::AviatorsRheaBird,
        ]
        .map(|id| Some(i32::from(id.raw()))),
    );
    media
        .voices
        .retain(|voice| voice.is_none_or(|id| id >= 1 << 16));
    media.voices.extend(&script.voices);
    let mut selected = crate::audio_fields::scripted(job, banks, media)?;
    cinematics::cook(job, scenes, banks, &mut selected)?;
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
    job.output.save(document::PATH, &definition)
}

pub(crate) fn float(image: &PeImage, address: u32) -> Result<f32> {
    native!(pe image; value: f32 @ address => value.is_finite(), "nonfinite world parameter");
    Ok(value)
}
pub(crate) fn double(image: &PeImage, address: u32) -> Result<f32> {
    image.finite_double(address, "nonfinite world parameter")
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
        matches!(stride, 7 | 10).require("invalid world stack-array stride")?;
        for index in 0..count {
            let instruction = image.slice(start + (index * stride) as u32, stride)?;
            let displacement = if stride == 10 {
                (instruction[..2] == [0xc7, 0x85]).require("expected EBP disp32 MOV")?;
                word(instruction, 2)? as i32
            } else {
                (instruction[..2] == [0xc7, 0x45]).require("expected EBP disp8 MOV")?;
                i32::from(instruction[2] as i8)
            };
            (displacement == origin + bytes.len() as i32).require("unordered world stack array")?;
            bytes.extend_from_slice(&instruction[stride - 4..]);
        }
    }
    Ok(bytes)
}
#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    #[ignore = "requires RESONANCE_TEST_LIBRARY with cooked world owners; loads the complete world package"]
    fn cooked_world_owners_prepare_through_shared_reader() -> Result<()> {
        let library = crate::tests::cooked_library()?;
        let mut snapshot = library.snapshot();
        let (definition, world) = document::capture(&mut snapshot)?;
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
            let scenes = document::cinematics::capture(&mut snapshot, key)?;
            observe!(scenes[key].presentation.fog_color => (id == 521).then_some([156, 166, 176]));
        }
        definition.audio.resolve(&mut snapshot)?;
        Ok(())
    }
}
