use super::*;
use anyhow::{Context as ContextExt, Result};
use resonance_content::{library::Mod, startup};
use std::{fs, path::PathBuf};

#[test]
#[ignore = "requires a complete current named library; prepares day/night title and editable overrides"]
fn original_named_title_prepares_both_backgrounds_without_inventories() -> Result<()> {
    let root = std::env::var_os("RESONANCE_TEST_ASSETS")
        .map(PathBuf::from)
        .context("set RESONANCE_TEST_ASSETS to current named content")?;
    let work = tempfile::tempdir()?;
    let library = Library::open(&root, &[])?;
    let day_key = library.native_key::<resonance_content::field::document::Definition>(474)?;
    let night_key = library.native_key::<resonance_content::field::document::Definition>(531)?;
    let day = capture(&library, true, 12, Diagnostics::new(true), || false)?;
    let mut night = capture(&library, false, 23, Diagnostics::new(true), || false)?;
    assert_eq!(day.scene.assets.key, day_key);
    assert_eq!(night.scene.assets.key, night_key);
    assert!(day.boot.is_some() && night.boot.is_none());
    assert_eq!(day.art.len(), 5);
    assert_eq!(day.art.len(), night.art.len());
    for (day_texture, night_texture) in day
        .art
        .iter()
        .flat_map(startup::Artwork::images)
        .zip(night.art.iter().flat_map(startup::Artwork::images))
    {
        assert_eq!(day_texture, night_texture);
        assert_eq!(
            day.files.read(day_texture)?,
            night.files.read(night_texture)?
        );
    }
    assert!(
        day.files
            .keys()
            .all(|path| !path.starts_with("assets/") && !path.ends_with(".preload.json"))
    );
    assert!(!root.join("title.json").exists());
    assert!(!root.join("title-audio.json").exists());
    assert!(!root.join("title-sounds.json").exists());
    let definition = day.files.document::<startup::Definition>(startup::PATH)?;
    assert_eq!(
        definition.music,
        library.native_key::<resonance_content::music::Definition>(1)?
    );
    let menu = day.files.document::<startup::Cues>(&definition.cues)?;
    assert!(!menu.cues.is_empty());
    let mut documents = vec![
        startup::PATH.to_owned(),
        startup::BOOT.to_owned(),
        definition.cues.clone(),
        definition.music.entry_path(),
    ];
    documents.extend(menu.cues.values().map(|key| key.entry_path()));
    for path in documents {
        let bytes = day.files.read(&path)?;
        assert!(
            !std::str::from_utf8(&bytes)?.contains("sha256"),
            "authoring file {path} contains a digest"
        );
    }
    let mut day_events = day.events.fresh()?;
    for _ in 0..120 {
        day_events.step()?;
        night.events.step()?;
    }
    assert!(!day.audio.is_empty() && !night.audio.is_empty());
    let cues = render_audio(day.audio.cue_only())?;
    assert!(cues.iter().any(|sample| *sample != 0.));
    let actual = render_audio(day.audio.clone())?;
    let song = resonance_content::music::capture(
        &mut library.snapshot(),
        &library
            .catalogue::<resonance_content::music::Definition>()?
            .get(&definition.music)?
            .file,
        &|| false,
    )?;
    let recording = resonance_audio::recording::Prepared::from_source(song)?;
    let mut player = recording.start(resonance_audio::SOURCE_RATE)?;
    let mut fade = resonance_audio::volume::Startup::new(2000, 100, 1185)?;
    let mut gain = 0.;
    for (index, (pcm, cue)) in actual
        .as_chunks::<2>()
        .0
        .iter()
        .zip(cues.as_chunks::<2>().0)
        .enumerate()
    {
        let frame = player.next_frame()?.unwrap_or([0.; 2]);
        if index.is_multiple_of(resonance_audio::CONTROL_FRAMES) {
            gain = fade.value_at(index as u64);
        }
        for channel in 0..2 {
            assert_eq!(
                pcm[channel],
                (frame[channel] * gain).clamp(i16::MIN as f32, i16::MAX as f32) as i16 as f32
                    / 32768.
                    + cue[channel]
            );
        }
    }
    assert!(actual.iter().any(|sample| *sample != 0.));
    assert!(!root.join("audio/instruments/title").exists());
    assert!(!root.join("audio/music/title").exists());

    let modification = work.path().join("night-menu");
    let mut replacement = definition.clone();
    replacement.day_field = night_key.clone();
    fs::create_dir_all(modification.join("ui/title"))?;
    fs::write(
        modification.join(startup::PATH),
        serde_json::to_vec(&replacement)?,
    )?;
    let modified = Library::open(
        &root,
        &[Mod {
            name: "night-menu".into(),
            root: modification,
        }],
    )?;
    let changed = capture(&modified, false, 12, Diagnostics::new(true), || false)?;
    assert_eq!(changed.scene.assets.key, night_key);
    assert!(
        changed
            .files
            .overrides()
            .iter()
            .any(|change| change.path == startup::PATH && change.replacement == "night-menu")
    );
    assert_eq!(
        day.scene.assets.key, day_key,
        "retained title keeps its selected background"
    );
    assert!(capture(&library, true, 12, Diagnostics::new(false), || true).is_err());
    if let Some(output) = std::env::var_os("RESONANCE_NAMED_TITLE_CAPTURE") {
        let output = PathBuf::from(output);
        let mut options = crate::test_support::run_options(&root);
        options.capture = Some(output.clone());
        options.capture_at = Some(crate::CaptureAt::TitleTick(120));
        options.reveal = true;
        options.saves.directory = Some(work.path().join("saves"));
        let (app, _) = crate::build_app_with_display(options, Default::default())?;
        let resident = app.world().resource::<crate::loading::Resident>().clone();
        crate::playthrough::capture(app, crate::CaptureAt::TitleTick(120), &output)?;
        assert!(output.is_file());
        assert_eq!(
            resident
                .unprepared_reads
                .load(std::sync::atomic::Ordering::Relaxed),
            0
        );
        assert!(!resident.diagnostics.has_errors());
        println!(
            "Named title rendered at tick 120 with no unprepared reads: {}",
            output.display()
        );
    }
    println!(
        "Named title prepared both backgrounds, {} artwork entries, startup logos and live audio; scripts advanced 120 updates",
        day.art.len()
    );
    Ok(())
}

fn render_audio(assets: crate::audio::PlaybackAssets) -> Result<Vec<f32>> {
    use resonance_audio::playback::Decodable;
    let (source, control) = assets.session(false);
    let mut decoder = source.decoder();
    let mut pcm = Vec::new();
    for cue in ["navigate", "confirm", "back", "error"] {
        control.play(cue)?;
        pcm.extend(decoder.by_ref().take(resonance_audio::SOURCE_RATE as usize));
        control.check()?;
    }
    Ok(pcm)
}
