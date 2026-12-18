//! Shared wing effects used by the Tower of Salvation field event.
use crate::field_npc_models;
use anyhow::Result;
use std::{fs, path::Path};
use symphonia_constants::FieldModelId;

/// Convert the three shared wing models requested by field 0184.
pub fn cook(extracted: &Path, library: &Path) -> Result<()> {
    let exe = fs::read(extracted.join("disc1/sys/main.dol"))?;
    let bank = field_npc_models::native_bank(extracted, &exe)?;
    for id in [
        FieldModelId::PinkSparkleWings2,
        FieldModelId::PurpleWings1,
        FieldModelId::PurpleWings2,
    ] {
        let source = field_npc_models::member(&bank, id.raw())?;
        field_npc_models::convert_named(library, id, source)?;
    }
    Ok(())
}
