//! Recorded music on the mixer's block clock, bypassing the live effects studio.
use super::*;

pub(super) struct MusicPlayer {
    pub(super) player: resonance_audio::recording::Player,
    gains: [f32; 128],
    end: Option<u64>,
}

impl MusicPlayer {
    pub(super) fn recording(recording: &crate::audio::Recording) -> Result<Self> {
        Ok(Self {
            player: recording.start()?,
            gains: recording.gains,
            end: None,
        })
    }

    fn gain(&self, position: f32) -> f32 {
        let low = position as usize;
        let high = (low + 1).min(127);
        self.gains[low] + (self.gains[high] - self.gains[low]) * position.fract()
    }

    pub(super) fn gains(
        &self,
        master: Fade,
        fade: Fade,
        level: u8,
        scene: Option<(u8, Fade)>,
    ) -> [f32; CONTROLS_PER_BLOCK] {
        if level == 0 {
            return [0.; CONTROLS_PER_BLOCK];
        }
        let fade = fade.with_ceiling(level);
        std::array::from_fn(|quantum| {
            let frames = (quantum * CONTROL_FRAMES) as u64;
            let position = fade.value_at(frames) * 127.;
            let full = self.gain(position);
            let gain = scene.map_or(full, |(reduced, mix)| {
                // Scale the current controller position so interrupted fades keep their attenuation.
                let reduced = self.gain(position * f32::from(reduced) / f32::from(level));
                full + (reduced - full) * mix.value_at(frames)
            });
            master.value_at(frames) * gain
        })
    }

    pub(super) fn prepare(
        &mut self,
        gains: [f32; CONTROLS_PER_BLOCK],
        frame: u64,
        block: &mut [[f32; 2]; BLOCK_FRAMES],
    ) -> Result<()> {
        if self.end.is_none() {
            for (index, output) in block.iter_mut().enumerate() {
                let Some(pcm) = self.player.next_frame()? else {
                    self.end = Some(frame + index as u64);
                    break;
                };
                let gain = gains[index / CONTROL_FRAMES] / 32768.;
                *output = pcm.map(|s| s * gain);
            }
        }
        Ok(())
    }

    pub(super) fn finished(&self, frame: u64) -> bool {
        self.end.is_some_and(|end| frame >= end)
    }

    pub(super) fn pause(&mut self, paused: bool) {
        self.player.pause(paused);
    }
}

#[cfg(test)]
mod tests {
    use super::super::named_tests::{fixture, flac, looped_flac, music_key, write};
    use super::*;
    use resonance_content::library::Library;

    fn prepare(root: &Path) -> Result<Arc<Assets>> {
        Cache::default().capture_test_field(
            "fields/iselia/field.jsonc",
            &mut Library::open(root, &[])?.snapshot(),
            Diagnostics::new(true),
            || false,
        )
    }

    #[test]
    fn prepared_recordings_survive_cache_adoption_but_not_unrelated_inputs() -> Result<()> {
        let root = fixture()?;
        let music = music_key();
        let library = Library::open(root.path(), &[])?;
        let capture = |cache: &mut Cache| -> Result<_> {
            // Admitted metadata is immutable. Keep the playback cache while
            // reopening the namespace so edits become a new source generation.
            let library = Library::open(root.path(), &[])?;
            cache.capture_test_field(
                "fields/iselia/field.jsonc",
                &mut library.snapshot(),
                Diagnostics::new(true),
                || false,
            )
        };
        let mut startup = Cache::default();
        let first = capture(&mut startup)?;
        let first_recording = &first.named_recordings[&music];
        let mut cache = Cache::default();
        cache.adopt_prepared(startup);
        let second = capture(&mut cache)?;
        assert!(Arc::ptr_eq(
            first_recording,
            &second.named_recordings[&music]
        ));
        let mut snapshot = library.snapshot();
        cache
            .recordings
            .capture(&mut snapshot, "audio/music/test-song.flac", &|| false)?;
        assert!(
            !snapshot.contains_key("audio/music/test-song.flac"),
            "a shared stream must not cache the whole FLAC"
        );
        let mut a = first_recording.start()?;
        let mut b = second.named_recordings[&music].start()?;
        let expected = a.next_frame()?;
        a.next_frame()?;
        assert_eq!(
            b.next_frame()?,
            expected,
            "playback cursors must remain independent"
        );

        let mix_path = resonance_content::field_audio::mix::PATH;
        let original = std::fs::read(root.path().join(mix_path))?;
        let mut mix: serde_json::Value = serde_json::from_slice(&original)?;
        mix["music_gains"][64] = 0.5.into();
        write(root.path(), mix_path, &serde_json::to_vec(&mix)?)?;
        let changed = capture(&mut cache)?;
        assert!(!Arc::ptr_eq(
            first_recording,
            &changed.named_recordings[&music]
        ));
        assert_eq!(changed.named_recordings[&music].gains[0], 0.);
        assert_eq!(changed.named_recordings[&music].gains[64], 0.5);
        write(root.path(), mix_path, b"invalid music mix")?;
        assert!(
            capture(&mut cache).is_err(),
            "an invalid music mix must not reuse a previous validated recording"
        );
        write(root.path(), mix_path, &original)?;

        write(
            root.path(),
            "replacement.flac",
            &looped_flac(&[-6000; 128], RATE)?,
        )?;
        std::fs::rename(
            root.path().join("replacement.flac"),
            root.path().join("audio/music/test-song.flac"),
        )?;
        let replacement = capture(&mut cache)?;
        assert!(!Arc::ptr_eq(
            first_recording,
            &replacement.named_recordings[&music]
        ));
        assert_ne!(
            replacement.named_recordings[&music].start()?.next_frame()?,
            expected
        );
        assert_eq!(
            first_recording.start()?.next_frame()?,
            expected,
            "existing playback keeps the selected file"
        );
        let old_owner = Arc::downgrade(first_recording);
        let new_owner = Arc::downgrade(&replacement.named_recordings[&music]);
        drop((first, second, changed, replacement));
        assert!(old_owner.upgrade().is_none());
        assert!(
            new_owner.upgrade().is_none(),
            "weak music lookups must not retain retired scenes"
        );
        assert!(
            cache
                .recordings
                .capture(
                    &mut library.snapshot(),
                    "audio/music/test-song.flac",
                    &|| true
                )
                .is_err()
        );
        Ok(())
    }

    fn full_volume(frames: &mut Frames) -> Result<()> {
        frames.command(AudioCommand::MusicVolume {
            volume: 127,
            duration_ticks: 0,
        })
    }

    fn value(sample: i16) -> [f32; 2] {
        [f32::from(sample) * std::f32::consts::FRAC_1_SQRT_2 / 32768.; 2]
    }

    #[test]
    fn recordings_bypass_reverb_keep_queued_handoffs_and_retain_selected_files() -> Result<()> {
        let root = fixture()?;
        let path = "audio/music/test-song.flac";
        let samples: Vec<_> = (0..10000)
            .map(|i| ((i % 1000) * 20 - 9000) as i16)
            .collect();
        write(root.path(), path, &looped_flac(&samples, RATE)?)?;
        let assets = prepare(root.path())?;
        let (source, mut control) = assets.session();
        let mut frames = source.decoder();
        frames.command(AudioCommand::Music(MusicCommand::Play(7)))?;
        full_volume(&mut frames)?;
        for &sample in &samples[..173] {
            assert_eq!(frames.frame()?.unwrap(), value(sample));
        }
        frames.command(AudioCommand::Music(MusicCommand::Play(7)))?;
        assert_eq!(frames.frame()?.unwrap(), value(samples[173]));
        assert!(
            frames.studio.is_silent(),
            "baked music must not excite the live studio"
        );

        write(
            root.path(),
            "replacement.flac",
            &looped_flac(&[-6000; 10000], RATE)?,
        )?;
        fs::rename(root.path().join("replacement.flac"), root.path().join(path))?;
        let replacement = prepare(root.path())?;
        control.enter_field(replacement)?;
        // Cross a FLAC page boundary after replacement. The playing capture must
        // continue reading its retained file, not reopen the replacement path.
        for &sample in &samples[174..5003] {
            assert_eq!(frames.frame()?.unwrap(), value(sample));
        }
        frames.command(AudioCommand::Music(MusicCommand::Stop))?;
        frames.command(AudioCommand::Music(MusicCommand::Play(7)))?;
        full_volume(&mut frames)?;
        let boundary = 5003usize.next_multiple_of(BLOCK_FRAMES);
        for &sample in &samples[5003..boundary] {
            assert_eq!(frames.frame()?.unwrap(), value(sample));
        }
        for _ in 0..BLOCK_FRAMES {
            assert_eq!(frames.frame()?.unwrap(), value(-6000));
        }
        control.check()?;
        Ok(())
    }

    #[test]
    fn recorded_music_keeps_fades_movie_clock_and_jingle_resume_behavior() -> Result<()> {
        let root = fixture()?;
        let (source, mut control) = prepare(root.path())?.session();
        let mut frames = source.decoder();
        // The next field inherits the score and only requests its own jingle.
        write(
            root.path(),
            resonance_content::field_audio::document::MUSIC,
            br#"{"7":"audio/music/test-song","8":"audio/music/jingle"}"#,
        )?;
        write(
            root.path(),
            "audio/music/jingle.flac",
            &flac(&[-5000; 240], RATE)?,
        )?;
        let mut definition = crate::field_audio::named_tests::read_choices(root.path())?;
        definition.music.remove(&music_key());
        definition
            .music
            .insert(resonance_content::music::Key::new("audio/music/jingle")?);
        write(
            root.path(),
            "audio/music/jingle/music.jsonc",
            br#"{"file":"audio/music/jingle.flac"}"#,
        )?;
        crate::field_audio::named_tests::write_choices(root.path(), &definition)?;
        frames.command(AudioCommand::Music(MusicCommand::Play(7)))?;
        let fade = Fade::new(0., 1., 100)?;
        for frame in 0..4000u64 {
            let gain = fade.value_at(frame / CONTROL_FRAMES as u64 * CONTROL_FRAMES as u64);
            let expected = value(16384).map(|v| v * gain);
            let actual = frames.frame()?.unwrap();
            for (a, b) in actual.into_iter().zip(expected) {
                assert!((a - b).abs() < 1e-7);
            }
        }
        control.movie(true)?;
        for _ in 0..BLOCK_FRAMES * 2 {
            assert_eq!(frames.frame()?.unwrap(), [0.; 2]);
        }
        let player = &frames.music.as_ref().unwrap().player.player;
        assert_eq!(
            player.position(),
            4320 % 128,
            "movie muting must leave the FLAC clock running"
        );
        frames.command(AudioCommand::Named(NamedAudioCommand::Music {
            music: music_key(),
            mode: MusicMode::Background,
        }))?;
        assert_eq!(
            frames.music.as_ref().unwrap().player.player.position(),
            4320 % 128,
            "the named request for the playing native track restarted its clock"
        );
        control.movie(false)?;
        control.leave_field()?;
        control.enter_field(prepare(root.path())?)?;
        for _ in 0..RATE * 2 + BLOCK_FRAMES as u32 {
            frames.frame()?;
        }
        assert_eq!(frames.frame()?.unwrap(), value(16384));
        while !frames.frame.is_multiple_of(BLOCK_FRAMES as u64) {
            frames.frame()?;
        }
        frames.command(AudioCommand::Music(MusicCommand::PlayJingle(8)))?;
        full_volume(&mut frames)?;
        for _ in 0..240 {
            assert_eq!(frames.frame()?.unwrap(), value(-5000));
        }
        assert_eq!(frames.frame()?.unwrap(), [0.; 2]);
        assert!(frames.music.is_none());
        assert_eq!(frames.background_music.as_ref().unwrap().key, music_key());
        frames.command(AudioCommand::Music(MusicCommand::Resume))?;
        full_volume(&mut frames)?;
        while !frames.frame.is_multiple_of(BLOCK_FRAMES as u64) {
            assert_eq!(frames.frame()?.unwrap(), [0.; 2]);
        }
        assert_eq!(frames.frame()?.unwrap(), value(16384));
        frames.command(AudioCommand::Music(MusicCommand::Suspend))?;
        while !frames.frame.is_multiple_of(BLOCK_FRAMES as u64) {
            frames.frame()?;
        }
        assert_eq!(frames.frame()?.unwrap(), [0.; 2]);
        assert_eq!(frames.background_music.as_ref().unwrap().key, music_key());
        control.check()?;
        Ok(())
    }
}
