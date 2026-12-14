use super::*;

#[test]
fn shared_voice_loader_preserves_native_pcm_and_uses_the_playback_clock() -> Result<()> {
    use resonance_content::field_audio::Voice;
    let pcm: [i16; 4] = [1234, -2345, 32767, -32768];
    let wave = |rate| resonance_asset_writer::flac::encode(1, rate, &pcm, None);
    let bytes: Arc<[u8]> = wave(32000)?.into();
    let mut voice = Voice {
        path: "audio/streams/test.flac".into(),
        frames: 4,
        channels: 1,
        sample_rate: 32028,
        source_sample_rate: 32000,
    };
    voice.validate()?;
    let clip = Clip::prepare(bytes.clone(), &voice)?;
    assert!(
        Arc::ptr_eq(&clip.bytes, &bytes),
        "Keep the selected FLAC source for the speech cache"
    );
    assert_eq!(
        (0..clip.sample_count())
            .map(|i| clip.value(i))
            .collect::<Vec<_>>(),
        pcm
    );
    assert_eq!(clip.rate, 32028);
    assert_eq!(clip.channels, 1);
    assert!(
        Clip::prepare(wave(32028)?.into(), &voice).is_err(),
        "relabelled FLAC files must be recooked"
    );
    voice.source_sample_rate = 22050;
    assert!(Clip::prepare(bytes.clone(), &voice).is_err());
    voice.source_sample_rate = 32000;
    assert!(Clip::prepare(bytes[..bytes.len() - 1].into(), &voice).is_err());
    Ok(())
}
