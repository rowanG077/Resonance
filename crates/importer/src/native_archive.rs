//! Offset-table members used by native world and actor packages.
use crate::prelude::*;
use std::{fs, path::PathBuf};

pub(crate) fn path(files: &Path, name: &str) -> Result<Option<PathBuf>> {
    let mut path = output::checked(files)?;
    for component in name.split('/') {
        (!component.is_empty()
            && component != "."
            && component != ".."
            && !component.contains(char::from(92)))
        .require_with(|| format!("invalid native resource path {name}"))?;
        let mut found = None;
        for entry in fs::read_dir(&path)? {
            let entry = entry?;
            if component.eq_ignore_ascii_case(&entry.file_name().to_string_lossy()) {
                found
                    .is_none()
                    .require_with(|| format!("ambiguous native resource path {name}"))?;
                found = Some(output::checked(&entry.path())?);
            }
        }
        let Some(next) = found else {
            return Ok(None);
        };
        path = next;
    }
    fs::metadata(&path)?
        .is_file()
        .require_with(|| format!("native resource is not a file: {}", path.display()))?;
    Ok(Some(path))
}

/// The resource-group banks (including SKT) store offset/length pairs.
/// A zero-length slot has no independent payload; its caller decides how it is used.
pub(crate) fn group_member(bytes: &[u8], index: usize) -> Result<Option<&[u8]>> {
    native!(be bytes; count: offset @ 0 =>
        index < count && count <= (bytes.len() - 4) / 8, "invalid resource bank directory");
    let directory_end = 4 + count * 8;
    let entry = 4 + index * 8;
    native!(be bytes; offset { start: entry, size: entry + 4 });
    if size == 0 {
        return Ok(None);
    }
    (start >= directory_end).require("resource member overlaps directory")?;
    let end = start
        .checked_add(size)
        .context("resource member size overflow")?;
    Ok(Some(
        lookup!(bytes[start..end] => "resource member exceeds bank")?,
    ))
}

/// Native directories can be aliased and unordered. The next distinct
/// pointer, not the next directory entry, ends the selected member.
pub(crate) fn next_offset(
    directory: &[u8],
    start: usize,
    word: fn([u8; 4]) -> u32,
) -> Option<usize> {
    directory
        .as_chunks::<4>()
        .0
        .iter()
        .map(|&raw| word(raw) as usize)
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
    (directory.end..package.len())
        .contains(&start)
        .require(invalid)?;
    let end = next_offset(&package[directory], start, u32::from_be_bytes).unwrap_or(package.len());
    Ok(Some(&package[start..end.min(package.len())]))
}

pub(crate) fn member(bytes: &[u8], index: usize, expected: usize) -> Result<Option<&[u8]>> {
    native! { be bytes;
        count: offset @ 0;
        check count == expected && index < count, "unexpected native archive";
        check count <= (bytes.len() - 4) / 4, "truncated executable word";
        start: offset @ 4 + index * 4;
    }
    if start == 0 {
        return Ok(None);
    }
    let end =
        next_offset(&bytes[4..4 + count * 4], start, u32::from_be_bytes).unwrap_or(bytes.len());
    (start >= 4 + count * 4).require("archive member overlaps directory")?;
    Ok(Some(
        lookup!(bytes[start..end] => "archive member exceeds file")?,
    ))
}
