//! Offset-table members used by native world and actor packages.
use crate::dol;
use anyhow::{Context, Result, ensure};
use std::{
    fs,
    path::{Path, PathBuf},
};

pub(crate) fn path(files: &Path, name: &str) -> Result<Option<PathBuf>> {
    let mut path = crate::output::checked(files)?;
    for component in name.split('/') {
        ensure!(
            !component.is_empty()
                && component != "."
                && component != ".."
                && !component.contains(char::from(92)),
            "invalid native resource path {name}"
        );
        let mut found = None;
        for entry in fs::read_dir(&path)? {
            let entry = entry?;
            if component.eq_ignore_ascii_case(&entry.file_name().to_string_lossy()) {
                ensure!(found.is_none(), "ambiguous native resource path {name}");
                found = Some(crate::output::checked(&entry.path())?);
            }
        }
        let Some(next) = found else {
            return Ok(None);
        };
        path = next;
    }
    ensure!(
        fs::metadata(&path)?.is_file(),
        "native resource is not a file: {}",
        path.display()
    );
    Ok(Some(path))
}

/// The resource-group banks (including SKT) store offset/length pairs.
/// A zero-length slot has no independent payload; its caller decides how it is used.
pub(crate) fn group_member(bytes: &[u8], index: usize) -> Result<Option<&[u8]>> {
    let count = dol::u32(bytes, 0)? as usize;
    ensure!(
        index < count && count <= (bytes.len() - 4) / 8,
        "invalid resource bank directory"
    );
    let directory_end = 4 + count * 8;
    let entry = 4 + index * 8;
    let start = dol::u32(bytes, entry)? as usize;
    let size = dol::u32(bytes, entry + 4)? as usize;
    if size == 0 {
        return Ok(None);
    }
    ensure!(start >= directory_end, "resource member overlaps directory");
    let end = start
        .checked_add(size)
        .context("resource member size overflow")?;
    Ok(Some(
        bytes
            .get(start..end)
            .context("resource member exceeds bank")?,
    ))
}

/// Native directories can be aliased and unordered. The next distinct
/// pointer, not the next directory entry, ends the selected member.
fn next_offset(directory: &[u8], start: usize) -> Option<usize> {
    directory
        .as_chunks::<4>()
        .0
        .iter()
        .map(|&raw| u32::from_be_bytes(raw) as usize)
        .filter(|&offset| offset > start)
        .min()
}

/// Battle packages have a fixed-size directory and may contain unrelated
/// pointers outside the package. Only in-file pointers bound the payload.
pub(crate) fn battle_member<'a>(
    package: &'a [u8],
    field: usize,
    directory: std::ops::Range<usize>,
    invalid: &'static str,
) -> Result<Option<&'a [u8]>> {
    let start = dol::u32(package, field)? as usize;
    if start == 0 {
        return Ok(None);
    }
    ensure!((directory.end..package.len()).contains(&start), invalid);
    let end = next_offset(&package[directory], start).unwrap_or(package.len());
    Ok(Some(&package[start..end.min(package.len())]))
}

pub(crate) fn member(bytes: &[u8], index: usize, expected: usize) -> Result<Option<&[u8]>> {
    let count = dol::u32(bytes, 0)? as usize;
    ensure!(
        count == expected && index < count,
        "unexpected native archive"
    );
    ensure!(count <= (bytes.len() - 4) / 4, "truncated executable word");
    let start = dol::u32(bytes, 4 + index * 4)? as usize;
    if start == 0 {
        return Ok(None);
    }
    let end = next_offset(&bytes[4..4 + count * 4], start).unwrap_or(bytes.len());
    ensure!(start >= 4 + count * 4, "archive member overlaps directory");
    Ok(Some(
        bytes
            .get(start..end)
            .context("archive member exceeds file")?,
    ))
}
