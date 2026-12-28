use super::*;
use std::io::{Seek, SeekFrom};

#[test]
fn shared_music_capture_pins_mod_streams_and_reads_only_small_playback_metadata() -> Result<()> {
    let fixture = Fixture::new();
    fixture.write(
        "base/bindings/music.jsonc",
        br#"{"1":"audio/music/shared-song","2":"audio/music/shared-song"}"#,
    );
    fixture.write(
        "base/audio/music/shared-song/music.jsonc",
        br#"{"file":"audio/music/shared-song/music.flac"}"#,
    );
    fixture.write("base/audio/music/shared-song/music.flac", b"base recording");
    fixture.write(
        "mod/audio/music/shared-song/music.flac",
        b"first mod recording",
    );
    let library = fixture.open(&["mod"])?;
    let mut snapshot = library.snapshot();
    let bindings = snapshot
        .document::<crate::resources::NativeBindings<crate::music::Definition>>(
            crate::field_audio::document::MUSIC,
        )?
        .clone();
    let first_key = bindings.target(1)?;
    let other_key = bindings.target(2)?;
    assert_eq!(first_key, other_key);
    let first = snapshot.capture_resource(first_key)?.file;
    let other = snapshot.capture_resource(other_key)?.file;
    let mut captured = crate::music::capture(&mut snapshot, &first, &|| false)?;
    assert!(!snapshot.contains_key(&first));
    fixture.write("mod/replacement.flac", b"second mod recording");
    fs::rename(
        fixture.0.path().join("mod/replacement.flac"),
        fixture
            .0
            .path()
            .join("mod/audio/music/shared-song/music.flac"),
    )?;
    let mut repeated = crate::music::capture(&mut snapshot, &other, &|| false)?;
    let mut bytes = Vec::new();
    captured.seek(SeekFrom::Start(0))?;
    captured.read_to_end(&mut bytes)?;
    assert_eq!(bytes, b"first mod recording");
    bytes.clear();
    repeated.seek(SeekFrom::Start(0))?;
    repeated.read_to_end(&mut bytes)?;
    assert_eq!(bytes, b"first mod recording");
    bytes.clear();
    crate::music::capture(&mut library.snapshot(), &first, &|| false)?.read_to_end(&mut bytes)?;
    assert_eq!(bytes, b"second mod recording");
    assert!(crate::music::capture(&mut snapshot, &first, &|| true).is_err());
    assert!(
        crate::music::capture(
            &mut library.snapshot(),
            "audio/music/shared-song.json",
            &|| false
        )
        .is_err()
    );
    assert!(crate::music::capture(&mut snapshot, &first, &|| false).is_ok());
    Ok(())
}

#[cfg(feature = "media-export")]
#[test]
fn exporting_named_music_checks_the_whole_stream_and_preserves_its_bytes() -> Result<()> {
    let fixture = Fixture::new();
    let path = "base/media/music/theme.flac";
    let song = resonance_asset_writer::flac::encode(1, 32000, &[12; 8192], Some(50..500))?;
    fixture.write(path, &song);
    let library = fixture.open(&[])?;
    let asset = editable::Asset::open(&fixture.0.path().join("base"), &[], "music#theme")?;
    let mut stream = asset.reader()?;
    let original = library.snapshot().open_stream("music#theme")?;
    assert!(stream.identity()? == original.identity()?);
    let mut exported = Vec::new();
    stream.read_to_end(&mut exported)?;
    assert_eq!(exported, song);
    // Keep the header and first block intact, but truncate the last block.
    fixture.write(path, &song[..song.len() - 4]);
    assert!(asset.reader().is_err());
    Ok(())
}

#[test]
fn intermediate_runtime_views_keep_the_same_snapshot_while_dependencies_expand() -> Result<()> {
    let fixture = Fixture::new();
    fixture.write("base/battle/rules.bin", b"first rules");
    fixture.write("base/battle/cue.bin", b"selected cue");
    let library = fixture.open(&[])?;
    let mut snapshot = library.snapshot();
    snapshot.read("battle/rules.bin", 128)?;

    let first = crate::prepared::Files::capture_snapshot(
        &snapshot,
        || false,
        crate::diagnostics::Diagnostics::new(true),
    )?;
    fixture.write("base/battle/rules.bin", b"next generation");
    snapshot.read("battle/cue.bin", 128)?;
    let final_view = crate::prepared::Files::from_snapshot(
        snapshot,
        || false,
        crate::diagnostics::Diagnostics::new(true),
    )?;
    assert!(!first.contains_key("battle/cue.bin"));
    assert_eq!(&*final_view.read("battle/cue.bin")?, b"selected cue");
    assert_eq!(&*final_view.read("battle/rules.bin")?, b"first rules");
    assert!(Arc::ptr_eq(
        &first.read("battle/rules.bin")?,
        &final_view.read("battle/rules.bin")?
    ));
    assert_eq!(
        &*library.snapshot().read("battle/rules.bin", 128)?,
        b"next generation"
    );
    Ok(())
}
