//! Check ZIP integrity and mod metadata without extracting any files.
use crate::error::{Result, bad, fail};
use crate::model::UploadLimits;
use axum::http::StatusCode;
use resonance_formats::{MANIFEST, MANIFEST_LIMIT, Manifest, PackageInventory, README};
use std::io::{Read, Seek, SeekFrom};

#[derive(Debug)]
pub struct ValidatedArchive {
    pub expanded: u64,
    pub entries: usize,
    pub manifest: Manifest,
}

// ZipArchive indexes entries by decoded name, silently replacing duplicates.
// Check for a remaining central file header after the indexed count. ZIP64
// and streamed archives use the same fixed header and three variable lengths.
fn has_duplicate_names(zip: zip::ZipArchive<impl Read + Seek>) -> std::io::Result<bool> {
    let start = zip.central_directory_start();
    let entries = zip.len();
    let mut reader = zip.into_inner();
    reader.seek(SeekFrom::Start(start))?;
    for _ in 0..entries {
        let mut header = [0; 46];
        reader.read_exact(&mut header)?;
        // Filename, extra fields and comment lengths in the central header.
        let skip = header[28..34]
            .as_chunks::<2>()
            .0
            .iter()
            .map(|&len| i64::from(u16::from_le_bytes(len)))
            .sum();
        reader.seek_relative(skip)?;
    }
    let mut signature = [0; 4];
    reader.read_exact(&mut signature)?;
    Ok(signature == *b"PK\x01\x02")
}

pub fn validate(mut reader: impl Read + Seek, limits: UploadLimits) -> Result<ValidatedArchive> {
    limits.check_size(reader.seek(SeekFrom::End(0))?)?;
    reader.rewind()?;
    let mut zip = zip::ZipArchive::new(reader).map_err(|_| bad("Upload a valid ZIP archive."))?;
    let entries = zip.len();
    if entries > limits.entries() {
        return Err(bad(format!(
            "Your archive may contain at most {} ZIP entries.",
            limits.entries()
        )));
    }
    let manifest_index = zip
        .index_for_name(MANIFEST)
        .ok_or_else(|| bad(format!("Include {MANIFEST} at the root of the ZIP.")))?;
    if zip.index_for_name(README).is_none() {
        return Err(bad(format!("Include {README} at the root of the ZIP.")));
    }
    let mut bytes = Vec::new();
    let mut expanded = 0u64;
    let mut inventory = PackageInventory::default();
    for i in 0..entries {
        let file = zip
            .by_index(i)
            .map_err(|_| bad("Unsupported, encrypted or invalid ZIP entry."))?;
        if file.is_symlink() {
            return Err(bad("Remove symbolic links from the ZIP."));
        }
        let path = file.name().strip_suffix('/').unwrap_or(file.name());
        inventory
            .insert(path, file.is_dir())
            .map_err(|error| bad(format!("{error:#}")))?;
        let size = file.size();
        expanded = expanded
            .checked_add(size)
            .filter(|total| *total <= limits.expanded_bytes())
            .ok_or_else(|| {
                fail(
                    StatusCode::PAYLOAD_TOO_LARGE,
                    format!(
                        "Your expanded file limit is {} MiB. Request a higher limit before uploading this archive.",
                        limits.expanded_mib
                    ),
                )
            })?;
        // Reading to EOF verifies decompression and CRCs. Bound the read even
        // when an entry understates its expanded size.
        let mut data = file.take(size + 1);
        let copied = if i == manifest_index {
            if size > MANIFEST_LIMIT as u64 {
                return Err(bad(format!("{MANIFEST} exceeds {MANIFEST_LIMIT} bytes.")));
            }
            std::io::copy(&mut data, &mut bytes)
        } else {
            std::io::copy(&mut data, &mut std::io::sink())
        }
        .map_err(|_| bad("The ZIP contains corrupt data."))?;
        if copied != size {
            return Err(bad("ZIP entry size does not match its data."));
        }
    }
    if has_duplicate_names(zip).map_err(|_| bad("Invalid ZIP directory."))? {
        return Err(bad("Remove duplicate filenames from the ZIP."));
    }
    let manifest =
        Manifest::parse(&bytes).map_err(|error| bad(format!("Invalid {MANIFEST}. {error:#}")))?;
    Ok(ValidatedArchive {
        expanded,
        entries,
        manifest,
    })
}
