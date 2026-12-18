//! Native figurine names directly into the editable Figure Collection catalogue.
use crate::{dol, output, text};
use anyhow::{Context, Result, ensure};
use resonance_content::figurine::{self, FIGURINE_COUNT, Figurine};
use std::fs;
use symphonia_constants::FigurineId;

const RECORDS: u32 = 0x8022_80c0;
const TITLE: u32 = 0x8019_d6f4;
const STRIDE: usize = 80;

pub fn cook(destination: &crate::Destination) -> Result<()> {
    let extracted = destination.extraction()?;
    let exe = fs::read(extracted.join("disc1/sys/main.dol"))?;
    let title = text::pointer(&exe, TITLE)?;
    let bindings = crate::authoring::native_bindings::<Figurine, FigurineId>()?;
    let records = dol::slice(&exe, RECORDS, FIGURINE_COUNT * STRIDE)?
        .as_chunks::<STRIDE>()
        .0
        .iter()
        .enumerate()
        .map(|(id, row)| {
            let name = text::string(&exe, dol::u32(row, 0)?)
                .with_context(|| format!("figurine {id} has no name"))?;
            let resource = dol::u32(row, 8)?;
            ensure!(resource < 0x8000_0000, "figurine {id} has no native model");
            let key = bindings.target(u32::try_from(id)?)?.clone();
            let path = key.as_str().strip_prefix("figurines/").unwrap();
            let record = Figurine {
                number: u16::try_from(id + 1)?,
                name,
                preview: resonance_content::model_preview::Key::new(format!(
                    "models/previews/figurines/{path}"
                ))?,
            };
            Ok((key, record))
        })
        .collect::<Result<Vec<_>>>()?;
    output::Publication::default().family(records)?.write(
        destination,
        [
            output::json_file("game/menu/figurines.jsonc", &figurine::Labels { title })?,
            output::json_file(figurine::BINDINGS, &bindings)?,
        ],
    )
}
