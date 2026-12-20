use super::*;
use std::io::{Seek, SeekFrom};

#[test]
fn shared_music_capture_pins_mod_streams_and_reads_only_small_playback_metadata() -> Result<()> {
    let fixture = Fixture::new();
    use crate::{music, resources::NativeBindings};
    let song = "audio/music/shared-song";
    let file = format!("{song}/music.flac");
    let selected = format!("mod/{file}");
    crate::check::install! { fixture, "base";
        crate::field_audio::document::MUSIC => json {"1":song,"2":song};
        format!("{song}/music.jsonc") => json {"file":file};
        &file => bytes(b"base recording");
    }
    fixture.write(&selected, b"first mod recording");
    let library = fixture.open(&["mod"])?;
    let mut snapshot = library.snapshot();
    let bindings = snapshot
        .document::<NativeBindings<music::Definition>>(crate::field_audio::document::MUSIC)?
        .clone();
    let first_key = bindings.target(1)?;
    let other_key = bindings.target(2)?;
    assert_eq!(first_key, other_key);
    let first = snapshot.capture_resource(first_key)?.file;
    let other = snapshot.capture_resource(other_key)?.file;
    let captured = music::capture(&mut snapshot, &first)?;
    assert!(!snapshot.contains_key(&first));
    fixture.write("mod/replacement.flac", b"second mod recording");
    fs::rename(
        fixture.path("mod/replacement.flac"),
        fixture.path(&selected),
    )?;
    let repeated = music::capture(&mut snapshot, &other)?;
    for mut stream in [captured, repeated] {
        stream.seek(SeekFrom::Start(0))?;
        assert_eq!(read_all(stream)?, b"first mod recording");
    }
    let fresh = music::capture(&mut library.snapshot(), &first)?;
    assert_eq!(read_all(fresh)?, b"second mod recording");
    let mut stopped = snapshot.scoped(Default::default(), &|| true)?;
    assert!(music::capture(&mut stopped, &first).is_err());
    let mut snapshot = stopped.scoped(Default::default(), &|| false)?;
    let invalid = "audio/music/shared-song.json";
    assert!(music::capture(&mut library.snapshot(), invalid).is_err());
    assert!(music::capture(&mut snapshot, &first).is_ok());
    Ok(())
}

#[cfg(feature = "media-export")]
crate::scenarios! {
    setup { let fixture = Fixture::new(); }

    exporting_named_music_checks_the_whole_stream_and_preserves_its_bytes {
        let path = "base/media/music/theme.flac";
        let song = resonance_formats::flac::encode(1, 32000, &[12; 8192], Some(50..500))?;
        fixture.write(path, &song);
        let library = fixture.open(&[])?;
        let asset = editable::Asset::open(&fixture.path("base"), &[], "music#theme")?;
        let stream = asset.reader()?;
        let original = library.snapshot().open_stream("music#theme")?;
        assert!(stream.identity()? == original.identity()?);
        assert_eq!(read_all(stream)?, song);
        // Keep the header and first block intact, but truncate the last block.
        fixture.write(path, &song[..song.len() - 4]);
    } => [asset.reader().is_err()];

    intermediate_runtime_views_keep_the_same_snapshot_while_dependencies_expand {
        fixture.write("base/battle/rules.bin", b"first rules");
        fixture.write("base/battle/cue.bin", b"selected cue");
        let library = fixture.open(&[])?;
        let mut snapshot = library.snapshot();
        snapshot.read("battle/rules.bin", 128)?;

        let first = Files::capture_snapshot(&snapshot)?.with_diagnostics(Diagnostics::new(true));
        fixture.write("base/battle/rules.bin", b"next generation");
        snapshot.read("battle/cue.bin", 128)?;
        let final_view = prepare(snapshot, true)?;
        crate::observe!("battle music preparation";
            !first.contains_key("battle/cue.bin");
            &*final_view.read("battle/cue.bin")? => b"selected cue";
            &*final_view.read("battle/rules.bin")? => b"first rules";
            Arc::ptr_eq(&first.read("battle/rules.bin")?, &final_view.read("battle/rules.bin")?);
        );
        library
            .snapshot()
            .verify("battle/rules.bin", 128, b"next generation")?;
    }
}
