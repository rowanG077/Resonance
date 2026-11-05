//! Run from a temporary crate depending on the unpatched crates.io nod release.
use std::{
    fs::{self, File},
    io::{Seek, Write},
    path::PathBuf,
};

use nod::{
    common::{Compression, Format},
    read::{DiscOptions, DiscReader},
    write::{DiscWriter, FormatOptions, ProcessOptions},
};

#[path = "../../common/mod.rs"]
mod fixture;

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let root = PathBuf::from(
        std::env::args_os()
            .nth(1)
            .ok_or("expected output directory")?,
    );
    fs::create_dir_all(&root)?;
    let input = root.join("reference.iso");
    let mut bytes = fixture::image(&input, 1, &fixture::FIXTURE_FILES)?;
    // The upstream writer reserves a header that does not fit its bound for a
    // 96 KiB bzip2 fixture. Pad with zeros instead of changing the disc writer.
    bytes.resize(0x200000, 0);
    fs::write(&input, bytes)?;
    for (name, format, compression) in [
        ("none.rvz", Format::Rvz, Compression::None),
        ("bzip2.rvz", Format::Rvz, Compression::Bzip2(6)),
        ("lzma.rvz", Format::Rvz, Compression::Lzma(6)),
        ("lzma2.rvz", Format::Rvz, Compression::Lzma2(6)),
        ("zstd.rvz", Format::Rvz, Compression::Zstandard(6)),
        ("deflate.gcz", Format::Gcz, Compression::Deflate(6)),
    ] {
        let disc = DiscReader::new(&input, &DiscOptions::default())?;
        let writer = DiscWriter::new(
            disc,
            &FormatOptions {
                format,
                compression,
                block_size: format.default_block_size(),
            },
        )?;
        let mut out = File::create(root.join(name))?;
        let result = writer.process(
            |bytes, _, _| out.write_all(&bytes),
            &ProcessOptions::default(),
        )?;
        out.rewind()?;
        out.write_all(&result.header)?;
    }
    Ok(())
}
