//! Recorded music on the mixer's block clock, bypassing the live effects studio.
use super::*;

impl Music {
    fn gain(&self, position: f32) -> f32 {
        let low = position as usize;
        let high = (low + 1).min(127);
        self.gains[low] + (self.gains[high] - self.gains[low]) * position.fract()
    }

    fn gains(
        &self,
        master: Fade,
        level: u8,
        scene: Option<(u8, Fade)>,
    ) -> [f32; CONTROLS_PER_BLOCK] {
        if level == 0 {
            return [0.; CONTROLS_PER_BLOCK];
        }
        let fade = self.fade.with_ceiling(level);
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

    /// Decode on block boundaries but retire the owner at the exact end
    /// frame, even when the last block was only partially filled.
    pub(super) fn advance(
        &mut self,
        frame: u64,
        block: &mut [[f32; 2]; BLOCK_FRAMES],
        master: Fade,
        level: u8,
        battle: Option<&battle::State>,
    ) -> Result<bool> {
        if self.end.is_none() && frame.is_multiple_of(BLOCK_FRAMES as u64) {
            let scene = battle.and_then(|state| state.scene_music(level));
            let gains = self.gains(master, level, scene);
            let length = self.player.block(block, |pcm, quantum| {
                pcm.map(|sample| sample * (gains[quantum] / 32768.))
            })?;
            if length < BLOCK_FRAMES {
                self.end = Some(frame + length as u64);
            }
        }
        if self.end.is_some_and(|end| frame >= end) {
            return Ok(false);
        }
        self.fade.advance(1);
        Ok(!battle.is_some_and(battle::State::stop_music) || self.fade.value() != 0.)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use resonance_content::{field_audio::mix::PATH as MIX, observe};
    const SONG: &str = "audio/music/test-song.flac";

    resonance_content::scenarios! {
        setup { let root = fixture()?; }

        prepared_recordings_survive_cache_adoption_but_not_unrelated_inputs {
            let library = root.library()?;
            let mut startup = Cache::default();
            let first = root.field(&mut startup)?;
            let mut cache = Cache::default();
            cache.adopt_prepared(startup);
            let second = root.field(&mut cache)?;
            assert!(Arc::ptr_eq(first.song(), second.song()));
            let mut snapshot = library.snapshot();
            let cached = |cache: &mut Cache, snapshot: &mut Snapshot, cancel| {
                crate::audio::Recording::cached(&mut cache.recordings, snapshot, SONG, &|| cancel)
            };
            cached(&mut cache, &mut snapshot, false)?;
            assert!(!snapshot.contains_key(SONG), "shared playback cached the whole FLAC");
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
            observe!("edited mix";
                !Arc::ptr_eq(first.song(), changed.song());
                changed.song().gains[0] => 0.;
                changed.song().gains[64] => 0.5;
            );
            root.write(MIX, b"invalid music mix")?;
            assert!(root.field(&mut cache).is_err(), "invalid mix reused a validated recording");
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
            observe!("retired scene";
                old_owner.upgrade().is_none();
                new_owner.upgrade().is_none(), "weak music lookups must not retain retired scenes";
                cached(&mut cache, &mut library.snapshot(), true).is_err();
            );
        }

        recordings_bypass_reverb_keep_queued_handoffs_and_retain_selected_files {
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
        }

        recorded_music_keeps_fades_movie_clock_and_jingle_resume_behavior {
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
            let position = 4320 % 128;
            assert_eq!(frames.track().player.position(), position, "movie mute paused the clock");
            frames.command(AudioCommand::Named(NamedAudioCommand::Music {
                music: main.clone(),
                mode: MusicMode::Background,
            }))?;
            assert_eq!(frames.track().player.position(), position, "named alias restarted the track");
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
        }
    }
}
