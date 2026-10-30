//! Offset-table members used by native world and actor packages.
use crate::dol;
use anyhow::{Context, Result, ensure};
use std::{
    fs,
    path::{Path, PathBuf},
};

pub(crate) fn read_named(directory: &Path, filename: &str) -> Result<Vec<u8>> {
    ensure!(
        !filename.contains(['/', '\\']),
        "invalid native resource name {filename}"
    );
    let file = path(directory, filename)?.ok_or_else(|| {
        std::io::Error::new(
            std::io::ErrorKind::NotFound,
            format!("missing native resource {filename}"),
        )
    })?;
    fs::read(file).with_context(|| format!("read native resource {filename}"))
}

pub(crate) fn path(files: &Path, name: &str) -> Result<Option<PathBuf>> {
    let mut path = files.to_path_buf();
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
                found = Some(entry.path());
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

pub(crate) fn member(bytes: &[u8], index: usize, expected: usize) -> Result<Option<&[u8]>> {
    let count = dol::u32(bytes, 0)? as usize;
    ensure!(
        count == expected && index < count,
        "unexpected native archive"
    );
    let offsets = (0..count)
        .map(|slot| dol::u32(bytes, 4 + slot * 4).map(|at| at as usize))
        .collect::<Result<Vec<_>>>()?;
    let start = offsets[index];
    if start == 0 {
        return Ok(None);
    }
    let end = offsets
        .into_iter()
        .filter(|&offset| offset > start)
        .min()
        .unwrap_or(bytes.len());
    ensure!(start >= 4 + count * 4, "archive member overlaps directory");
    Ok(Some(
        bytes
            .get(start..end)
            .context("archive member exceeds file")?,
    ))
}
