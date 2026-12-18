//! Native field declarations directly into named field mappings and foraging rules.
use crate::{dol, text};
use anyhow::{Context, Result, ensure};
use resonance_content::{
    field::document::{Definition, Key},
    menu_data::FieldForaging,
    resources::NativeBindings,
};
use std::{
    collections::{BTreeMap, BTreeSet},
    fs,
    path::Path,
};

const PHASES: u32 = 0x801e4060;
const COUNT: usize = 547;
const POOLS: [(&str, u32, usize); 6] = [
    ("meat", 0x801f9f40, 5),
    ("fish", 0x801f9f4c, 6),
    ("vegetables", 0x801f9f58, 10),
    ("fruit", 0x801f9f6c, 11),
    ("starches", 0x801f9f84, 6),
    ("other-food", 0x801f9f90, 12),
];

fn source_files(root: &Path) -> Result<BTreeSet<String>> {
    let mut files = BTreeSet::new();
    let directory = root.join("disc1/files/MAP");
    for entry in fs::read_dir(&directory)
        .with_context(|| format!("read field sources {}", directory.display()))?
    {
        let entry = entry?;
        ensure!(
            entry.file_type()?.is_file(),
            "non-file in GameCube MAP directory"
        );
        let name = entry
            .file_name()
            .into_string()
            .map_err(|_| anyhow::anyhow!("non-UTF8 field source name"))?;
        let name = name.to_ascii_lowercase();
        ensure!(files.insert(name.clone()), "ambiguous field source {name}");
    }
    Ok(files)
}

fn choices(selector: u8) -> Result<&'static [usize]> {
    Ok(match selector {
        0 => &[],
        1 => &[0],
        2 => &[1],
        3 => &[2],
        4 => &[0, 2],
        5 => &[3, 2],
        6 => &[3],
        7 => &[0, 3],
        8 => &[4],
        9 => &[0, 4],
        10 => &[5, 4],
        11 => &[5],
        12 => &[0, 1, 2, 3, 4, 5],
        13 => &[0, 3, 2],
        _ => anyhow::bail!("unknown Item Finder selector {selector}"),
    })
}

fn convert(
    exe: &[u8],
    files: &BTreeSet<String>,
) -> Result<(NativeBindings<Definition>, FieldForaging)> {
    let mut fields = BTreeMap::new();
    let mut names = BTreeSet::new();
    let mut selected_fields = BTreeMap::new();
    for (id, row) in dol::slice(exe, PHASES, COUNT * 24)?
        .as_chunks::<24>()
        .0
        .iter()
        .enumerate()
    {
        let pointer = dol::u32(row, 0)?;
        if pointer == 0 {
            continue;
        }
        let resource = text::string(exe, pointer)?;
        ensure!(
            !resource.is_empty()
                && !resource.contains(['/', '\\'])
                && resource != "."
                && resource != "..",
            "invalid native field resource {resource:?} for ID {id}"
        );
        if !files.contains(&resource.to_ascii_lowercase()) {
            continue;
        }
        let name = crate::field_core::field_name(id);
        ensure!(names.insert(name.clone()), "duplicate field name {name}");
        let key = Key::new(format!("fields/{name}"))?;
        fields.insert(id as u32, key.clone());
        let selected = choices(row[4] >> 4).with_context(|| format!("field {id}"))?;
        if !selected.is_empty() {
            selected_fields.insert(
                key,
                selected
                    .iter()
                    .map(|&index| POOLS[index].0.to_owned())
                    .collect(),
            );
        }
    }
    let pools = POOLS
        .into_iter()
        .map(|(name, address, count)| {
            let values = dol::slice(exe, address, count * 2)?
                .as_chunks::<2>()
                .0
                .iter()
                .map(|row| {
                    let id = dol::u16(row, 0)?;
                    crate::items::source_key(u32::from(id))
                })
                .collect::<Result<Vec<_>>>()?;
            Ok((name.to_owned(), values))
        })
        .collect::<Result<BTreeMap<_, _>>>()?;
    Ok((
        NativeBindings::new(fields)?,
        FieldForaging {
            pools,
            fields: selected_fields,
        },
    ))
}

pub fn cook(root: &Path, library: &Path) -> Result<Vec<u32>> {
    let mapping_path = library.join("bindings/fields.jsonc");
    let forage_path = library.join("game/foraging.jsonc");
    let executable = root.join("disc1/sys/main.dol");
    let exe = fs::read(&executable)
        .with_context(|| format!("read GameCube executable {}", executable.display()))?;
    let files = source_files(root)?;
    let (mappings, foraging) = convert(&exe, &files)?;
    let selected = mappings.iter().map(|(id, _)| id).collect();
    crate::output::json(&mapping_path, &mappings)?;
    crate::output::json(&forage_path, &foraging)?;
    Ok(selected)
}
