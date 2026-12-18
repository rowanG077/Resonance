//! Native name editor labels and keyboard to the final editable JSON file.
use crate::text;
use anyhow::Result;
use resonance_content::menu_data::RenameData;
use std::{fs, path::Path};

pub fn cook(extracted: &Path, library: &Path) -> Result<()> {
    let exe = fs::read(extracted.join("disc1/sys/main.dol"))?;
    let [heading, delete, default, confirm, restore, cancel] = text::table(&exe, 0x8019d3e8)?;
    let document = RenameData {
        defaults: text::table::<9>(&exe, 0x8019d400)?
            .into_iter()
            .enumerate()
            .map(|(index, name)| Ok((crate::characters::source_key(index as u32 + 1)?, name)))
            .collect::<Result<_>>()?,
        keyboard: text::pointer(&exe, 0x8035cf68)?,
        heading,
        delete,
        default,
        commands: [confirm, restore, cancel],
    };
    document.validate()?;
    crate::output::json(
        &library.join(resonance_content::menu_data::RENAME_PATH),
        &document,
    )
}
