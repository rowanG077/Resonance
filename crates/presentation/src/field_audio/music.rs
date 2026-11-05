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
    use super::*;
    use resonance_content::field_audio::mix::PATH as MIX;
    const SONG: &str = "audio/music/test-song.flac";

    #[test]
    fn prepared_recordings_survive_cache_adoption_but_not_unrelated_inputs() -> Result<()> {
        let root = fixture()?;
        let library = root.library()?;
        let mut startup = Cache::default();
        let first = root.field(&mut startup)?;
        let mut cache = Cache::default();
        cache.adopt_prepared(startup);
        let second = root.field(&mut cache)?;
        assert!(Arc::ptr_eq(first.song(), second.song()));
        let mut snapshot = library.snapshot();
        cache.recordings.capture(&mut snapshot, SONG, &|| false)?;
        assert!(
            !snapshot.contains_key(SONG),
            "a shared stream must not cache the whole FLAC"
        );
        let mut a = first.song().start()?;
        let mut b = second.song().start()?;
        let expected = a.next_frame()?;
        a.next_frame()?;
        assert_eq!(
            b.next_frame()?,
            expected,
            "playback cursors must remain independent"
        );

        let original = std::fs::read(root.path().join(MIX))?;
        let mut mix: serde_json::Value = serde_json::from_slice(&original)?;
        mix["music_gains"][64] = 0.5.into();
        root.save(MIX, &mix)?;
        let changed = root.field(&mut cache)?;
        assert!(!Arc::ptr_eq(first.song(), changed.song()));
        assert_eq!(changed.song().gains[0], 0.);
        assert_eq!(changed.song().gains[64], 0.5);
        root.write(MIX, b"invalid music mix")?;
        assert!(
            root.field(&mut cache).is_err(),
            "an invalid music mix must not reuse a previous validated recording"
        );
        root.write(MIX, &original)?;

        root.looped("replacement.flac", &[-6000; 128], RATE)?;
        std::fs::rename(root.path().join("replacement.flac"), root.path().join(SONG))?;
        let replacement = root.field(&mut cache)?;
        assert!(!Arc::ptr_eq(first.song(), replacement.song()));
        assert_ne!(replacement.song().start()?.next_frame()?, expected);
        assert_eq!(
            first.song().start()?.next_frame()?,
            expected,
            "existing playback keeps the selected file"
        );
        let old_owner = Arc::downgrade(first.song());
        let new_owner = Arc::downgrade(replacement.song());
        drop((first, second, changed, replacement));
        assert!(old_owner.upgrade().is_none());
        assert!(
            new_owner.upgrade().is_none(),
            "weak music lookups must not retain retired scenes"
        );
        assert!(
            cache
                .recordings
                .capture(&mut library.snapshot(), SONG, &|| true)
                .is_err()
        );
        Ok(())
    }

    #[test]
    fn recordings_bypass_reverb_keep_queued_handoffs_and_retain_selected_files() -> Result<()> {
        let root = fixture()?;
        let samples = music_ramp();
        root.looped(SONG, &samples, RATE)?;
        let assets = root.field(&mut Cache::default())?;
        let (mut frames, mut control) = test_session(assets);
        frames.at_full_volume(MusicCommand::Play(7))?;
        frames.expect_recording(&samples[..173])?;
        frames.command(play(7))?;
        assert_eq!(frames.pcm()?, centered_sample(samples[173]));
        assert!(
            frames.studio.is_silent(),
            "baked music must not excite the live studio"
        );

        root.looped("replacement.flac", &[-6000; 10000], RATE)?;
        fs::rename(root.path().join("replacement.flac"), root.path().join(SONG))?;
        let replacement = root.field(&mut Cache::default())?;
        control.enter_field(replacement)?;
        // Cross a FLAC page boundary after replacement. The playing capture must
        // continue reading its retained file, not reopen the replacement path.
        frames.expect_recording(&samples[174..5003])?;
        frames.command(AudioCommand::Music(MusicCommand::Stop))?;
        frames.at_full_volume(MusicCommand::Play(7))?;
        let boundary = 5003usize.next_multiple_of(BLOCK_FRAMES);
        frames.expect_recording(&samples[5003..boundary])?;
        frames.expect_recording(&[-6000; BLOCK_FRAMES])?;
        control.check()?;
        Ok(())
    }

    #[test]
    fn recorded_music_keeps_fades_movie_clock_and_jingle_resume_behavior() -> Result<()> {
        let root = fixture()?;
        let (mut frames, mut control) = test_session(root.field(&mut Cache::default())?);
        // The next field inherits the score and only requests its own jingle.
        let main = song("test-song");
        let jingle = root.define_song("jingle", None)?;
        root.save(
            resonance_content::field_audio::document::MUSIC,
            &BTreeMap::from([(7, main.clone()), (8, jingle.clone())]),
        )?;
        root.mono("audio/music/jingle.flac", &[-5000; 240], RATE)?;
        let mut definition = root.choices()?;
        definition.music.remove(&main);
        definition.music.insert(jingle);
        root.set_choices(&definition)?;
        frames.command(play(7))?;
        let fade = Fade::new(0., 1., 100)?;
        for frame in 0..4000u64 {
            let gain = fade.value_at(frame / CONTROL_FRAMES as u64 * CONTROL_FRAMES as u64);
            let expected = centered_sample(16384).map(|v| v * gain);
            let actual = frames.pcm()?;
            for (a, b) in actual.into_iter().zip(expected) {
                assert!((a - b).abs() < 1e-7);
            }
        }
        control.movie(true)?;
        assert_eq!(frames.peak(2 * BLOCK_FRAMES)?, 0.);
        let player = &frames.track().player.player;
        assert_eq!(
            player.position(),
            4320 % 128,
            "movie muting must leave the FLAC clock running"
        );
        frames.command(AudioCommand::Named(NamedAudioCommand::Music {
            music: main.clone(),
            mode: MusicMode::Background,
        }))?;
        assert_eq!(
            frames.track().player.player.position(),
            4320 % 128,
            "the named request for the playing native track restarted its clock"
        );
        control.movie(false)?;
        control.leave_field()?;
        control.enter_field(root.field(&mut Cache::default())?)?;
        frames.advance(RATE as usize * 2 + BLOCK_FRAMES)?;
        assert_eq!(frames.pcm()?, centered_sample(16384));
        frames.align_block()?;
        frames.at_full_volume(MusicCommand::PlayJingle(8))?;
        frames.expect_recording(&[-5000; 240])?;
        assert_eq!(frames.pcm()?, [0.; 2]);
        assert!(frames.music.is_none());
        assert_eq!(frames.track_keys()[1], Some(&main));
        frames.at_full_volume(MusicCommand::Resume)?;
        while !frames.frame.is_multiple_of(BLOCK_FRAMES as u64) {
            assert_eq!(frames.pcm()?, [0.; 2]);
        }
        assert_eq!(frames.pcm()?, centered_sample(16384));
        frames.command(AudioCommand::Music(MusicCommand::Suspend))?;
        frames.align_block()?;
        assert_eq!(frames.pcm()?, [0.; 2]);
        assert_eq!(frames.track_keys()[1], Some(&main));
        control.check()?;
        Ok(())
    }
}
