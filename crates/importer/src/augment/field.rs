//! The shared sprite UVs and timings match. Only the artwork needs replacing.
use crate::prelude::*;
use crate::{compression, field_settings};

pub(super) fn install(
    source: &mut super::Disc,
    _: output::Inputs<'_>,
    output: &Path,
) -> Result<usize> {
    let effects = compression::cabinet(&source.read("effect.cab")?)?;
    let sand = source.read("sand.tpl")?;
    write_atlas(output, "dust", &sand, 0)?;
    let mut count = 1;
    for (index, role) in field_settings::ATLASES.into_iter().enumerate() {
        // Steam doubles the emote resolution and adds a rising light bulb.
        if role != "emotes" {
            write_atlas(output, role, &effects, index)?;
            count += 1;
        }
    }
    Ok(count)
}

fn write_atlas(output: &Path, role: &str, tpl: &[u8], index: usize) -> Result<()> {
    let bytes = super::lossless_texture(tpl, index)?;
    output.save_bytes(field_settings::path(role), &bytes)
}
