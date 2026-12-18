//! Scoped native sources for field-only party models.
use crate::{
    character_models, field_core, field_npc_models, native_archive::read_named, text, world_gpl,
};
use anyhow::{Context, Result, ensure};
use std::{
    fs::{self, File},
    io::{Read, Seek, SeekFrom},
    path::Path,
};
use symphonia_constants::FieldModelId;

fn wing_source(extracted: &Path, exe: &[u8]) -> Result<Vec<u8>> {
    let name = character_models::inline_name(exe, 0x8017_e52c, 16)?;
    read_named(&extracted.join("disc1/files"), &name)
}

/// Native wing joint IDs for field-local motion bindings.
pub(crate) fn wing_animation_bindings(extracted: &Path, exe: &[u8]) -> Result<Vec<(u16, String)>> {
    let wings = wing_source(extracted, exe)?;
    let body = field_core::optional_section(&wings, 0)?.context("wing body is missing")?;
    world_gpl::animation_bindings(body)
}

fn sheena_source(extracted: &Path, exe: &[u8]) -> Result<Vec<u8>> {
    // Resource 0x0002_010b is member 267 of the second resource group.
    let filename = text::pointer(exe, 0x801f_86c4)?;
    ensure!(
        !filename.contains(['/', '\\']),
        "invalid native group filename"
    );
    let path = extracted
        .join("disc1/files")
        .join(filename.to_ascii_lowercase());
    let mut archive = File::open(&path).with_context(|| format!("open {}", path.display()))?;
    let length = archive.metadata()?.len();
    let mut word = [0; 4];
    archive.read_exact(&mut word)?;
    let count = u32::from_be_bytes(word);
    ensure!(
        count > 267 && 4 + u64::from(count) * 8 <= length,
        "invalid native resource group"
    );
    archive.seek(SeekFrom::Start(4 + 267 * 8))?;
    let mut entry = [0; 8];
    archive.read_exact(&mut entry)?;
    let start = u64::from(u32::from_be_bytes(entry[..4].try_into()?));
    let size = u64::from(u32::from_be_bytes(entry[4..].try_into()?));
    ensure!(
        start >= 4 + u64::from(count) * 8 && size > 0 && start + size <= length,
        "Sheena field model exceeds resource group"
    );
    ensure!(
        size <= 16 * 1024 * 1024,
        "Sheena field model is unexpectedly large"
    );
    archive.seek(SeekFrom::Start(start))?;
    let mut bytes = vec![0; size as usize];
    archive.read_exact(&mut bytes)?;
    Ok(bytes)
}

/// `selected` accepts `"wings"` or `"sheena"` for a focused conversion.
pub fn cook(extracted: &Path, library: &Path, selected: Option<&str>) -> Result<()> {
    ensure!(
        matches!(selected, None | Some("wings" | "sheena")),
        "unknown character attachment"
    );
    let exe = fs::read(extracted.join("disc1/sys/main.dol"))?;
    if selected.is_none_or(|name| name == "wings") {
        let wings = wing_source(extracted, &exe)?;
        field_npc_models::convert_named(library, FieldModelId::ColetteWingsId131428, &wings)?;
    }
    if selected.is_none_or(|name| name == "sheena") {
        let sheena = sheena_source(extracted, &exe)?;
        field_npc_models::convert_named(library, FieldModelId::SheenaAlternateField, &sheena)?;
    }
    Ok(())
}
