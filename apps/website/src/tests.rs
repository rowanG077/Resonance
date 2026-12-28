use crate::{archive::validate, model::*};
use std::io::{Cursor, Write};

pub(crate) fn manifest(name: &str, version: &str, resonance: &str) -> Vec<u8> {
    serde_json::to_vec(&serde_json::json!({
        "name": name,
        "version": version,
        "resonance": resonance,
        "title": "Moonlit battle",
        "description": "A fresh look for the battle interface."
    }))
    .unwrap()
}

fn zip(files: &[(&str, &[u8])], options: zip::write::SimpleFileOptions) -> Vec<u8> {
    let mut writer = zip::ZipWriter::new(Cursor::new(Vec::new()));
    for (name, data) in files {
        writer.start_file(*name, options).unwrap();
        writer.write_all(data).unwrap();
    }
    writer.finish().unwrap().into_inner()
}

#[test]
fn zip_checks_the_manifest_and_streams_other_files() {
    let metadata = manifest("moonlit-battle", "1.0.0", "0.4");
    let files: &[(&str, &[u8])] = &[
        ("screenshots/", b""),
        ("README.md", b"arbitrary documentation"),
        ("mod.jsonc", &metadata),
        ("screenshots/preview.png", &[0, 255, 1]),
        ("scripts/scenario.sym", &[0; 20]),
    ];
    for method in [
        zip::CompressionMethod::Stored,
        zip::CompressionMethod::Deflated,
    ] {
        let data = zip(
            files,
            zip::write::SimpleFileOptions::default().compression_method(method),
        );
        let usage = validate(Cursor::new(data), UploadLimits::default()).unwrap();
        assert_eq!(usage.entries, files.len());
        assert_eq!(
            usage.expanded,
            files.iter().map(|(_, data)| data.len() as u64).sum::<u64>()
        );
    }
    let mut oversized = metadata.clone();
    oversized.resize(resonance_formats::MANIFEST_LIMIT + 1, b' ');
    for (name, readme, bytes, detail) in [
        (
            "folder/mod.jsonc",
            "README.md",
            metadata.as_slice(),
            "mod.jsonc",
        ),
        ("mod.jsonc", "folder/README.md", &metadata, "README.md"),
        ("mod.jsonc", "README.md", b"{}", "missing field"),
        ("mod.jsonc", "README.md", &oversized, "exceeds"),
    ] {
        let data = zip(&[(name, bytes), (readme, b"notes")], Default::default());
        let error = validate(Cursor::new(data), UploadLimits::default()).unwrap_err();
        assert!(error.1.contains(detail), "{error}");
    }
    for path in [
        "../escape",
        "/absolute",
        "scripts//bad.sym",
        r"scripts\bad.sym",
        "folder/mod.jsonc",
        "package/content.json",
    ] {
        let data = zip(
            &[
                ("mod.jsonc", &metadata),
                ("README.md", b"notes"),
                (path, b""),
            ],
            Default::default(),
        );
        assert!(
            validate(Cursor::new(data), UploadLimits::default()).is_err(),
            "{path}"
        );
    }
    for (first, second) in [
        ("items", "items/apple/item.jsonc"),
        ("items/apple/item.jsonc", "items"),
        ("media/Shop/item.ktx2", "media/shop/item.ktx2"),
        ("media/shop/item.ktx2", "media/shop/item.flac"),
    ] {
        let data = zip(
            &[
                ("mod.jsonc", &metadata),
                ("README.md", b"notes"),
                (first, b""),
                (second, b""),
            ],
            Default::default(),
        );
        assert!(
            validate(Cursor::new(data), UploadLimits::default()).is_err(),
            "{first} conflicts with {second}"
        );
    }

    // ZipWriter prevents duplicate names. Rename the second manifest in both headers.
    let mut duplicate = zip(
        &[
            ("mod.jsonc", &metadata),
            ("README.md", b"notes"),
            ("alt.jsonc", &manifest("another-mod", "1.0.0", "0.4")),
        ],
        Default::default(),
    );
    for _ in 0..2 {
        let offset = duplicate
            .windows(9)
            .position(|name| name == b"alt.jsonc")
            .unwrap();
        duplicate[offset..offset + 9].copy_from_slice(b"mod.jsonc");
    }
    let error = validate(Cursor::new(duplicate), UploadLimits::default()).unwrap_err();
    assert!(error.1.contains("duplicate"), "{error}");
}

#[test]
fn zip_validation_rejects_invalid_and_corrupt_archives() {
    let original = zip(
        &[
            ("mod.jsonc", &manifest("moonlit-battle", "1.0.0", "0.4")),
            ("README.md", b"unique payload"),
        ],
        zip::write::SimpleFileOptions::default().compression_method(zip::CompressionMethod::Stored),
    );
    let mut corrupt = original.clone();
    let at = corrupt
        .windows(14)
        .position(|bytes| bytes == b"unique payload")
        .unwrap();
    corrupt[at] ^= 1;
    for bytes in [
        b"not a zip".as_slice(),
        &original[..original.len() - 1],
        &corrupt,
    ] {
        assert!(validate(Cursor::new(bytes), UploadLimits::default()).is_err());
    }
}

#[test]
fn zip64_and_streamed_archives_are_supported() {
    let metadata = manifest("moonlit-battle", "1.0.0", "0.4");
    let files: &[(&str, &[u8])] = &[("mod.jsonc", &metadata), ("README.md", b"payload")];
    let data = zip(
        files,
        zip::write::SimpleFileOptions::default().large_file(true),
    );
    assert_eq!(
        validate(Cursor::new(data), UploadLimits::default())
            .unwrap()
            .expanded,
        metadata.len() as u64 + 7
    );
    let mut data = Vec::new();
    let mut writer = zip::ZipWriter::new_stream(&mut data);
    for (name, bytes) in files {
        writer
            .start_file(*name, zip::write::SimpleFileOptions::default())
            .unwrap();
        writer.write_all(bytes).unwrap();
    }
    writer.finish().unwrap();
    assert_eq!(
        validate(Cursor::new(data), UploadLimits::default())
            .unwrap()
            .expanded,
        metadata.len() as u64 + 7
    );
}

#[test]
fn upload_limits_and_part_sizes_keep_large_sizes_in_u64() {
    let limits = UploadLimits {
        zip_mib: 16384,
        expanded_mib: 65536,
    }
    .validate()
    .unwrap();
    assert_eq!(limits.zip_bytes(), 16 * 1024 * 1024 * 1024u64);
    assert_eq!(
        part_length(limits.zip_bytes(), 2048).unwrap(),
        PART_BYTES as usize
    );
    assert!(part_length(limits.zip_bytes(), 2049).is_err());
    assert!(part_length(1, 0).is_err());
    assert_eq!(part_length(PART_BYTES + 3, 2).unwrap(), 3);
    assert!(newer("1.0.0+new", "1.0.0").is_err());
    assert!(newer("1.0.1", "1.0.0").is_ok());
}
