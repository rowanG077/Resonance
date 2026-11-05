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
    let pcm: Arc<[i16]> = samples.into_iter().collect();
    Clip {
        samples: pcm.len(),
        bytes: Arc::from([]),
        pcm,
        rate,
        channels,
    }
}
pub(crate) fn test_score() -> Arc<PreparedEffect> {
    let (resources, score, tables) = score_data(1);
    Arc::new(
        Loaded::new(resources, score, tables, [FIELD_REVERB; 2])
            .unwrap()
            .into(),
    )
}
pub(crate) fn test_music_key(id: i16) -> music_resource::Key {
    music_resource::Key::new(format!("audio/music/test-{id}")).unwrap()
}
pub(crate) fn test_insert_music(
    assets: &mut Assets,
    id: i16,
    recording: Arc<crate::audio::Recording>,
    reverb: Option<[f32; 5]>,
) {
    let key = test_music_key(id);
    test_bind(&mut assets.bindings.music, id as u32, key.clone());
    assets.named_music.insert(
        key.clone(),
        MusicSource {
            key,
            recording,
            reverb,
        },
    );
}

fn test_bind<T: resonance_content::resources::Resource>(
    bindings: &mut resonance_content::resources::NativeBindings<T>,
    id: u32,
    key: resonance_content::resources::Key<T>,
) {
    *bindings = resonance_content::resources::NativeBindings::new(
        bindings
            .iter()
            .filter(|(original, _)| *original != id)
            .map(|(id, key)| (id, key.clone()))
            .chain([(id, key)]),
    )
    .unwrap();
}

pub(super) fn test_insert_sound(assets: &mut Assets, id: i16, source: Arc<PreparedEffect>) {
    let key = resonance_content::sound::Key::new(format!("audio/sounds/test-sound-{id}")).unwrap();
    test_bind(&mut assets.bindings.sounds, id as u32, key.clone());
    assets
        .named_sounds
        .insert(key, PreparedSound::Score(source));
}

pub(super) fn test_insert_voice(assets: &mut Assets, id: u32, source: Arc<Clip>) {
    let key = resonance_content::sound::Key::new(format!("audio/sounds/test-voice-{id}")).unwrap();
    test_bind(&mut assets.bindings.voices, id, key.clone());
    assets
        .named_sounds
        .insert(key, PreparedSound::Stream(source));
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
        self.feedback.state.completions.0.lock().unwrap().len()
    }

    pub(super) fn leave_one_slot(&self) -> Result<()> {
        for _ in 1..COMMAND_CAPACITY {
            self.enqueue(Message::Stereo(true))?;
        }
        Ok(())
    }

    pub(super) fn expire_queue(&mut self) {
        self.stalled.as_mut().expect("queue was not blocked").1 -= QUEUE_STALL;
    }

    pub(super) fn fill_queue(&self) {
        while self.enqueue(Message::Stereo(true)).is_ok() {}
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
        Ok(self
            .receive
            .as_ref()
            .context("missing decoder queue")?
            .try_recv()?)
    }

    #[track_caller]
    pub(super) fn assert_queue_empty(&self) {
        assert!(matches!(
            self.receive.as_ref().unwrap().try_recv(),
            Err(mpsc::TryRecvError::Empty)
        ));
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
    test_insert_voice(&mut assets, 7, recorded_voice(vec![16384; samples], 1));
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

pub(super) fn speech(
    ids: impl IntoIterator<Item = u32>,
    sample_rate: Option<u32>,
) -> document::Speech {
    document::Speech {
        ids: ids.into_iter().map(sound_key).collect(),
        sample_rate,
    }
}

impl Package {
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

    pub(super) fn bind_voices<const N: usize>(&self, ids: [u32; N]) -> Result<()> {
        self.save(
            document::SPEECH,
            &BTreeMap::from(ids.map(|id| (id, sound_key(id)))),
        )
    }
}

pub(super) fn fixture() -> Result<Package> {
    let root = Package::base()?;
    let program = crate::audio::fixtures::program("audio/instruments/test.flac");
    root.effect("audio/sounds/test-cue", &program)?;
    root.save(resonance_audio::effect::recipe::TABLES, &program.tables)?;
    let music = root.define_song("test-song", None)?;
    root.save(document::MUSIC, &BTreeMap::from([(7, music.clone())]))?;
    root.save(document::EFFECTS, &BTreeMap::from([(3, sound_key(3))]))?;
    root.bind_voices([65543, 131079])?;
    for (id, name, sample) in [(65543, "archive-a", 12000), (131079, "archive-b", 6000)] {
        let path = format!("audio/speech/{name}/line.flac");
        root.mono(&path, &[sample], RATE)?;
        root.save(
            &sound_key(id).entry_path(),
            &json!({"kind":"voice","source":path}),
        )?;
    }
    let choices = document::Definition {
        music: [music].into(),
        effects: [sound_key(3)].into(),
        speech: vec![speech([65543], Some(32028)), speech([131079], None)],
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
    let linear: Vec<_> = (0..128).map(|value| value as f32 / 127.).collect();
    root.save(resonance_content::field_audio::mix::PATH,&json!({
        "reverbs": {
            "field":{"coloration":0.5,"mix":0.5,"decay_seconds":1.,"damping":0.5,"predelay_seconds":0.},
            "battle":{"coloration":0.5,"mix":0.5,"decay_seconds":2.,"damping":0.5,"predelay_seconds":0.}
        },
        "field_reverbs":{"auxiliary_a":"field","auxiliary_b":"field"},
        "battle_reverbs":{"auxiliary_a":"battle","auxiliary_b":"field"},
        "voice_gains":linear, "music_gains":linear
    }))?;
    root.looped("audio/music/test-song.flac", &[16384; 128], RATE)?;
    root.mono("audio/instruments/test.flac", &[16384], RATE)?;
    Ok(root)
}

// The tests prepare the same field owner used by the real loading pipeline.
impl Cache {
    pub(super) fn capture_fixture(
        &mut self,
        snapshot: &mut resonance_content::library::Snapshot,
    ) -> Result<Arc<Assets>> {
        self.capture_test_field(snapshot, Diagnostics::new(true), || false)
    }

    pub(super) fn capture_test_field(
        &mut self,
        snapshot: &mut resonance_content::library::Snapshot,
        diagnostics: Diagnostics,
        cancelled: impl Fn() -> bool,
    ) -> Result<Arc<Assets>> {
        ensure!(!cancelled(), "audio preparation cancelled");
        let key = resonance_content::field::document::Key::new("fields/iselia")?;
        let field = resonance_content::field::document::Definition::read(snapshot, &key)?;
        self.capture_named(&field.audio, snapshot, diagnostics, cancelled)
    }
}

impl Assets {
    pub(super) fn counts(&self) -> (usize, usize, usize) {
        let sounds = self.named_sounds.values();
        let scores = sounds
            .clone()
            .filter(|sound| sound.effect().is_some())
            .count();
        let voices = sounds.filter(|sound| sound.clip().is_some()).count();
        (self.named_music.len(), scores, voices)
    }

    pub(super) fn song(&self) -> &Arc<crate::audio::Recording> {
        &self.named_music[&song("test-song")].recording
    }

    pub(super) fn instrument(&self) -> Result<&resonance_audio::sample::Sample> {
        let program = self
            .native_sound(3)?
            .program()
            .context("missing instrument")?;
        Ok(&program.resources().samples[&1])
    }

    #[track_caller]
    pub(super) fn assert_voice(&self, id: u32, rate: u32, expected: &[i16]) {
        let voice = self.native_voice(id).expect("voice was not prepared");
        assert_eq!(
            (voice.rate, voice.sample_count()),
            (rate, expected.len()),
            "voice {id}"
        );
        assert_eq!(voice.pcm.as_ref(), expected, "voice {id}");
    }
}

impl Package {
    /// Reopen the namespace on each call, but keep the caller's playback cache.
    pub(super) fn field(&self, cache: &mut Cache) -> Result<Arc<Assets>> {
        cache.capture_fixture(&mut self.library()?.snapshot())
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
