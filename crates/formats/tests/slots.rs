use resonance_formats::save::*;

fn header() -> Header {
    Header {
        version: VERSION,
        label: "School courtyard".into(),
        location: "Iselia".into(),
        played_ticks: 12345,
        saved_unix_seconds: 1700000000,
    }
}

#[test]
fn slots_are_independent_and_invalid_writes_preserve_previous_data() {
    let dir = tempfile::tempdir().unwrap();
    let store = Store::new(dir.path());
    let first = SlotId::new("1").unwrap();
    let second = SlotId::new("courtyard").unwrap();
    let header = header();
    assert!(store.list().unwrap().is_empty());
    let bytes = encode(&header, &vec![1u32, 2, 3]).unwrap();
    store.write_new(&first, &bytes).unwrap();
    let replacement = encode(&header, &vec![4u32, 5]).unwrap();
    assert!(store.write_new(&first, &replacement).is_err());
    store
        .write_async(second.clone(), replacement.clone())
        .unwrap()
        .wait()
        .unwrap();
    assert_eq!(store.list().unwrap(), [first.clone(), second.clone()]);
    assert_eq!(store.read(&first).unwrap(), bytes);
    let saved = decode::<Vec<u32>>(&store.read(&second).unwrap()).unwrap();
    assert_eq!(saved.state, [4, 5]);
    assert_eq!(saved.into_parts(), (header, vec![4, 5]));
    assert!(store.write(&first, b"incomplete write").is_err());
    assert_eq!(store.read(&first).unwrap(), bytes);
    store.write(&first, &replacement).unwrap();
    assert_eq!(store.read(&first).unwrap(), replacement);
    assert!(decode::<Vec<u32>>(&bytes[..bytes.len() - 1]).is_err());
    for name in ["", "../outside", "/absolute", "x/y", "x\\y", ".", "a.b"] {
        assert!(SlotId::new(name).is_err());
    }
    assert!(decode::<Vec<u32>>(&vec![b' '; MAX_FILE_BYTES + 1]).is_err());
}

#[test]
fn unsupported_save_versions_are_rejected() {
    let current = header();
    let bytes = encode(&current, &vec![1u32, 2, 3]).unwrap();
    for schema in [current.version - 1, current.version + 1] {
        let mut unsupported = current.clone();
        unsupported.version = schema;
        assert!(encode(&unsupported, &vec![1u32, 2, 3]).is_err());
        let mut document: serde_json::Value = serde_json::from_slice(&bytes).unwrap();
        document["header"]["version"] = schema.into();
        let obsolete = serde_json::to_vec(&document).unwrap();
        assert!(decode::<Vec<u32>>(&obsolete).is_err());
        // The version error should also explain saves with an incompatible state shape.
        let error = decode::<u32>(&obsolete).err().unwrap();
        assert_eq!(
            error.to_string(),
            format!("unsupported save version {schema}; expected {VERSION}")
        );
        let directory = tempfile::tempdir().unwrap();
        let store = Store::new(directory.path());
        let slot = SlotId::new("unchanged").unwrap();
        store.write(&slot, &bytes).unwrap();
        assert!(store.write(&slot, &obsolete).is_err());
        assert_eq!(store.read(&slot).unwrap(), bytes);
    }
}

#[test]
fn save_header_contains_only_a_format_version_and_display_metadata() {
    let bytes = encode(&header(), &vec![1u32, 2, 3]).unwrap();
    let document: serde_json::Value = serde_json::from_slice(&bytes).unwrap();
    assert_eq!(document["header"]["version"], VERSION);
    let fields = document["header"].as_object().unwrap();
    assert_eq!(fields.len(), 5);
    assert!(!fields.contains_key("identity"));
    assert!(!fields.contains_key("content"));
    assert_eq!(decode::<Vec<u32>>(&bytes).unwrap().state, [1, 2, 3]);
}
