//! Inputs and mixer observations shared by field, battle and validation scenarios.
use super::*;
use resonance_content::field_audio::document;
use serde_json::json;

pub(super) use crate::test_support::installed_assets as asset_root;
pub(super) fn asset_root_or(directory: &str) -> std::path::PathBuf {
    asset_root().unwrap_or_else(|_| {
        Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../../local")
            .join(directory)
    })
}

pub(super) fn test_session(assets: impl Into<Arc<Assets>>) -> (Frames, Control) {
    let (source, control) = assets.into().session();
    (source.decoder(), control)
}

pub(super) fn play(id: u16) -> AudioCommand {
    AudioCommand::Music(MusicCommand::Play(id))
}

pub(super) fn test_sound(id: i16, slot: Option<u8>) -> AudioCommand {
    sound_at(id, slot, 64, 127)
}

pub(super) fn sound_at(id: i16, slot: Option<u8>, pan: u8, volume: u8) -> AudioCommand {
    AudioCommand::Sound {
        id,
        slot,
        pan,
        volume,
    }
}

pub(super) fn recorded_voice(samples: impl IntoIterator<Item = i16>, channels: usize) -> Arc<Clip> {
    Arc::new(test_clip(samples, RATE, channels))
}

pub(super) fn music_volume(volume: u8, duration_ticks: u32) -> AudioCommand {
    AudioCommand::MusicVolume {
        volume,
        duration_ticks,
    }
}

pub(super) fn tracked_voice(resource: u32) -> (AudioCommand, Arc<AtomicBool>) {
    let token = Arc::new(AtomicBool::new(false));
    let command = AudioCommand::Voice {
        resource,
        completion: Some(token.clone()),
    };
    (command, token)
}

pub(super) fn test_clip(
    samples: impl IntoIterator<Item = i16>,
    rate: u32,
    channels: usize,
) -> Clip {
    let pcm = samples.into_iter().collect::<Vec<_>>();
    let format = Format {
        frames: pcm.len().checked_div(channels).unwrap_or_default() as u32,
        sample_rate: rate,
        channels: channels as u16,
    };
    Clip {
        bytes: Arc::from([]),
        page: Arc::new(Page::resident(format, pcm)),
        rate,
    }
}
pub(crate) fn test_score() -> Arc<PreparedEffect> {
    Arc::new(score_data(1, [FIELD_REVERB; 2]).load().into())
}
pub(crate) fn test_music_key(id: i16) -> music_resource::Key {
    music_resource::Key::new(format!("audio/music/test-{id}")).unwrap()
}
impl Assets {
    pub(crate) fn add_music(
        &mut self,
        id: i16,
        recording: Arc<crate::audio::Recording>,
        reverb: Option<[f32; 5]>,
    ) {
        let key = test_music_key(id);
        self.bindings.music.replace_for_test(id as u32, key.clone());
        self.named_music.insert(
            key.clone(),
            MusicSource {
                key,
                recording,
                reverb,
            },
        );
    }

    pub(super) fn add_sound(&mut self, id: i16, source: Arc<PreparedEffect>) {
        let key =
            resonance_content::sound::Key::new(format!("audio/sounds/test-sound-{id}")).unwrap();
        self.bindings
            .sounds
            .replace_for_test(id as u32, key.clone());
        self.named_sounds.insert(key, PreparedSound::Score(source));
    }

    pub(super) fn add_voice(&mut self, id: u32, source: Arc<Clip>) {
        let key =
            resonance_content::sound::Key::new(format!("audio/sounds/test-voice-{id}")).unwrap();
        self.bindings.voices.replace_for_test(id, key.clone());
        self.named_sounds.insert(key, PreparedSound::Stream(source));
    }
}

pub(super) use crate::audio::fixtures::test_music;

pub(super) const FIELD_REVERB: [f32; 5] = [0.5, 0.5, 1., 0.5, 0.];

pub(super) fn synthetic_assets() -> Assets {
    Assets {
        reverbs: [FIELD_REVERB; 2],
        voice_gains: [1.; 128],
        prepared: true,
        ..Assets::silent(Diagnostics::new(true))
    }
}

impl Control {
    pub(super) fn leave_field(&mut self) -> Result<()> {
        self.commit(None, self.settings, &[], true)
    }

    pub(super) fn enter_field(&mut self, assets: impl Into<Arc<Assets>>) -> Result<()> {
        self.commit(Some((assets.into(), true)), self.settings, &[], false)
    }

    pub(super) fn levels(&mut self, levels: [u8; 3]) -> Result<()> {
        self.commit(
            None,
            Settings {
                levels,
                ..self.settings
            },
            &[],
            false,
        )
    }

    pub(super) fn movie(&mut self, movie: bool) -> Result<()> {
        self.commit(
            None,
            Settings {
                movie,
                ..self.settings
            },
            &[],
            false,
        )
    }

    pub(super) fn queue_voice(&self, id: u32) -> Result<Arc<AtomicBool>> {
        let (command, completed) = tracked_voice(id);
        self.send(command)?;
        Ok(completed)
    }

    /// Check both sides of the consumption boundary, including the frame
    /// immediately before a stop, replacement or natural completion.
    #[track_caller]
    pub(super) fn assert_finished_at(&self, token: &AtomicBool, frame: u64) {
        self.acknowledge_frames(frame - 1);
        assert!(
            !token.load(Ordering::Acquire),
            "completed before frame {frame}"
        );
        self.acknowledge_frames(frame);
        assert!(
            token.load(Ordering::Acquire),
            "still pending at frame {frame}"
        );
    }

    pub(super) fn pending_completions(&self) -> usize {
        self.feedback.queue().completions.len()
    }

    pub(super) fn leave_one_slot(&self) -> Result<()> {
        for _ in 1..COMMAND_CAPACITY {
            self.enqueue(Message::Script(AudioCommand::StopSound(255)))?;
        }
        Ok(())
    }

    pub(super) fn expire_queue(&mut self) {
        self.stalled.as_mut().expect("queue was not blocked").1 -= QUEUE_STALL;
    }
}

impl Feedback {
    pub(super) fn fill_queue(&self) {
        while self
            .enqueue(Message::Script(AudioCommand::StopSound(255)))
            .is_ok()
        {}
    }
}

impl Frames {
    #[track_caller]
    pub(super) fn track(&self) -> &Music {
        self.music.as_ref().expect("expected an active music track")
    }

    pub(super) fn track_keys(&self) -> [Option<&music_resource::Key>; 2] {
        [
            self.music.as_ref().map(|m| &m.key),
            self.background_music.as_ref().map(|m| &m.key),
        ]
    }

    pub(super) fn at_full_volume(&mut self, song: MusicCommand) -> Result<()> {
        self.command(AudioCommand::Music(song))?;
        self.command(music_volume(127, 0))
    }

    pub(super) fn message(&self) -> Result<Message> {
        self.feedback
            .queue()
            .messages
            .pop_front()
            .context("missing queued cue")
    }

    #[track_caller]
    pub(super) fn assert_queue_empty(&self) {
        assert!(self.batch.is_empty() && self.feedback.queue().messages.is_empty());
    }

    pub(super) fn peak(&mut self, count: usize) -> Result<f32> {
        self.render_until(self.frame + count as u64)
    }

    pub(super) fn expect_recording(&mut self, samples: &[i16]) -> Result<()> {
        for &sample in samples {
            assert_eq!(
                self.pcm()?,
                centered_sample(sample),
                "PCM frame {}",
                self.frame
            );
        }
        Ok(())
    }

    pub(super) fn align_block(&mut self) -> Result<()> {
        while !self.frame.is_multiple_of(BLOCK_FRAMES as u64) {
            self.pcm()?;
        }
        Ok(())
    }

    pub(super) fn check_studio(
        &mut self,
        reference: &mut Studio,
        inputs: impl IntoIterator<Item = BusFrame>,
    ) -> usize {
        let mut audible = 0;
        for (frame, buses) in inputs.into_iter().enumerate() {
            let expected = reference.process(buses);
            assert_eq!(self.studio.process(buses), expected, "studio frame {frame}");
            audible += usize::from(expected != [0; 2]);
        }
        audible
    }

    pub(super) fn check_return(&mut self, reference: &mut Studio, count: usize) -> Result<usize> {
        let mut audible = 0;
        for i in 0..count {
            let expected = reference.process([[0; 2]; 3]);
            audible += usize::from(expected != [0; 2]);
            assert_eq!(
                self.pcm()?,
                expected.map(|v| (v as f32 / 32768.).clamp(-1., 1.)),
                "return {i}"
            );
        }
        Ok(audible)
    }

    pub(super) fn advance(&mut self, count: usize) -> Result<()> {
        self.peak(count).map(|_| ())
    }

    pub(super) fn compare(&mut self, reference: &mut Self, count: usize) -> Result<f32> {
        let mut peak = 0_f32;
        for _ in 0..count {
            let frame = self.pcm()?;
            assert_eq!(frame, reference.pcm()?, "frame {}", self.frame);
            peak = peak.max(frame[0].abs()).max(frame[1].abs());
        }
        Ok(peak)
    }

    #[track_caller]
    pub(super) fn assert_music(&self, key: &music_resource::Key) {
        assert_eq!(self.music.as_ref().map(|music| &music.key), Some(key));
    }
}

pub(super) fn voice_assets(diagnostics: Diagnostics, samples: usize) -> Assets {
    let mut assets = synthetic_assets();
    assets.diagnostics = diagnostics;
    assets.add_voice(7, recorded_voice(vec![16384; samples], 1));
    assets
}

const FIELD: &str = "fields/iselia/field.jsonc";

pub(super) fn flac(values: &[i16], rate: u32) -> Result<Vec<u8>> {
    resonance_formats::flac::encode(1, rate, values, None)
}

pub(super) fn centered_sample(sample: i16) -> [f32; 2] {
    [f32::from(sample) * std::f32::consts::FRAC_1_SQRT_2 / 32768.; 2]
}

pub(super) fn music_ramp() -> Vec<i16> {
    (0..10000)
        .map(|i| ((i % 1000) * 20 - 9000) as i16)
        .collect()
}

pub(super) fn song(name: &str) -> music_resource::Key {
    music_resource::Key::new(format!("audio/music/{name}")).unwrap()
}

pub(super) fn sound_key(id: u32) -> sound::Key {
    let name = match id {
        3 => "test-cue",
        65543 => "archive-a",
        131079 => "archive-b",
        42 => "skit-arrival",
        43 => "skit-pause",
        _ => panic!("unknown fixture sound {id}"),
    };
    sound::Key::new(format!("audio/sounds/{name}")).unwrap()
}

impl Overlay {
    pub(super) fn define_song(
        &self,
        name: &str,
        reverb: Option<[f32; 5]>,
    ) -> Result<music_resource::Key> {
        let key = song(name);
        let definition = music_resource::Definition {
            file: format!("audio/music/{name}.flac"),
            reverb: reverb.map(Into::into),
        };
        self.save(&key.entry_path(), &definition)?;
        Ok(key)
    }

    pub(super) fn voice(&self, id: u32, source: impl serde::Serialize) -> Result<()> {
        self.save(
            sound_key(id).entry_path(),
            json!({"kind":"voice","source":source}),
        )
    }
    pub(super) fn bind_voices<const N: usize>(&self, ids: [u32; N]) -> Result<()> {
        self.save(
            document::SPEECH,
            &BTreeMap::from(ids.map(|id| (id, sound_key(id)))),
        )
    }
}

pub(super) const INSTRUMENT: &str = "audio/instruments/test.flac";
pub(super) const FIRST_LINE: &str = "audio/speech/archive-a/line.flac";

pub(super) fn fixture() -> Result<Overlay> {
    let root = Overlay::base()?;
    let program = crate::audio::fixtures::program(INSTRUMENT);
    root.effect("audio/sounds/test-cue", &program)?;
    let music = root.define_song("test-song", None)?;
    root.save(document::MUSIC, &BTreeMap::from([(7, music.clone())]))?;
    root.save(document::EFFECTS, &BTreeMap::from([(3, sound_key(3))]))?;
    root.bind_voices([65543, 131079])?;
    for (id, name, sample) in [(65543, "archive-a", 12000), (131079, "archive-b", 6000)] {
        let path = format!("audio/speech/{name}/line.flac");
        root.mono(&path, &[sample], RATE)?;
        root.voice(id, path)?;
    }
    let choices = document::Definition {
        music: [music].into(),
        effects: [sound_key(3)].into(),
        speech: [sound_key(131079)].into(),
        speech_rates: [(sound_key(65543), 32028)].into(),
        ..Default::default()
    };
    root.save("bindings/fields.jsonc", &json!({"330":"fields/iselia"}))?;
    root.save(
        FIELD,
        &json!({
            "script":"fields/iselia/scenario.sym",
            "scene":"fields/iselia/scene.jsonc", "collision":"fields/iselia/collision.glb",
            "actors":"fields/iselia/actors.jsonc", "audio":choices, "movies":[]
        }),
    )?;
    let battle = [[0.5, 0.5, 2., 0.5, 0.], FIELD_REVERB];
    root.audio_tables([FIELD_REVERB; 2], battle)?;
    root.looped("audio/music/test-song.flac", &[16384; 128], RATE)?;
    root.mono(INSTRUMENT, &[16384], RATE)?;
    Ok(root)
}

// The tests prepare the same field owner used by the real loading pipeline.
impl Cache {
    pub(super) fn capture_fixture(
        &mut self,
        snapshot: &mut resonance_content::library::Snapshot,
    ) -> Result<Arc<Assets>> {
        snapshot.check()?;
        let key = resonance_content::field::document::Key::new("fields/iselia")?;
        let field = resonance_content::field::document::Definition::read(snapshot, &key)?;
        self.capture_named(&field.audio, snapshot)
    }
}

impl Assets {
    pub(super) fn counts(&self) -> (usize, usize, usize) {
        let scores = self
            .named_sounds
            .values()
            .filter(|s| s.effect().is_some())
            .count();
        (
            self.named_music.len(),
            scores,
            self.named_sounds.len() - scores,
        )
    }

    pub(super) fn voice_rates(&self) -> Result<Vec<(sound::Key, u32)>> {
        self.named_sounds
            .iter()
            .map(|(key, sound)| Ok((key.clone(), sound.clip().context("expected voice")?.rate)))
            .collect()
    }

    pub(super) fn song(&self) -> &Arc<crate::audio::Recording> {
        &self.named_music[&song("test-song")].recording
    }

    pub(super) fn instrument(&self) -> Result<&resonance_audio::sample::Sample> {
        let program = self
            .native_sound(3)?
            .program()
            .context("missing instrument")?;
        Ok(&program.resources().samples[&2])
    }

    #[track_caller]
    pub(super) fn assert_voice(&self, id: u32, rate: u32, expected: &[i16]) {
        let voice = self.native_voice(id).expect("voice was not prepared");
        assert_eq!(
            (voice.rate, voice.sample_count()),
            (rate, expected.len()),
            "voice {id}"
        );
        assert_eq!(voice.page.pcm.as_slice(), expected, "voice {id}");
    }
}

impl Overlay {
    /// Reopen the namespace on each call, but keep the caller's playback cache.
    pub(super) fn field(&self, cache: &mut Cache) -> Result<Arc<Assets>> {
        cache.capture_fixture(&mut self.library()?.prepare(Diagnostics::new(true), &|| false))
    }

    pub(super) fn choices(&self) -> Result<document::Definition> {
        Ok(self
            .read::<resonance_content::field::document::Definition>(FIELD)?
            .audio)
    }

    pub(super) fn set_choices(&self, audio: &document::Definition) -> Result<()> {
        let mut field: serde_json::Value = self.read(FIELD)?;
        field["audio"] = serde_json::to_value(audio)?;
        self.save(FIELD, &field)
    }
}
