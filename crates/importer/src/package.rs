//! Read the little-endian member directory of a Steam PAC.
use super::{archive::u32, pe};
use anyhow::{Context, Result, ensure};
use std::borrow::Cow;

/// Resident packages own the decoded file. Nested directories borrow a member.
pub type Resident = Package<'static>;

pub struct Package<'a> {
    bytes: Cow<'a, [u8]>,
    count: usize,
    // A PAC can contain absent, aliased or out-of-order members.
    boundaries: Vec<usize>,
}

impl<'a> Package<'a> {
    pub fn parse(data: impl Into<Cow<'a, [u8]>>) -> Result<Self> {
        let data = data.into();
        let bytes = data.as_ref();
        let count = u32(bytes, 0)? as usize;
        ensure!(
            (1..=65536).contains(&count),
            "invalid Steam package member count"
        );
        let end = 4 + count * 4;
        let table = bytes
            .get(4..end)
            .context("truncated Steam package directory")?;
        let offsets = table.as_chunks::<4>().0;
        let mut boundaries = Vec::with_capacity(count + 1);
        for &raw in offsets {
            let offset = u32::from_le_bytes(raw) as usize;
            if offset != 0 {
                ensure!(
                    (end..bytes.len()).contains(&offset),
                    "Steam package member overlaps directory or exceeds file"
                );
                boundaries.push(offset);
            }
        }
        boundaries.push(bytes.len());
        boundaries.sort_unstable();
        boundaries.dedup();
        Ok(Self {
            bytes: data,
            count,
            boundaries,
        })
    }

    pub fn len(&self) -> usize {
        self.count
    }

    pub fn reference(&self, index: usize) -> Result<Option<&str>> {
        self.member(index)?
            .map(|bytes| {
                let end = bytes
                    .iter()
                    .position(|&b| b == 0)
                    .context("unterminated PAC reference")?;
                ensure!(
                    bytes[end..].iter().all(|&b| b == 0 || b == 0xfe),
                    "unexpected bytes after PAC reference"
                );
                let name = std::str::from_utf8(&bytes[..end])?;
                crate::source::validate_name(name)?;
                Ok(name)
            })
            .transpose()
    }

    pub fn data(&self, index: usize, missing: &'static str) -> Result<&[u8]> {
        self.member(index)?.context(missing)
    }

    pub fn name(&self, index: usize, missing: &'static str) -> Result<&str> {
        self.reference(index)?.context(missing)
    }

    pub fn nested(&self, index: usize, missing: &'static str) -> Result<Package<'_>> {
        Package::parse(self.data(index, missing)?)
    }

    pub fn member(&self, index: usize) -> Result<Option<&[u8]>> {
        ensure!(
            index < self.count,
            "Steam package member index exceeds directory"
        );
        let bytes = self.bytes.as_ref();
        let start = u32(bytes, 4 + index * 4)? as usize;
        if start == 0 {
            return Ok(None);
        }
        let end = self.boundaries[self.boundaries.partition_point(|&at| at <= start)];
        Ok(Some(&bytes[start..end]))
    }
}

/// Scene files contain an unordered, fixed-size table of absolute pointers.
pub(crate) fn scene_member(bytes: &[u8], field: usize) -> Result<Option<&[u8]>> {
    ensure!(
        bytes.len() >= 0x1b0 && (4..0x1b0).contains(&field) && field.is_multiple_of(4),
        "invalid scene pointer directory"
    );
    let start = pe::word(bytes, field)? as usize;
    if start == 0 {
        return Ok(None);
    }
    ensure!(
        (0x1b0..bytes.len()).contains(&start),
        "scene member pointer exceeds package"
    );
    let end = bytes[4..0x1b0]
        .as_chunks::<4>()
        .0
        .iter()
        .map(|&raw| u32::from_le_bytes(raw) as usize)
        .filter(|&at| at > start)
        .min()
        .unwrap_or(bytes.len());
    Ok(Some(
        bytes
            .get(start..end)
            .context("scene member exceeds package")?,
    ))
}

pub(crate) fn scene_reference(bytes: &[u8], field: usize) -> Result<Option<&str>> {
    scene_member(bytes, field)?
        .map(|bytes| pe::string(bytes, 0))
        .transpose()
}

/// DPDF filename pointers are relative to each pointer's own position.
pub(crate) fn dependencies(bytes: &[u8]) -> Result<Vec<String>> {
    ensure!(
        bytes.get(..4) == Some(b"DPDF"),
        "missing Steam dependency directory"
    );
    let table = 4usize
        .checked_add(u32(bytes, 4)? as usize)
        .context("dependency table overflow")?;
    let count = u32(bytes, 8)? as usize;
    ensure!(
        table >= 12 && count <= 65536,
        "invalid dependency directory"
    );
    let end = table
        .checked_add(count * 4)
        .context("dependency directory overflow")?;
    bytes
        .get(table..end)
        .context("truncated dependency directory")?
        .as_chunks::<4>()
        .0
        .iter()
        .enumerate()
        .map(|(index, &raw)| {
            let pointer = table + index * 4;
            let at = pointer
                .checked_add(u32::from_le_bytes(raw) as usize)
                .context("dependency name overflow")?;
            ensure!(at >= end, "dependency name overlaps directory");
            let name = crate::pe::string(bytes, at)?;
            crate::source::validate_name(name)?;
            Ok(name.to_owned())
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn retains_absent_aliased_unordered_and_inline_members() -> Result<()> {
        let mut bytes = Vec::new();
        for v in [4u32, 32, 20, 32, 0] {
            bytes.extend(v.to_le_bytes());
        }
        bytes.extend(b"room.bin\0\0\xfe\xfe");
        bytes.extend([1, 0, 0, 0, 20, 0, 0, 0]);
        let p = Package::parse(&bytes)?;
        assert_eq!(p.member(1)?, Some(b"room.bin\0\0\xfe\xfe".as_slice()));
        assert_eq!(p.member(0)?, p.member(2)?);
        assert_eq!(p.member(3)?, None);
        assert!(p.member(4).is_err());
        bytes[4..8].copy_from_slice(&8u32.to_le_bytes());
        assert!(Package::parse(&bytes).is_err());
        Ok(())
    }
    #[test]
    fn rejects_invalid_package_directories() {
        for b in [
            vec![],
            vec![0; 4],
            vec![255; 4],
            [1u32.to_le_bytes(), 8u32.to_le_bytes()].concat(),
        ] {
            assert!(Package::parse(&b).is_err());
        }
    }
}
