//! Steam's 32-bit TOFHDB directory and TLZC resource compression.
use crate::prelude::*;
use std::io::{Read, Seek, SeekFrom};

const HEADER_SIZE: usize = 40;
const RECORD_SIZE: usize = 40;
pub(super) const RESOURCE_LIMIT: u64 = 64 * 1024 * 1024;

#[derive(Clone, Debug)]
pub(crate) struct Entry {
    size: u64,
    stored_size: u64,
    offset: u64,
    /// Some shipped records have garbage after a NUL or an invalid length.
    /// Keep the original field; never use it as an unchecked filesystem path.
    extension_bytes: [u8; 10],
    extension_length: u8,
}

impl Entry {
    pub fn extension(&self) -> &str {
        let raw = &self.extension_bytes[..usize::from(self.extension_length).min(9)];
        let end = raw.iter().position(|&byte| byte == 0).unwrap_or(raw.len());
        std::str::from_utf8(&raw[..end]).unwrap_or("")
    }

    pub fn read(&self, reader: &mut (impl Read + Seek)) -> Result<Vec<u8>> {
        (self.size <= RESOURCE_LIMIT && self.stored_size <= RESOURCE_LIMIT)
            .require("Steam resource exceeds 64 MiB")?;
        reader.seek(SeekFrom::Start(self.offset))?;
        let mut stored = vec![0; usize::try_from(self.stored_size)?];
        reader.read_exact(&mut stored)?;
        if stored.starts_with(b"TLZC") {
            decode_tlzc(&stored, self.size)
        } else {
            (self.size == self.stored_size)
                .require("compressed Steam resource has no TLZC header")?;
            Ok(stored)
        }
    }
}

#[derive(Debug)]
pub(crate) struct Directory {
    /// Physical records include resources omitted from the game's lookup table.
    entries: Vec<Entry>,
    /// The native lookup is already sorted. Retain the compact pair table
    /// and binary-search it directly, keeping physical slot IDs intact.
    lookup: Vec<(u32, u32)>,
}

fn table<const WIDTH: usize>(bytes: &[u8], pointer: usize) -> Result<&[[u8; WIDTH]]> {
    let count = word(bytes, pointer + 4)? as usize;
    let offset = pointer
        .checked_add(word(bytes, pointer)? as usize)
        .context("Steam directory offset overflow")?;
    let size = count
        .checked_mul(WIDTH)
        .context("Steam directory size overflow")?;
    (offset >= HEADER_SIZE).require("Steam directory table overlaps its header")?;
    bytes
        .get(offset..)
        .and_then(|b| b.get(..size))
        .map(|table| table.as_chunks::<WIDTH>().0)
        .context("truncated Steam directory table")
}

impl Directory {
    pub fn parse(bytes: &[u8], data_size: u64) -> Result<Self> {
        native! { check bytes.len() >= HEADER_SIZE, "truncated Steam archive header";
            check bytes[16..24] == [0; 8] && bytes[32..40] == [0; 8],
                "unsupported Steam virtual archive tables";
        }
        let rows = table::<RECORD_SIZE>(bytes, 24)?;
        let entries = read_rows(rows.iter().enumerate(), |(index, row)| {
            native! { le row;
                u64 { size: 0, stored_size: 8, offset: 16 };
                check offset.checked_add(stored_size).is_some_and(|end| end <= data_size),
                    "Steam archive record {index} exceeds data file";
                check row[39] == 0, "unsupported Steam archive record flags";
            }
            Ok(Entry {
                size,
                stored_size,
                offset,
                extension_bytes: row[28..38].try_into()?,
                extension_length: row[38],
            })
        })?;

        let mut previous = None;
        let lookup = read_rows(table::<8>(bytes, 8)?, |row| {
            native! { le row;
                u32 { hash: 0, index: 4 };
                check previous.is_none_or(|previous| previous < hash),
                    "unsorted or duplicate Steam lookup hash";
            }
            previous = Some(hash);
            let record =
                lookup!(rows[index as usize] => "Steam lookup references an absent record")?;
            (word(record, 24)? == hash).require("Steam lookup hash disagrees with its record")?;
            Ok((hash, index))
        })?;
        Ok(Self { entries, lookup })
    }

    pub fn find(&self, name: &str) -> Option<&Entry> {
        let key = self
            .lookup
            .binary_search_by_key(&name_hash(name), |entry| entry.0)
            .ok()?;
        self.entries.get(self.lookup[key].1 as usize)
    }
}

/// The original lookup hashes an uppercase basename, including its extension.
pub fn name_hash(name: &str) -> u32 {
    name.bytes().fold(0_u32, |hash, byte| {
        hash ^ u32::from(byte.to_ascii_uppercase())
            .wrapping_add(hash.wrapping_shl(6))
            .wrapping_add(hash >> 2)
            .wrapping_add(0x9e37_79b9)
    })
}

fn decode_tlzc(bytes: &[u8], expected: u64) -> Result<Vec<u8>> {
    native! { le bytes;
        check bytes.len() >= 24, "truncated TLZC header";
        check bytes[..8] == *b"TLZC\x01\x02\0\0", "unsupported TLZC compression method or version";
        stored: offset @ 8 => stored == bytes.len(), "TLZC stored length mismatch";
        flags: u64 @ 16 => flags == 0, "unsupported TLZC flags";
        expanded: u32 @ 12 => u64::from(expanded) == expected && expected <= RESOURCE_LIMIT,
            "TLZC expanded length mismatch or limit exceeded";
    }
    let mut output = vec![0; usize::try_from(expected)? + 1];
    let mut decoder = flate2::Decompress::new(false);
    let status = decoder.decompress(&bytes[24..], &mut output, flate2::FlushDecompress::Finish)?;
    (status == flate2::Status::StreamEnd
        && decoder.total_in() == (bytes.len() - 24) as u64
        && decoder.total_out() == expected)
        .require("incomplete TLZC stream or incorrect expanded length")?;
    output.truncate(expected as usize);
    Ok(output)
}

#[cfg(test)]
pub(super) mod tests;
