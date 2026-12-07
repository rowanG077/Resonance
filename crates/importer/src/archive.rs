//! Steam's 32-bit TOFHDB directory and TLZC resource compression.
use crate::prelude::*;
use std::io::{Read, Seek, SeekFrom};

const HEADER_SIZE: usize = 40;
const RECORD_SIZE: usize = 40;
pub(super) const RESOURCE_LIMIT: u64 = 64 * 1024 * 1024;

#[derive(Clone, Debug)]
pub(crate) struct Entry {
    pub name_hash: u32,
    pub size: u64,
    pub stored_size: u64,
    pub offset: u64,
    /// Some shipped records have garbage after a NUL or an invalid length.
    /// Keep the original field; never use it as an unchecked filesystem path.
    pub extension_bytes: [u8; 10],
    pub extension_length: u8,
    pub indexed: bool,
}

impl Entry {
    pub fn extension(&self) -> &str {
        let raw = &self.extension_bytes[..usize::from(self.extension_length).min(9)];
        let end = raw.iter().position(|&byte| byte == 0).unwrap_or(raw.len());
        std::str::from_utf8(&raw[..end]).unwrap_or("")
    }

    pub fn read(&self, reader: &mut (impl Read + Seek)) -> Result<Vec<u8>> {
        requirements!("Steam resource exceeds 64 MiB" =>
            self.size <= RESOURCE_LIMIT, self.stored_size <= RESOURCE_LIMIT
        );
        reader.seek(SeekFrom::Start(self.offset))?;
        let mut stored = vec![0; usize::try_from(self.stored_size)?];
        reader.read_exact(&mut stored)?;
        if stored.starts_with(b"TLZC") {
            decode_tlzc(&stored, self.size)
        } else {
            requirements!("compressed Steam resource has no TLZC header" =>
                self.size == self.stored_size
            );
            Ok(stored)
        }
    }
}

#[derive(Debug)]
pub(crate) struct Directory {
    /// Physical records include resources omitted from the game's lookup table.
    pub entries: Vec<Entry>,
    pub lookup: BTreeMap<u32, usize>,
}

pub(super) fn u32(bytes: &[u8], offset: usize) -> Result<u32> {
    Ok(u32::from_le_bytes(
        *le::chunk(bytes, offset).context("truncated Steam word")?,
    ))
}

fn u64(bytes: &[u8], offset: usize) -> Result<u64> {
    Ok(u64::from_le_bytes(
        *le::chunk(bytes, offset).context("truncated Steam double word")?,
    ))
}

fn table<const WIDTH: usize>(bytes: &[u8], pointer: usize) -> Result<&[[u8; WIDTH]]> {
    let count = u32(bytes, pointer + 4)? as usize;
    let offset = pointer
        .checked_add(u32(bytes, pointer)? as usize)
        .context("Steam directory offset overflow")?;
    let size = count
        .checked_mul(WIDTH)
        .context("Steam directory size overflow")?;
    requirements!("Steam directory table overlaps its header" => offset >= HEADER_SIZE);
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
        let mut entries = read_rows(rows.iter().enumerate(), |(index, row)| {
            native! { archive row;
                u64 { size: 0, stored_size: 8, offset: 16 };
                check offset.checked_add(stored_size).is_some_and(|end| end <= data_size),
                    "Steam archive record {index} exceeds data file";
                check row[39] == 0, "unsupported Steam archive record flags";
            }
            Ok(Entry {
                name_hash: u32(row, 24)?,
                size,
                stored_size,
                offset,
                extension_bytes: row[28..38].try_into()?,
                extension_length: row[38],
                indexed: false,
            })
        })?;

        let mut lookup = BTreeMap::new();
        let mut previous = None;
        for row in table::<8>(bytes, 8)? {
            native! { archive row;
                hash: u32 @ 0;
                index: offset @ 4;
                check previous.is_none_or(|previous| previous < hash),
                    "unsorted or duplicate Steam lookup hash";
            }
            previous = Some(hash);
            let entry = lookup!(mut entries[index] => "Steam lookup references an absent record")?;
            requirements!("Steam lookup hash disagrees with its record" => entry.name_hash == hash);
            entry.indexed = true;
            lookup.insert(hash, index);
        }
        Ok(Self { entries, lookup })
    }

    pub fn find(&self, name: &str) -> Option<&Entry> {
        self.entries.get(*self.lookup.get(&name_hash(name))?)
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
    native! { archive bytes;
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
    requirements!("incomplete TLZC stream or incorrect expanded length" =>
        status == flate2::Status::StreamEnd,
        decoder.total_in() == (bytes.len() - 24) as u64, decoder.total_out() == expected
    );
    output.truncate(expected as usize);
    Ok(output)
}

#[cfg(test)]
pub(super) mod tests;
