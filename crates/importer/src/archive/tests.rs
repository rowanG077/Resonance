use super::*;
use resonance_content::observe;
use std::io::{Cursor, Write};

pub(crate) fn fixture() -> (Vec<u8>, Vec<u8>) {
    let mut header = native_row!(48; 8 => 32u32, 12 => 1u32, 24 => 24u32, 28 => 2u32,
        40 => name_hash("test.bin"))
    .to_vec();
    for (name, offset) in [("test.bin", 0_u64), ("orphan.bin", 3)] {
        let mut record = native_row!(40; 0 => 3u64, 8 => 3u64, 16 => offset,
            24 => name_hash(name), 38 => 3u8);
        record[28..31].copy_from_slice(b"BIN");
        header.extend(record);
    }
    (header, b"abcxyz".to_vec())
}

#[test]
fn physical_records_include_unindexed_resources() -> Result<()> {
    let (bytes, data) = fixture();
    let directory = Directory::parse(&bytes, data.len() as u64)?;
    assert_eq!(directory.entries.len(), 2);
    let mut stream = Cursor::new(&data);
    observe!(
        directory.find("TEST.BIN").unwrap().read(&mut stream)? => b"abc",
        directory.find("orphan.bin").is_none(),
        directory.lookup.iter().all(|&(_, slot)| slot != 1),
        directory.entries[1].read(&mut Cursor::new(&data))? => b"xyz",
    );
    // These names and hashes occur in the installed source's own references.
    observe!(name_hash("BTL_EV002.SO") => 0xb3f9_dff7, name_hash("FC_W236.SKP") => 0xba29_f632);
    Ok(())
}

#[test]
fn directory_rejects_truncation_bad_lookup_and_data_ranges() {
    let (header, data) = fixture();
    let read = |bytes: &[u8]| Directory::parse(bytes, data.len() as u64);
    crate::tests::rejects_native!(header, read, 0..header.len();
        8 => u32::MAX, 24 => u32::MAX, 28 => u32::MAX,
        44 => 2u32, 40 => 0u32,
    );
    assert!(Directory::parse(&header, 5).is_err());
    let mut broken = header;
    native_row!(mut broken; 64 => u64::MAX);
    assert!(Directory::parse(&broken, u64::MAX).is_err());
}

fn tlzc(payload: &[u8]) -> Result<Vec<u8>> {
    let mut encoder = flate2::write::DeflateEncoder::new(Vec::new(), flate2::Compression::fast());
    encoder.write_all(payload)?;
    let compressed = encoder.finish()?;
    let mut bytes = b"TLZC\x01\x02\0\0".to_vec();
    bytes.extend((24_u32 + compressed.len() as u32).to_le_bytes());
    bytes.extend((payload.len() as u32).to_le_bytes());
    bytes.extend([0; 8]);
    bytes.extend(compressed);
    Ok(bytes)
}

#[test]
fn tlzc_checks_decoder_completion_and_both_lengths() -> Result<()> {
    let payload = b"hello Steam resource".repeat(500);
    let bytes = tlzc(&payload)?;
    assert_eq!(decode_tlzc(&bytes, payload.len() as u64)?, payload);
    for end in 0..bytes.len() {
        let mut truncated = bytes[..end].to_vec();
        if end >= 12 {
            truncated[8..12].copy_from_slice(&(end as u32).to_le_bytes());
        }
        assert!(
            decode_tlzc(&truncated, payload.len() as u64).is_err(),
            "length {end}"
        );
    }
    assert!(decode_tlzc(&bytes, payload.len() as u64 - 1).is_err());
    let mut trailing = bytes.clone();
    trailing.push(0);
    let size = trailing.len() as u32;
    trailing[8..12].copy_from_slice(&size.to_le_bytes());
    assert!(decode_tlzc(&trailing, payload.len() as u64).is_err());
    let mut oversized = bytes;
    oversized[12..16].copy_from_slice(&((RESOURCE_LIMIT + 1) as u32).to_le_bytes());
    assert!(decode_tlzc(&oversized, RESOURCE_LIMIT + 1).is_err());
    Ok(())
}
