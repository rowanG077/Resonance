//! Read one original enemy package without building a whole source inventory.
use crate::{compression, dol};
use anyhow::{Context, Result, ensure};
use resonance_content::library::StreamReader;
use std::{
    fs::File,
    io::{Read, Seek, SeekFrom},
    ops::Range,
    path::Path,
};

pub(crate) struct EnemyPackages {
    file: StreamReader,
    pub(crate) usual: Vec<u8>,
    directory: Range<usize>,
}

impl EnemyPackages {
    pub(crate) fn open(extracted: &Path) -> Result<Self> {
        let usual = std::fs::read(extracted.join("files/BTL/BTLusual.dat"))?;
        let count = dol::u32(&usual, 0)? as usize;
        ensure!(count > 10, "enemy directory is absent");
        let start = dol::u32(&usual, 4 + 10 * 4)? as usize;
        let end = dol::u32(&usual, 4 + 11 * 4)? as usize;
        let directory = start..end;
        usual
            .get(directory.clone())
            .context("invalid enemy directory")?;
        Ok(Self {
            file: StreamReader::new(File::open(extracted.join("files/BTL/BTLenemy.dat"))?)?,
            usual,
            directory,
        })
    }

    pub(crate) fn read(&self, id: u8) -> Result<Vec<u8>> {
        let mut file = self.file.clone();
        let directory = &self.usual[self.directory.clone()];
        let slot = usize::from(id) * 4;
        let first = dol::u32(directory, slot)? as u64;
        let last = dol::u32(directory, slot + 4)? as u64;
        ensure!(
            first < last && last <= file.len()?,
            "invalid enemy package range"
        );
        file.seek(SeekFrom::Start(first))?;
        let mut compressed = vec![0; usize::try_from(last - first)?];
        file.read_exact(&mut compressed)?;
        compression::decode(&compressed)
    }
}
