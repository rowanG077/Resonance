//! Native world logic, terrain, models and cinematics publish named resources.
use crate::{output, package::Package, pe, preview_model, source::Source};
use anyhow::{Context, Result, ensure};
use resonance_content::{
    overworld::{self as world, document},
    resources::NativeBindings,
};
use resonance_importer::world_terrain_collision::surface;
use std::{
    collections::{BTreeMap, BTreeSet},
    path::Path,
};

mod actors;
mod cinematics;
mod encounters;
mod movement;
mod terrain;
mod visuals;
pub(crate) use cinematics::localized;
pub(crate) use visuals::marker_key;

pub(crate) fn cook(source: &Source, library: &Path) -> Result<()> {
    let image = source.executable.as_ref();
    output::json(
        &library.join("world/movement.jsonc"),
        &movement::read(image)?,
    )?;
    output::json(
        &library.join("world/encounters.jsonc"),
        &encounters::read(image)?,
    )?;
    let native = image.text(0x870980)?;
    let (_, script) = crate::script::cook(
        source,
        library,
        "world",
        symphonia_script_compiler::scenario::Context::World,
        |source| {
            source
                .read_encoded(native)?
                .context("missing world scenario")
        },
    )?;
    terrain::cook(source, library, image)?;
    actors::cook(source, library, image)?;
    visuals::cook(source, library, image)?;
    let scenes = cinematics::cook(source, library)?;
    assemble(source, library, &script, &scenes)
}

pub(crate) fn float(image: &pe::Image, address: u32) -> Result<f32> {
    let value = f32::from_bits(pe::word(image.slice(address, 4)?, 0)?);
    ensure!(value.is_finite(), "nonfinite world parameter");
    Ok(value)
}
pub(crate) fn double(image: &pe::Image, address: u32) -> Result<f32> {
    let value = f64::from_le_bytes(image.slice(address, 8)?.try_into()?) as f32;
    ensure!(value.is_finite(), "nonfinite world parameter");
    Ok(value)
}
/// Travel and scene actors use the same four slots in their motion packages.
fn motion_indices(image: &pe::Image) -> Result<[usize; 4]> {
    let mut indices = [0; 4];
    for (index, address) in indices
        .iter_mut()
        .zip([0x4ae5c8, 0x4ae5ca, 0x4ae5d0, 0x4ae5d2])
    {
        *index = usize::from(
            pe::half(image.slice(address, 2)?, 0)?
                .checked_sub(1)
                .context("invalid native world motion slot")?,
        );
    }
    Ok(indices)
}

fn motions(package: &Package<'_>, indices: &[usize; 4]) -> Result<Vec<(u16, String)>> {
    let mut motions = Vec::new();
    for (slot, &index) in indices.iter().enumerate() {
        if index < package.len()
            && let Some(name) = package.reference(index)?
        {
            motions.push((slot as u16, name.to_owned()));
        }
    }
    Ok(motions)
}

// The world renderer stores red in BL and the green/blue pair on the stack.
fn fog_color(image: &pe::Image, red: u32, green_blue: u32) -> Result<[u8; 3]> {
    let r = image.slice(red, 2)?;
    let gb = image.slice(green_blue, 7)?;
    ensure!(
        r[0] == 0xb3 && gb[..4] == [0x66, 0xc7, 0x44, 0x24],
        "unexpected world fog instructions"
    );
    Ok([r[1], gb[5], gb[6]])
}

fn stack_array(image: &pe::Image, origin: i32, runs: &[(u32, usize, usize)]) -> Result<Vec<u8>> {
    let mut bytes = Vec::new();
    for &(start, count, stride) in runs {
        ensure!(matches!(stride, 7 | 10), "invalid world stack-array stride");
        for index in 0..count {
            let instruction = image.slice(start + (index * stride) as u32, stride)?;
            let displacement = if stride == 10 {
                ensure!(instruction[..2] == [0xc7, 0x85], "expected EBP disp32 MOV");
                pe::word(instruction, 2)? as i32
            } else {
                ensure!(instruction[..2] == [0xc7, 0x45], "expected EBP disp8 MOV");
                i32::from(instruction[2] as i8)
            };
            ensure!(
                displacement == origin + bytes.len() as i32,
                "unordered world stack array"
            );
            bytes.extend_from_slice(&instruction[stride - 4..]);
        }
    }
    Ok(bytes)
}
/// Publish the world entry point only after all referenced owners exist.
fn assemble(
    source: &Source,
    library: &Path,
    script: &crate::script_audio::Script,
    scenes: &BTreeMap<u16, resonance_importer::world_cinematics::SceneRule>,
) -> Result<()> {
    use crate::script_audio::select;
    use resonance_content::{
        field_audio::{FOOTSTEP_EFFECTS, ServiceCue, document as audio},
        music, sound,
    };
    use resonance_importer::authoring::read_json;
    use symphonia_script::NativeCall;
    let music: NativeBindings<music::Definition> = read_json(library, audio::MUSIC)?;
    let speech: NativeBindings<sound::Definition> = read_json(library, audio::SPEECH)?;
    let music = music.iter().map(|(id, _)| id).collect();
    let voices = speech.iter().map(|(id, _)| id).collect();
    let mut selected_effects = BTreeSet::new();
    let dynamic = script.effects(&mut selected_effects)?;
    let effects =
        crate::audio_effects::bind_unused(source, library, selected_effects.iter().copied())?;
    let effects = effects.iter().map(|(id, _)| id).collect();
    if dynamic {
        selected_effects.extend(&effects);
    }
    selected_effects.extend(ServiceCue::ALL.iter().map(|cue| *cue as u32));
    selected_effects.extend(FOOTSTEP_EFFECTS);
    // Travel services emit fixed aliases for Rheairds, ship and portal departure.
    selected_effects.extend(select([Some(24), Some(25), Some(26)], &effects)?);
    let selected_music = select(script.arguments(NativeCall::AudioCommand, 0)?, &music)?;
    let mut selected_voices = select(
        script
            .arguments(NativeCall::PlayVoice, 0)?
            .into_iter()
            .filter(|value| value.is_none_or(|id| id < 0 || (id as u32) >> 16 != 0)),
        &voices,
    )?;
    selected_voices.extend(select(script.voices.iter().copied(), &voices)?);
    let image = source.executable.as_ref();
    resonance_importer::world_definition::publish(
        library,
        selected_music,
        selected_effects,
        selected_voices,
        scenes,
        [
            fog_color(image, 0x4b739b, 0x4b73a1)?,
            fog_color(image, 0x4b757d, 0x4b757f)?,
        ],
    )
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
        assert_eq!(
            world.worlds.iter().map(Vec::len).collect::<Vec<_>>(),
            [108, 108]
        );
        assert_eq!(
            world
                .worlds
                .iter()
                .flatten()
                .filter(|tile| tile.alternate.is_some())
                .count(),
            12
        );
        assert_eq!(world.visuals.native_actors.iter().count(), 29);
        assert_eq!(
            world.visuals.sky_fog_colors,
            [[208, 208, 224], [226, 193, 238]]
        );
        assert!(world.visuals.cinematics.is_empty());
        let cinematics = library
            .document::<NativeBindings<document::Presentation>>(document::cinematics::BINDINGS)?;
        assert_eq!(cinematics.iter().count(), 14);
        for (id, key) in cinematics.iter() {
            let scenes = document::cinematics::capture(&mut snapshot, key, &|| false)?;
            assert_eq!(
                scenes[key].presentation.fog_color,
                (id == 521).then_some([156, 166, 176])
            );
        }
        definition.audio.resolve(&mut snapshot)?;
        Ok(())
    }
}
