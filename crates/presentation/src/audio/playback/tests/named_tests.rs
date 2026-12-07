use super::*;
use resonance_content::library::Library;

resonance_content::scenarios! {
    setup { let root = disk_assets()?; }

    recorded_music_uses_the_shared_mix_without_synthesis_tables {
        fs::remove_file(root.path().join(resonance_audio::effect::recipe::TABLES))?;
        let capture =
            |library: &Library| Recording::capture(&mut library.snapshot(), "music.flac", &|| false);
        let original = capture(&root.library()?)?;
        let modification = Overlay::new()?;
        let mut mix: serde_json::Value = root.read(MIX)?;
        mix["music_gains"] = json!(original.gains.map(|gain| gain * gain).as_slice());
        modification.save(MIX, &mix)?;
        let changed = capture(&modification.open(&root.path())?)?;
        assert_eq!(changed.gains[64], original.gains[64] * original.gains[64]);
        assert_ne!(changed.gains[64], original.gains[64]);
    }

    title_recording_command_uses_selected_mod_music {
        let modification = Overlay::new()?;
        modification.stereo("music.flac", 16, SOURCE_RATE, [-6000, 3000], Some(0..16))?;
        let output = tempfile::tempdir()?;
        for (name, mods, left) in [("base", vec![], 1), ("mod", vec![modification.path()], -1)] {
            let path = output.path().join(format!("{name}.wav"));
            crate::record_title_music(&root.path(), &mods, &path, 6400, false, &[])?;
            let pcm = hound::WavReader::open(path)?
                .into_samples::<i16>()
                .collect::<std::result::Result<Vec<_>, _>>()?;
            assert_eq!(pcm.len(), 12800);
            assert_eq!(
                [pcm[12798].signum(), pcm[12799].signum()],
                [left, -left],
                "{name}"
            );
        }
    }

    named_title_audio_preserves_cue_pcm_and_captures_current_mod_samples {
        let definition = root.read(startup::PATH)?;
        let base = root.library()?;
        let mut first = base.snapshot();
        let capture = |snapshot: &mut resonance_content::library::Snapshot| {
            PlaybackAssets::capture(snapshot, &definition, Diagnostics::new(true), &|| false)
        };
        let captured = capture(&mut first)?;
        let expected = captured.navigate()?;
        assert!(expected.iter().any(|sample| *sample != 0.));

        let modification = Overlay::empty()?;
        modification.mono("sample.flac", &[-2000; 16], SOURCE_RATE)?;
        let mut second = root.modded("instruments", &modification)?.snapshot();
        observe!("mod-selected cues";
            capture(&mut second)?.navigate()? != expected;
            captured.navigate()? => expected, "retained audio must keep admitted samples";
            root.title()?.navigate()? => expected;
            first.read("sample.flac", 1024)? != second.read("sample.flac", 1024)?;
        );
        let cancelled = PlaybackAssets::capture(
            &mut base.snapshot(),
            &definition,
            Diagnostics::default(),
            &|| true,
        );
        assert!(cancelled.is_err());
    }

    named_title_audio_isolates_bad_cues_and_accepts_current_loop_edits {
        let definition = root.read(startup::PATH)?;
        root.stereo("music.flac", 16, SOURCE_RATE, [4000, -2000], Some(4..16))?;
        let retained = root.title()?;
        let healthy = retained.navigate()?;
        assert!(healthy.iter().any(|sample| *sample != 0.));
        for path in ["music.flac", MENU, BACK] {
            let original = fs::read(root.path().join(path))?;
            for missing in [false, true] {
                if missing {
                    fs::remove_file(root.path().join(path))?;
                } else {
                    root.write(path, b"invalid edited document")?;
                }
                for paranoid in [false, true] {
                    let policy = Diagnostics::new(paranoid);
                    let result = PlaybackAssets::load(&root.path(), policy.clone());
                    crate::audio::fixtures::rejected(result, path);
                    observe!(format_args!("{path} paranoid={paranoid}");
                        policy.entries().is_empty(), "selected failures cannot be downgraded";
                        retained.navigate()? => healthy, "retained cues changed";
                    );
                }
                root.write(path, &original)?;
            }
        }
        let count = std::cell::Cell::new(0);
        let cancelled = PlaybackAssets::capture(
            &mut root.library()?.snapshot(),
            &definition,
            Diagnostics::default(),
            &|| {
                count.set(count.get() + 1);
                count.get() > 3
            },
        );
        assert!(
            cancelled.is_err(),
            "cancellation is never an optional audio diagnostic"
        );
    }

    named_title_music_streams_current_flac_with_fades_and_retained_replacements {
        use resonance_audio::{CONTROL_FRAMES, volume::Startup};
        let retained = root.title()?.music.unwrap();
        let mut fade = Startup::new(2000, 100, 1185)?;
        let mut original = retained.test_playback();
        let mut audible = false;
        let mut gain = 0.;
        let frames = SOURCE_RATE as usize * 4;
        for index in 0..frames {
            if index.is_multiple_of(CONTROL_FRAMES) {
                gain = fade.value_at(index as u64);
            }
            let expected = [4000., -2000.].map(|v| (v * gain) as i16 as f32 / 32768.);
            let actual = original.next().context("title playback stopped")?;
            assert_eq!(actual, expected, "startup frame {index}");
            audible |= actual != [0.; 2];
        }
        assert!(audible);

        // Replacing a file affects new captures, while retained recordings keep their own cursor.
        root.stereo("replacement.flac", 48, 48000, [-8000, 6000], Some(0..48))?;
        fs::rename(
            root.path().join("replacement.flac"),
            root.path().join("music.flac"),
        )?;
        let changed = root.title()?.music.unwrap();
        let mut current = changed.test_playback();
        let mut previous = retained.test_playback();
        for (name, source, expected) in [
            ("updated", &mut current, [-8000., 6000.]),
            ("retained", &mut previous, [4000., -2000.]),
        ] {
            assert_eq!(source.by_ref().take(frames).count(), frames, "{name} stopped");
            assert_eq!(source.next(), Some(expected.map(|v| v / 32768.)), "{name}");
        }
        root.stereo("music.flac", 16, SOURCE_RATE, [-8000, 6000], None)?;
        let one_shot = root.title()?;
        assert_eq!(one_shot.cue_count(), 4);
        let mut player = one_shot.music.unwrap().test_playback();
        assert_eq!(player.by_ref().take(frames).count(), frames);
        assert_eq!(player.next(), Some([0.; 2]));
    }

    shared_program_mod_edits_reach_all_cues_and_keep_retained_playback {
        let path = "audio/effects/programs/menu/program.jsonc";
        for cue in [CUE, BACK] {
            root.share_program(cue, path, true)?;
        }
        let original = root.title()?;
        let expected = original.navigate()?;
        assert!(expected.iter().any(|&sample| sample != 0.));
        assert_eq!(original.render_cue("back", 0, 640)?, expected);
        let modification = Overlay::empty()?;
        let mut edited: serde_json::Value = root.read(path)?;
        edited["instructions"]
            .as_array_mut()
            .unwrap()
            .insert(1, json!({"operation":"set_volume","factor":0}));
        modification.save(path, &edited)?;
        let library = root.modded("shared program", &modification)?;
        let current = PlaybackAssets::load_in(&library, Diagnostics::new(true))?;
        for name in ["navigate", "back"] {
            assert!(
                current
                    .render_cue(name, 0, 640)?
                    .iter()
                    .all(|&sample| sample == 0.),
                "{name}"
            );
            assert_eq!(original.render_cue(name, 0, 640)?, expected, "{name}");
        }
    }
}
