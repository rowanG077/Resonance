//! Field audio adapter: recorded music, live cue lifetimes and spoken lines.
//! The same source feeds Bevy and the device-free recorder.
use crate::audio_output::{PlaybackSettings, Player as AudioPlayer};
use resonance_playback::{ChannelCount, Decodable, SampleRate, Source};
#[path = "battle_audio.rs"]
pub(crate) mod battle;
mod effects;
mod music;
#[cfg(test)]
mod named_tests;
mod voices;
use music::MusicPlayer;
#[path = "field_audio_record.rs"]
mod record;
#[path = "field_audio_validation.rs"]
pub(super) mod validation;
#[cfg(test)]
#[path = "field_voice_tests.rs"]
mod voice_tests;
use anyhow::{Context as ContextExt, Result, ensure};
use bevy::prelude::*;
pub use record::record_field_audio;
#[cfg(test)]
use resonance_audio::package::Loaded;
use resonance_audio::{
    BLOCK_FRAMES, CONTROL_FRAMES, CONTROLS_PER_BLOCK,
    effect::{Definition as EffectDefinition, Prepared as PreparedEffect, Stream},
    reverb::Studio,
    sequence::{BusFrame, LiveControls, shared::Synthesizer},
    volume::Fade,
};
use resonance_content::{diagnostics::Diagnostics, music as music_resource, sound};
use resonance_events::{AudioCommand, MusicCommand, MusicMode, NamedAudioCommand};
use resonance_game::clock::{UPDATE_RATE_DENOMINATOR, UPDATE_RATE_NUMERATOR};
use std::{
    collections::{BTreeMap, VecDeque},
    sync::{
        Arc, Mutex,
        atomic::{AtomicBool, AtomicU64, Ordering},
        mpsc::{self, Receiver, SyncSender},
    },
    time::Duration,
};
#[cfg(test)]
use std::{fs, path::Path};

const RATE: u32 = resonance_audio::SOURCE_RATE;
pub(super) const PCM_SPEC: hound::WavSpec = hound::WavSpec {
    channels: 2,
    sample_rate: RATE,
    bits_per_sample: 16,
    sample_format: hound::SampleFormat::Int,
};
pub(super) struct Clip {
    bytes: Arc<[u8]>,
    pcm: Arc<[i16]>,
    samples: usize,
    rate: u32,
    channels: usize,
}
impl Clip {
    fn capture(
        voice: &resonance_content::field_audio::Voice,
        read: &mut impl FnMut(&str, usize) -> Result<Arc<[u8]>>,
    ) -> Result<Arc<Self>> {
        voice.validate()?;
        let count = voice.frames as usize * usize::from(voice.channels);
        let bytes = read(&voice.path, count * 2 + 1024 * 1024)?;
        Ok(Arc::new(Self::prepare(bytes, voice)?))
    }

    fn silence(
        clock: resonance_content::field_audio::speech::Clock,
        rate: Option<u32>,
    ) -> Result<Self> {
        clock.validate()?;
        let rate = rate.unwrap_or(clock.sample_rate);
        ensure!(
            (8000..=96000).contains(&rate),
            "invalid silence playback rate"
        );
        Ok(Self {
            bytes: Arc::from([]),
            pcm: Arc::from([]),
            samples: clock.frames as usize * usize::from(clock.channels),
            rate,
            channels: usize::from(clock.channels),
        })
    }
    pub(super) fn prepare(
        bytes: Arc<[u8]>,
        voice: &resonance_content::field_audio::Voice,
    ) -> Result<Self> {
        let reader = resonance_content::flac::Reader::from_bytes(&bytes)?;
        let spec = reader.format();
        ensure!(
            spec.channels == voice.channels
                && spec.sample_rate == voice.source_sample_rate
                && spec.frames == voice.frames,
            "FLAC clip format differs from metadata"
        );
        let samples = voice.frames as usize * usize::from(voice.channels);
        let pcm = reader.decode(samples)?.into();
        Ok(Self {
            bytes,
            pcm,
            samples,
            rate: voice.sample_rate,
            channels: usize::from(voice.channels),
        })
    }

    fn sample_count(&self) -> usize {
        self.samples
    }

    fn duration_ticks(&self) -> u32 {
        let seconds = self.sample_count() as f64 / self.channels as f64 / f64::from(self.rate);
        (seconds * resonance_game::clock::UPDATE_HZ).ceil() as u32
    }

    fn value(&self, sample: usize) -> i16 {
        self.pcm.get(sample).copied().unwrap_or(0)
    }

    pub(super) fn sample(
        &self,
        position: u64,
        denominator: u32,
        pan: [f32; 2],
    ) -> Option<[f32; 2]> {
        let index = (position / u64::from(denominator)) as usize;
        let count = self.sample_count() / self.channels;
        if index >= count {
            return None;
        }
        let fraction = (position % u64::from(denominator)) as f32 / denominator as f32;
        Some(std::array::from_fn(|channel| {
            let source = channel.min(self.channels - 1);
            let a = f32::from(self.value(index * self.channels + source));
            let b = f32::from(self.value((index + 1).min(count - 1) * self.channels + source));
            (a + (b - a) * fraction) / 32768.0 * pan[channel]
        }))
    }
}
#[cfg(test)]
fn test_clip(samples: impl IntoIterator<Item = i16>, rate: u32, channels: usize) -> Clip {
    let pcm: Arc<[i16]> = samples.into_iter().collect();
    Clip {
        samples: pcm.len(),
        bytes: Arc::from([]),
        pcm,
        rate,
        channels,
    }
}
#[cfg(test)]
pub(crate) fn test_score() -> Arc<PreparedEffect> {
    test_score_kind(resonance_audio::data::ScoreOrigin::SoundEffect)
}
#[cfg(test)]
pub(crate) fn test_music_key(id: i16) -> resonance_content::music::Key {
    resonance_content::music::Key::new(format!("audio/music/test-{id}")).unwrap()
}
#[cfg(test)]
pub(crate) fn test_insert_music(
    assets: &mut Assets,
    id: i16,
    recording: Arc<crate::audio::Recording>,
    reverb: Option<[f32; 5]>,
) {
    let key = test_music_key(id);
    test_bind(&mut assets.bindings.music, id as u32, key.clone());
    assets
        .named_recordings
        .insert(key.clone(), recording.clone());
    assets.named_reverbs.insert(key, reverb);
}

#[cfg(test)]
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

#[cfg(test)]
fn test_insert_sound(assets: &mut Assets, id: i16, source: Arc<PreparedEffect>) {
    let key = resonance_content::sound::Key::new(format!("audio/sounds/test-sound-{id}")).unwrap();
    test_bind(&mut assets.bindings.sounds, id as u32, key.clone());
    assets
        .named_sounds
        .insert(key, PreparedSound::Score(source));
}

#[cfg(test)]
fn test_insert_voice(assets: &mut Assets, id: u32, source: Arc<Clip>) {
    let key = resonance_content::sound::Key::new(format!("audio/sounds/test-voice-{id}")).unwrap();
    test_bind(&mut assets.bindings.voices, id, key.clone());
    assets
        .named_sounds
        .insert(key, PreparedSound::Stream(source));
}

#[cfg(test)]
pub(crate) fn test_music() -> Arc<crate::audio::Recording> {
    crate::audio::Recording::test(&[[12000; 2]; 160], Some(0..160))
        .unwrap()
        .0
}
#[cfg(test)]
fn test_score_kind(origin: resonance_audio::data::ScoreOrigin) -> Arc<PreparedEffect> {
    let (resources, score, tables) = test_score_data(origin);
    Arc::new(
        Loaded::new(resources, score, tables, [[0.5, 0.5, 1., 0.5, 0.]; 2])
            .unwrap()
            .into(),
    )
}
#[cfg(test)]
pub(crate) fn test_score_data(
    origin: resonance_audio::data::ScoreOrigin,
) -> (
    resonance_audio::data::Resources,
    resonance_audio::data::Score,
    resonance_audio::music_voice::Tables,
) {
    use resonance_audio::{data::*, envelope, music_voice::Controls, sample::Sample};
    let volume: Vec<_> = (0..129)
        .map(|index| (index as f32 / 127.).min(1.))
        .collect();
    (
 Resources {
            programs: [(1, vec![
                Command::Interpolation { mode: Interpolation::Direct, coefficients: 0 },
                Command::VolumeControl { value: 16383 },
                Command::Envelope { envelope: Envelope::Ordinary(envelope::Parameters::default()) },
                Command::StartSample { sample: 1 },
                Command::Wait { milliseconds: None, from_start: false, key_off: false, sample_end: false },
            ])].into(),
            samples: [(1, Arc::new(Sample {
                key: 60, rate: 32000, pcm: vec![12000; 160],
                loop_start: 0, loop_length: 160, loop_pcm: vec![12000; 160],
            }))].into(),
        },
        Score {
            origin,
            initial_bpm_1024: 120 * 1024, loop_start_tick: 0, end_tick: u32::from(u16::MAX),
            tempos: vec![], controls: [Controls::default(); 16],
            first_events: vec![Event {
                tick: 0, channel: 0,
                kind: EventKind::Notes {
                    source: match origin {
                        ScoreOrigin::Sequence => VoiceSource::Sequence { group: 1, program: 1, drums: false },
                        ScoreOrigin::SoundEffect => VoiceSource::SoundEffect { id: 1 },
                    },
                    voices: vec![Note { macro_id: 1, key: 60, velocity: 127, pan: 64, priority: 9, max_voices: 1 }],
                    length: u16::MAX,
                },
            }],
            loop_events: vec![],
        },
        serde_json::from_value(serde_json::json!({
            "mix": {"volume": volume, "alternate_volume": volume,
                "pan": vec![1.; 4], "volume_16_scale": 1. / (127 << 16) as f32,
                "controller_14_scale": 1. / 16383., "pan_16_scale": 1. / (63 << 16) as f32},
            "dls": {"attenuation": vec![0; 194], "inverse": vec![0; 1024], "sustain": vec![0.; 128]},
            "modulation": {"sine": vec![0; 1024], "tremolo": vec![1.; 5]},
            "coefficients": vec![0; 2048],
        })).unwrap(),
    )
}
#[derive(Clone)]
pub(super) struct Assets {
    diagnostics: Diagnostics,
    named_recordings: BTreeMap<resonance_content::music::Key, Arc<crate::audio::Recording>>,
    named_sounds: BTreeMap<sound::Key, PreparedSound>,
    named_reverbs: BTreeMap<resonance_content::music::Key, Option<[f32; 5]>>,
    voice_gains: [f32; 128],
    reverbs: [[f32; 5]; 2],
    prepared: bool,
    bindings: resonance_content::field_audio::document::Bindings,
}

/// A persisted reference selects a sound owner. A playback command also requires its role.
pub(super) enum AudioResource {
    Music(music_resource::Key),
    Sound(sound::Key, Option<sound::Role>),
}

#[derive(Default)]
pub(super) struct Cache {
    recordings: crate::audio::recording::Cache,
    samples: resonance_audio::package::SampleCache,
    effects: effects::Cache,
    voices: voices::Cache,
}

#[derive(Clone)]
pub(super) enum PreparedSound {
    Score(Arc<PreparedEffect>),
    Stream(Arc<Clip>),
}

impl PreparedSound {
    pub(super) fn owner(&self) -> std::sync::Weak<dyn std::any::Any + Send + Sync> {
        match self {
            Self::Score(effect) => observe_source(effect),
            Self::Stream(clip) => observe_source(clip),
        }
    }

    fn effect(&self) -> Option<&Arc<PreparedEffect>> {
        match self {
            Self::Score(effect) => Some(effect),
            Self::Stream(_) => None,
        }
    }

    fn clip(&self) -> Option<&Arc<Clip>> {
        match self {
            Self::Stream(clip) => Some(clip),
            Self::Score(_) => None,
        }
    }
}

impl Cache {
    pub(crate) fn warm_music(
        &mut self,
        common: &resonance_game::battle::encounter::Common,
        snapshot: &mut resonance_content::library::Snapshot,
        cancelled: &impl Fn() -> bool,
    ) -> Result<Vec<Arc<crate::audio::Recording>>> {
        let mut recordings = Vec::new();
        for id in common.common_music() {
            let music = snapshot
                .capture_resource(&id)
                .with_context(|| format!("common battle music {id} is not declared"))?;
            if let Some(recording) = common.files.diagnostics().preload(
                &format!("common battle music {id}"),
                cancelled,
                || self.recordings.capture(snapshot, &music.file, cancelled),
            )? {
                recordings.push(recording);
            }
        }
        Ok(recordings)
    }
    #[cfg(test)]
    pub(crate) fn effect_cache_hits(&self) -> usize {
        self.effects.hits()
    }

    #[cfg(test)]
    pub(crate) fn voice_cache_hits(&self) -> usize {
        self.voices.hits()
    }

    pub(crate) fn warm_sounds<'a>(
        &mut self,
        keys: impl IntoIterator<Item = &'a sound::Key>,
        common: &resonance_game::battle::encounter::Common,
        snapshot: &mut resonance_content::library::Snapshot,
        cancelled: &impl Fn() -> bool,
    ) -> Result<Vec<PreparedSound>> {
        let mut sounds = Vec::new();
        for key in keys {
            ensure!(!cancelled(), "common battle audio preparation cancelled");
            let sound = common.audio.capture_sound(key, snapshot)?;
            let kind = match sound {
                sound::Definition::Effect { .. } => "sound",
                sound::Definition::Voice { .. } => "speech",
            };
            if let Some(prepared) = common.files.diagnostics().preload(
                &format!("common battle {kind} {key}"),
                cancelled,
                || self.prepare_sound(key, &sound, common.audio.audio.reverbs, snapshot, cancelled),
            )? {
                sounds.push(prepared);
            }
        }
        ensure!(!cancelled(), "common battle audio preparation cancelled");
        Ok(sounds)
    }

    fn prepare_sound(
        &mut self,
        key: &sound::Key,
        sound: &sound::Definition,
        reverbs: [[f32; 5]; 2],
        snapshot: &mut resonance_content::library::Snapshot,
        cancelled: &impl Fn() -> bool,
    ) -> Result<PreparedSound> {
        let mut read = |path: &str, limit| {
            ensure!(!cancelled(), "audio preparation cancelled");
            snapshot.read(path, limit)
        };
        match sound {
            sound::Definition::Effect { file } => self
                .effects
                .prepare(file, reverbs, &mut read, &mut self.samples)
                .map(PreparedSound::Score)
                .with_context(|| format!("audio resource {key}: {file}")),
            sound::Definition::Voice { source, .. } => self
                .voices
                .prepare(sound, &mut read)
                .map(PreparedSound::Stream)
                .with_context(|| format!("speech {key}: {source:?}")),
        }
    }
    pub(crate) fn adopt_prepared(&mut self, other: Self) {
        self.recordings.adopt(other.recordings);
        self.effects.adopt(other.effects);
        self.voices.adopt(other.voices);
    }

    /// Prepare an editable bank from the same snapshot as its field. All nested
    /// program/sample paths are discovered here; no persisted inventory or
    /// declared digest is consulted.
    pub(crate) fn augment_named<'a>(
        &mut self,
        assets: &mut Arc<Assets>,
        references: impl IntoIterator<Item = &'a symphonia_script::authored::AssetReference>,
        snapshot: &mut resonance_content::library::Snapshot,
        cancelled: &impl Fn() -> bool,
    ) -> Result<()> {
        let resources = references
            .into_iter()
            .filter_map(|reference| {
                Some(match reference.family.as_str() {
                    "sound" => sound::Key::new(reference.key.clone())
                        .map(|key| AudioResource::Sound(key, None)),
                    "music" => {
                        music_resource::Key::new(reference.key.clone()).map(AudioResource::Music)
                    }
                    _ => return None,
                })
            })
            .collect::<Result<Vec<_>>>()?;
        self.augment(assets, resources, snapshot, cancelled)
    }

    pub(super) fn augment(
        &mut self,
        assets: &mut Arc<Assets>,
        resources: Vec<AudioResource>,
        snapshot: &mut resonance_content::library::Snapshot,
        cancelled: &impl Fn() -> bool,
    ) -> Result<()> {
        use resonance_content::field_audio::document::{Bindings, Resolved};

        let mut selected = Resolved::default();
        for resource in resources {
            match resource {
                AudioResource::Sound(key, role) => {
                    if let Some(role) = role {
                        sound::require_role(snapshot.library(), &key, role)?;
                    }
                    if !assets.named_sounds.contains_key(&key)
                        && !selected.sounds.contains_key(&key)
                    {
                        let definition = snapshot.capture_resource(&key)?;
                        selected.sounds.insert(key, definition);
                    }
                }
                AudioResource::Music(key) => {
                    if !assets.named_recordings.contains_key(&key)
                        && !selected.music.contains_key(&key)
                    {
                        let definition = snapshot.capture_resource(&key)?;
                        selected.music.insert(key, definition);
                    }
                }
            }
        }
        if selected.sounds.is_empty() && selected.music.is_empty() {
            return Ok(());
        }
        selected.bindings = Bindings::capture(snapshot)?;
        let environment = resonance_content::field_audio::mix::Environment {
            voice_gains: assets.voice_gains,
            reverbs: assets.reverbs,
        };
        let extra = Arc::unwrap_or_clone(self.capture_resolved(
            &environment,
            selected,
            snapshot,
            assets.diagnostics.clone(),
            cancelled,
        )?);
        let assets = Arc::make_mut(assets);
        assets.named_recordings.extend(extra.named_recordings);
        assets.named_sounds.extend(extra.named_sounds);
        assets.named_reverbs.extend(extra.named_reverbs);
        assets.bindings = extra.bindings;
        Ok(())
    }
    pub(crate) fn capture_named(
        &mut self,
        definition: &resonance_content::field_audio::document::Definition,
        snapshot: &mut resonance_content::library::Snapshot,
        diagnostics: Diagnostics,
        cancelled: impl Fn() -> bool,
    ) -> Result<Arc<Assets>> {
        ensure!(!cancelled(), "audio preparation cancelled");
        let environment = definition.environment(snapshot)?;
        let resolved = definition.resolve(snapshot).context("audio choices")?;
        self.capture_resolved(&environment, resolved, snapshot, diagnostics, &cancelled)
    }

    /// Skit clocks select the same declared Sound owners as ordinary speech.
    pub(crate) fn capture_skits(
        &mut self,
        assets: &mut Arc<Assets>,
        skits: &resonance_content::skit::SkitCatalog,
        mut references: Vec<symphonia_script::authored::AssetReference>,
        snapshot: &mut resonance_content::library::Snapshot,
        cancelled: &impl Fn() -> bool,
    ) -> Result<()> {
        ensure!(!cancelled(), "skit audio preparation cancelled");
        references.extend(skits.voices.keys().map(|key| {
            symphonia_script::authored::AssetReference {
                family: "sound".into(),
                key: key.as_str().into(),
            }
        }));
        self.augment_named(assets, &references, snapshot, cancelled)?;
        Arc::make_mut(assets).bindings.voices = skits.voice_bindings.clone();
        ensure!(!cancelled(), "skit audio preparation cancelled");
        Ok(())
    }

    pub(crate) fn capture_resolved(
        &mut self,
        definition: &resonance_content::field_audio::mix::Environment,
        resolved: resonance_content::field_audio::document::Resolved,
        snapshot: &mut resonance_content::library::Snapshot,
        diagnostics: Diagnostics,
        cancelled: &impl Fn() -> bool,
    ) -> Result<Arc<Assets>> {
        ensure!(!cancelled(), "audio preparation cancelled");
        self.samples.prune();
        self.effects.prune();
        self.voices.prune();
        let mut assets = Assets {
            voice_gains: definition.voice_gains,
            reverbs: definition.reverbs,
            prepared: true,
            bindings: resolved.bindings,
            ..Assets::silent(diagnostics.clone())
        };
        for (id, music) in resolved.music {
            let path = music.file;
            assets
                .named_reverbs
                .insert(id.clone(), music.reverb.map(Into::into));
            ensure!(!cancelled(), "audio preparation cancelled");
            let prepared = self
                .recordings
                .capture(snapshot, &path, cancelled)
                .with_context(|| format!("music resource {id}: {path}"));
            ensure!(!cancelled(), "audio preparation cancelled");
            assets.named_recordings.insert(id, prepared?);
        }
        for (id, sound) in resolved.sounds {
            ensure!(!cancelled(), "audio preparation cancelled");
            let prepared = self.prepare_sound(&id, &sound, definition.reverbs, snapshot, cancelled);
            ensure!(!cancelled(), "audio preparation cancelled");
            assets.named_sounds.insert(id, prepared?);
        }
        // Original field selectors use signed16-bit commands. Keep their
        // preparation bound without materializing a second set of owners.
        for (id, key) in assets.bindings.music.iter() {
            if assets.named_recordings.contains_key(key) {
                i16::try_from(id)?;
            }
        }
        for (id, key) in assets.bindings.sounds.iter() {
            if matches!(assets.named_sounds.get(key), Some(PreparedSound::Score(_))) {
                i16::try_from(id)?;
            }
        }
        Ok(Arc::new(assets))
    }
}

pub(crate) fn observe_source<T: std::any::Any + Send + Sync>(
    source: &Arc<T>,
) -> std::sync::Weak<dyn std::any::Any + Send + Sync> {
    let source: Arc<dyn std::any::Any + Send + Sync> = source.clone();
    Arc::downgrade(&source)
}
impl Assets {
    /// A language change must retain lazy and script-selected owners as well
    /// as the scene's initial bank. Resolve all of them in the new library.
    pub(super) fn references(
        &self,
    ) -> impl Iterator<Item = symphonia_script::authored::AssetReference> {
        use symphonia_script::authored::AssetReference;
        self.named_recordings
            .keys()
            .map(|key| AssetReference {
                family: "music".into(),
                key: key.as_str().into(),
            })
            .chain(self.named_sounds.keys().map(|key| AssetReference {
                family: "sound".into(),
                key: key.as_str().into(),
            }))
    }

    fn music_source(&self, key: music_resource::Key) -> Result<MusicSource> {
        let recording = self
            .named_recordings
            .get(&key)
            .with_context(|| format!("music {key} is not prepared"))?;
        Ok(MusicSource {
            recording: recording.clone(),
            reverb: self.named_reverbs[&key],
            key,
        })
    }

    /// Inspect the exact queued commands without consuming or reordering them.
    pub(super) fn missing_commands(&self, commands: &[AudioCommand]) -> Vec<AudioResource> {
        let missing_music = |key: &music_resource::Key| {
            (!self.named_recordings.contains_key(key)).then(|| AudioResource::Music(key.clone()))
        };
        let missing_sound = |key: &sound::Key, role| {
            let ready = self.named_sounds.get(key).is_some_and(|source| match role {
                sound::Role::Effect => source.effect().is_some(),
                sound::Role::RecordedVoice => source.clip().is_some(),
                sound::Role::ActionVoice => true,
            });
            (!ready).then(|| AudioResource::Sound(key.clone(), Some(role)))
        };
        commands
            .iter()
            .filter_map(|command| match command {
                // A binding may now select a different owner than the field preloaded.
                AudioCommand::Music(MusicCommand::Play(id) | MusicCommand::PlayJingle(id)) => {
                    let id = i16::try_from(*id).ok()?;
                    missing_music(self.bindings.music.find(id as u32)?)
                }
                AudioCommand::Sound { id, .. } | AudioCommand::RepeatSound { id, .. } => {
                    missing_sound(self.bindings.sounds.find(*id as u32)?, sound::Role::Effect)
                }
                AudioCommand::Voice { resource, .. } => missing_sound(
                    self.bindings.voices.find(*resource)?,
                    sound::Role::RecordedVoice,
                ),
                AudioCommand::Named(NamedAudioCommand::Music { music, .. }) => missing_music(music),
                AudioCommand::Named(NamedAudioCommand::Sound { sound, .. }) => {
                    missing_sound(sound, sound::Role::Effect)
                }
                AudioCommand::Named(NamedAudioCommand::Voice {
                    sound, sample_rate, ..
                }) => {
                    let role = if sample_rate.is_some() {
                        sound::Role::RecordedVoice
                    } else {
                        sound::Role::ActionVoice
                    };
                    missing_sound(sound, role)
                }
                _ => None,
            })
            .collect()
    }
    fn silent(diagnostics: Diagnostics) -> Self {
        Self {
            diagnostics,
            named_recordings: BTreeMap::new(),
            named_sounds: BTreeMap::new(),
            named_reverbs: BTreeMap::new(),
            voice_gains: [0.; 128],
            reverbs: [[0., 0., 0.01, 0., 0.]; 2],
            prepared: false,
            bindings: Default::default(),
        }
    }
    fn native_sound(&self, id: i16) -> Result<&Arc<PreparedEffect>> {
        self.bindings
            .sounds
            .find(id as u32)
            .and_then(|key| self.named_sounds.get(key)?.effect())
            .with_context(|| format!("uncooked field sound {id}"))
    }
    fn native_voice(&self, id: u32) -> Result<&Arc<Clip>> {
        self.bindings
            .voices
            .find(id)
            .and_then(|key| self.named_sounds.get(key)?.clip())
            .with_context(|| format!("uncooked spoken line {id:#x}"))
    }
    /// Weak observations refer to the actual prepared sources, never proxy owners.
    pub(crate) fn owners(&self) -> Vec<(String, std::sync::Weak<dyn std::any::Any + Send + Sync>)> {
        self.named_recordings
            .iter()
            .map(|(key, source)| (key.as_str().to_owned(), observe_source(source)))
            .chain(
                self.named_sounds
                    .iter()
                    .map(|(key, source)| (key.as_str().to_owned(), source.owner())),
            )
            .collect()
    }
    /// Entry scripts can start a voice before the initial bank is installed.
    /// Leave unprepared lines pending and preserve clocks already in progress.
    pub(super) fn install_voice_clocks(&self, world: &mut resonance_events::GameWorld) {
        use symphonia_script::authored::ScriptValue;
        world.voice_key_durations = Arc::new(
            self.named_sounds
                .iter()
                .filter_map(|(key, source)| Some((key.clone(), source.clip()?.duration_ticks())))
                .collect(),
        );
        world.voice_durations = Arc::new(
            self.bindings
                .voices
                .iter()
                .filter_map(|(id, key)| Some((id, *world.voice_key_durations.get(key)?)))
                .collect(),
        );
        if let Some(voice) = &mut world.voice
            && voice.end_tick.is_none()
        {
            let duration = match &voice.resource {
                ScriptValue::Scalar(id) => world.voice_durations.get(&(*id as u32)),
                ScriptValue::Asset(reference) => sound::Key::new(reference.key.clone())
                    .ok()
                    .and_then(|key| world.voice_key_durations.get(&key)),
            };
            voice.end_tick = duration.map(|ticks| world.tick.saturating_add(*ticks));
        }
    }
    fn for_native_field(
        library: &resonance_content::library::Library,
        original: u32,
    ) -> Result<Arc<Self>> {
        let key = library.native_key::<resonance_content::field::document::Definition>(original)?;
        let mut snapshot = library.snapshot();
        let field = resonance_content::field::document::Definition::read(&mut snapshot, &key)?;
        Cache::default().capture_named(&field.audio, &mut snapshot, Diagnostics::new(true), || {
            false
        })
    }
    fn session(self: Arc<Self>) -> (FieldSource, Control) {
        let (send, receive) = mpsc::sync_channel(512);
        let error = Arc::new(Mutex::new(None));
        let rendered = Arc::new(AtomicU64::new(0));
        let consumed_settings = Arc::new(Mutex::new(None));
        let completions = Arc::new(Mutex::new(VecDeque::new()));
        let control = Control {
            assets: self.clone(),
            diagnostics: self.diagnostics.clone(),
            completions: completions.clone(),
            send,
            error: error.clone(),
            rendered: rendered.clone(),
            consumed_settings: consumed_settings.clone(),
            movie_active: false,
            stereo: true,
            levels: [127; 3],
            in_field: true,
            skipping: Default::default(),
            stalled: None,
        };
        (
            FieldSource {
                completions,
                assets: self,
                receive: Arc::new(Mutex::new(Some(receive))),
                error,
                rendered,
                consumed_settings,
            },
            control,
        )
    }
}

#[derive(Resource, Clone)]
pub(super) struct Control {
    assets: Arc<Assets>,
    diagnostics: Diagnostics,
    completions: Completions,
    send: SyncSender<Message>,
    error: Arc<Mutex<Option<String>>>,
    rendered: Arc<AtomicU64>,
    consumed_settings: Arc<Mutex<Option<ConsumedSettings>>>,
    movie_active: bool,
    stereo: bool,
    levels: [u8; 3],
    in_field: bool,
    skipping: Arc<AtomicBool>,
    /// Decoder frame and time when a full queue last stopped making progress.
    stalled: Option<(u64, std::time::Instant)>,
}
/// Settings used to mix a completed decoder frame, rather than queued commands.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct ConsumedSettings {
    pub stereo: bool,
    pub levels: [u8; 3],
    /// First completed decoder frame using these effective settings.
    pub frame: u64,
}
type Completions = Arc<Mutex<VecDeque<(u64, Arc<AtomicBool>)>>>;
fn voice_completion(command: &AudioCommand) -> Option<Arc<AtomicBool>> {
    match command {
        AudioCommand::Voice { completion, .. } => completion.clone(),
        AudioCommand::Named(NamedAudioCommand::Voice { completion, .. }) => {
            completion.as_ref().map(|c| c.signal.clone())
        }
        _ => None,
    }
}

enum Message {
    Battle(u64, battle::Command),
    LeaveField,
    FieldBank {
        assets: Arc<Assets>,
        entering: bool,
        reset_music_volume: bool,
    },
    Script(AudioCommand),
    Movie(bool),
    Stereo(bool),
    Levels([u8; 3]),
}

/// Only bounded replay sessions collect this log. Recording an accepted
/// command must never block the next command from reaching the mixer.
#[derive(Resource, Default)]
pub(super) struct Trace(pub Vec<serde_json::Value>);
impl Control {
    pub(super) fn set_skipping(&self, skipping: bool) -> Result<()> {
        if self.skipping.swap(skipping, Ordering::AcqRel) != skipping && skipping {
            for (_, token) in self.completions.lock().unwrap().drain(..) {
                token.store(true, Ordering::Release);
            }
            self.enqueue(Message::Script(AudioCommand::StopVoice))?;
        }
        Ok(())
    }
    fn wait_for_queue(&mut self, error: anyhow::Error) -> Result<bool> {
        if matches!(
            error.downcast_ref::<mpsc::TrySendError<Message>>(),
            Some(mpsc::TrySendError::Full(_))
        ) && !self.queue_stalled()
        {
            return Ok(false);
        }
        Err(error.context("audio handoff"))
    }
    fn enqueue(&self, message: Message) -> Result<()> {
        // Serialize admission with decoder retirement so every accepted voice
        // is either consumed or completed while its receiver is closed.
        let _running = self.running()?;
        self.send
            .try_send(message)
            .context("field audio queue is full or stopped")
    }
    // A running decoder drains its queue before advancing the frame count.
    fn queue_stalled(&mut self) -> bool {
        let frame = self.rendered_frames();
        let (previous, since) = self
            .stalled
            .get_or_insert_with(|| (frame, std::time::Instant::now()));
        if *previous != frame {
            *previous = frame;
            *since = std::time::Instant::now();
        }
        since.elapsed() >= QUEUE_STALL
    }
    fn leave_field(&mut self) -> Result<()> {
        if self.in_field {
            self.enqueue(Message::LeaveField)?;
            self.in_field = false;
        }
        Ok(())
    }
    #[cfg(test)]
    fn enter_field(&mut self, assets: impl Into<Arc<Assets>>) -> Result<()> {
        self.enter_scene(assets.into(), true)
    }
    fn enter_scene(&mut self, assets: Arc<Assets>, reset_music_volume: bool) -> Result<()> {
        // Skits and lazy audio loads replace the bank within the current scene.
        self.enqueue(Message::FieldBank {
            assets: assets.clone(),
            entering: !self.in_field,
            reset_music_volume,
        })?;
        self.assets = assets;
        self.in_field = true;
        Ok(())
    }
    fn stereo(&mut self, stereo: bool) -> Result<()> {
        if self.stereo != stereo {
            self.enqueue(Message::Stereo(stereo))?;
            self.stereo = stereo;
        }
        Ok(())
    }
    fn levels(&mut self, levels: [u8; 3]) -> Result<()> {
        ensure!(
            levels.iter().all(|&v| v <= 127),
            "invalid field volume settings"
        );
        if self.levels != levels {
            self.enqueue(Message::Levels(levels))?;
            self.levels = levels;
        }
        Ok(())
    }
    fn send(&self, command: AudioCommand) -> Result<()> {
        let completion = voice_completion(&command);
        let result = self.enqueue(Message::Script(command));
        if let Err(error) = result {
            if let Some(token) = completion {
                token.store(true, Ordering::Release);
            }
            return Err(error.context("audio request"));
        }
        Ok(())
    }
    fn movie(&mut self, active: bool) -> Result<()> {
        if active != self.movie_active {
            // Music keeps advancing while muted; movie completion restores its gain over two seconds.
            self.enqueue(Message::Movie(active))?;
            self.movie_active = active;
        }
        Ok(())
    }
    fn running(&self) -> Result<std::sync::MutexGuard<'_, Option<String>>> {
        let error = self
            .error
            .lock()
            .map_err(|_| anyhow::anyhow!("audio error lock poisoned"))?;
        ensure!(
            error.is_none(),
            "field audio failed: {}",
            error.as_deref().unwrap_or_default()
        );
        Ok(error)
    }
    pub fn check(&self) -> Result<()> {
        self.running().map(|_| ())
    }
    /// The device-free sink uses the same consumed-frame boundary as live output.
    pub(crate) fn acknowledge_frames(&self, position: u64) {
        self.completions
            .lock()
            .expect("voice completion queue poisoned")
            .retain(|(end, token)| {
                if *end <= position {
                    token.store(true, Ordering::Release);
                    false
                } else {
                    true
                }
            });
    }
    pub fn rendered_frames(&self) -> u64 {
        self.rendered.load(Ordering::Relaxed)
    }
    pub(crate) fn consumed_settings(&self) -> Result<Option<ConsumedSettings>> {
        self.consumed_settings
            .lock()
            .map(|settings| *settings)
            .map_err(|_| anyhow::anyhow!("consumed audio settings lock poisoned"))
    }
}
#[derive(Asset, TypePath, Clone)]
pub(super) struct FieldSource {
    completions: Completions,
    assets: Arc<Assets>,
    receive: Arc<Mutex<Option<Receiver<Message>>>>,
    error: Arc<Mutex<Option<String>>>,
    rendered: Arc<AtomicU64>,
    consumed_settings: Arc<Mutex<Option<ConsumedSettings>>>,
}

struct ScorePlayer {
    stream: Stream,
    battle_entry: bool,
    effect: bool,
    controls: LiveControls,
    slot: Option<u16>,
    volume: f32,
    repeat: Option<Arc<PreparedEffect>>,
}
impl ScorePlayer {
    fn new(package: Arc<PreparedEffect>, synth: &Synthesizer) -> Result<Self> {
        Ok(Self {
            stream: Stream::in_synthesizer(package, synth)?,
            battle_entry: false,
            effect: false,
            controls: LiveControls::default(),
            slot: None,
            volume: 1.,
            repeat: None,
        })
    }
    fn prepare_shared(&self, gains: impl FnOnce() -> [f32; CONTROLS_PER_BLOCK]) -> Result<()> {
        self.stream.set_shared_controls(gains().map(|gain| {
            let mut controls = self.controls;
            if self.effect {
                // Field sound levels govern the whole cue, including pre-fader
                // reverb. They also remain live for slotted and looping sounds.
                controls.source_volume = self.volume * gain;
            } else {
                controls.volume = self.volume * gain;
            }
            controls
        }))
    }
    fn frame(&mut self) -> Option<BusFrame> {
        let frame = self.stream.shared_frame();
        if self.stream.shared_control_boundary() {
            self.controls.release = false;
        }
        frame
    }
}
struct Music {
    player: MusicPlayer,
    key: resonance_content::music::Key,
    fade: Fade,
}

#[derive(Clone)]
struct MusicSource {
    key: music_resource::Key,
    recording: Arc<crate::audio::Recording>,
    reverb: Option<[f32; 5]>,
}

enum VoiceSource {
    Recorded(Arc<Clip>),
    Synthesized(ScorePlayer),
}
struct FieldVoice {
    source: VoiceSource,
    frame: u64,
    completion: Option<Arc<AtomicBool>>,
    lease: Option<resonance_events::Operation>,
}
impl FieldVoice {
    fn remaining_frames(&self) -> Option<u64> {
        match &self.source {
            VoiceSource::Recorded(clip) => Some(
                (clip.sample_count() as u64 / clip.channels as u64 * u64::from(RATE))
                    .div_ceil(u64::from(clip.rate))
                    .saturating_sub(self.frame)
                    + 1,
            ),
            VoiceSource::Synthesized(_) => None,
        }
    }
}
#[derive(Clone)]
struct BoundSound {
    prepared: Arc<PreparedEffect>,
    battle_entry: bool,
    pan: u8,
    volume: u8,
}

impl BoundSound {
    fn new(prepared: Arc<PreparedEffect>, pan: u8, volume: u8, battle_entry: bool) -> Self {
        Self {
            pan: prepared.initial_pan(pan),
            prepared,
            battle_entry,
            volume,
        }
    }
}

// Slots 0 through 4 belong to the script. Spatial ambience manages slots 5 and 6.
type SoundBindings = [Option<BoundSound>; 5];

pub(super) struct Frames {
    synth: Synthesizer,
    battle: Option<battle::State>,
    completions: Completions,
    assets: Arc<Assets>,
    receive: Option<Receiver<Message>>,
    error: Arc<Mutex<Option<String>>>,
    rendered: Arc<AtomicU64>,
    consumed_settings: Arc<Mutex<Option<ConsumedSettings>>>,
    previous_settings: Option<ConsumedSettings>,
    music: Option<Music>,
    /// Resume may follow a field change or jingle in a bank without this track.
    background_music: Option<MusicSource>,
    sounds: Vec<ScorePlayer>,
    /// Keep the cue for battle return even after its playback ends.
    sound_bindings: SoundBindings,
    studio: Studio,
    studio_initialized: bool,
    stream_block: [BusFrame; BLOCK_FRAMES],
    music_block: [[f32; 2]; BLOCK_FRAMES],
    voice: Option<FieldVoice>,
    master: Fade,
    movie_active: bool,
    frame: u64,
    channel: usize,
    output: [f32; 2],
    stereo: bool,
    levels: [u8; 3],
}
impl Drop for Frames {
    fn drop(&mut self) {
        if self.receive.is_some() {
            self.retire("audio decoder stopped".into());
        }
    }
}
impl Frames {
    fn retire(&mut self, reason: String) {
        let mut error = self.error.lock().unwrap_or_else(|error| error.into_inner());
        error.get_or_insert(reason);
        if let Some(receive) = self.receive.take() {
            for message in receive.try_iter() {
                let completion = match message {
                    Message::Script(command) => voice_completion(&command),
                    Message::Battle(_, battle::Command::Voice { complete, .. }) => Some(complete),
                    _ => None,
                };
                if let Some(token) = completion {
                    token.store(true, Ordering::Release);
                }
            }
        }
        if let Some(battle) = self.battle.take() {
            battle.cancel_voices();
        }
        if let Some(voice) = self.voice.take()
            && let Some(token) = voice.completion
        {
            token.store(true, Ordering::Release);
        }
        for (_, token) in self
            .completions
            .lock()
            .unwrap_or_else(|error| error.into_inner())
            .drain(..)
        {
            token.store(true, Ordering::Release);
        }
        self.music = None;
        self.sounds.clear();
    }
    fn stop_voice(&mut self) -> Result<()> {
        if let Some(voice) = self.voice.take()
            && let Some(completion) = voice.completion
        {
            self.completions
                .lock()
                .map_err(|_| anyhow::anyhow!("voice completion queue poisoned"))?
                .push_back((self.frame, completion));
        }
        Ok(())
    }
    fn initialize_studio(&mut self, assets: &Assets) -> Result<()> {
        if !self.studio_initialized && assets.prepared {
            // Fault-tolerant silent startup has no selected effect identity.
            // The first valid preparation supplies both startup effects once.
            let studio = Studio::new(assets.reverbs)?;
            self.studio = studio;
            self.studio_initialized = true;
        }
        Ok(())
    }

    fn command(&mut self, command: AudioCommand) -> Result<()> {
        match command {
            AudioCommand::Named(command) => self.named_command(command)?,
            AudioCommand::SoundReverb(preset) => self.studio.set_sound_preset(preset)?,
            AudioCommand::Music(command) => {
                let selected = match command {
                    MusicCommand::Play(id) | MusicCommand::PlayJingle(id) => {
                        let id = i16::try_from(id)?;
                        let key = self.assets.bindings.music.target(id as u32)?;
                        Some(self.assets.music_source(key.clone())?)
                    }
                    MusicCommand::Resume => self.background_music.clone(),
                    MusicCommand::Stop | MusicCommand::Suspend => None,
                };
                self.play_music(
                    selected,
                    matches!(command, MusicCommand::Play(_) | MusicCommand::Stop),
                )?;
            }
            AudioCommand::MusicVolume {
                volume,
                duration_ticks,
            } => {
                ensure!(volume < 128, "invalid music volume");
                let duration =
                    (u64::from(duration_ticks) * u64::from(RATE) * UPDATE_RATE_DENOMINATOR)
                        .div_ceil(UPDATE_RATE_NUMERATOR);
                if let Some(music) = &mut self.music {
                    music.fade =
                        Fade::from_frames(music.fade.value(), f32::from(volume) / 127., duration)?;
                }
            }
            AudioCommand::Sound {
                id,
                pan,
                volume,
                slot,
            } => self.start_native_sound(id, pan, volume, slot, false)?,
            AudioCommand::RepeatSound {
                id,
                pan,
                volume,
                slot,
            } => self.start_native_sound(id, pan, volume, Some(slot), true)?,
            AudioCommand::StopSound(slot) => self.replace_sound_slot(slot, None),
            AudioCommand::SoundVolume { slot, volume } => {
                ensure!(volume < 128, "invalid sound volume");
                if let Some(Some(binding)) = self.sound_bindings.get_mut(usize::from(slot)) {
                    binding.volume = volume;
                }
                for sound in self.sounds.iter_mut().filter(|s| s.slot == Some(slot)) {
                    sound.volume = f32::from(volume) / 127.0;
                }
            }
            AudioCommand::SoundPan { slot, pan } => {
                ensure!(pan < 128, "invalid sound pan");
                if let Some(Some(binding)) = self.sound_bindings.get_mut(usize::from(slot)) {
                    binding.pan = pan;
                }
                for sound in self.sounds.iter_mut().filter(|s| s.slot == Some(slot)) {
                    sound.controls.pan = Some(pan);
                }
            }
            AudioCommand::Voice {
                resource,
                completion,
            } => {
                let clip = self.assets.native_voice(resource)?.clone();
                self.start_voice(VoiceSource::Recorded(clip), completion, None)?;
            }
            AudioCommand::StopVoice => self.stop_voice()?,
            AudioCommand::SelectBank(bank) => {
                // The native selector addresses eight event banks. The cooker
                // resolves each cue's unique owner across that complete table;
                // all sounds needed by this field are already resident, so a
                // bank switch needs no additional load or playback change.
                ensure!(bank < 8, "invalid event sound bank {bank}")
            }
        }
        Ok(())
    }
    fn named_command(&mut self, command: NamedAudioCommand) -> Result<()> {
        match command {
            NamedAudioCommand::Sound {
                sound,
                pan,
                volume,
                slot,
                repeat,
            } => {
                ensure!(
                    pan < 128 && volume < 128 && (!repeat || slot.is_some()),
                    "invalid cue controls"
                );
                let prepared = self
                    .assets
                    .named_sounds
                    .get(&sound)
                    .and_then(PreparedSound::effect)
                    .with_context(|| format!("sound {sound} is not prepared"))?
                    .clone();
                self.start_sound(BoundSound::new(prepared, pan, volume, false), slot, repeat)?;
            }
            NamedAudioCommand::Voice {
                sound,
                sample_rate,
                completion,
            } => {
                let (completion, lease) =
                    completion.map_or((None, None), |c| (Some(c.signal), Some(c.operation)));
                let prepared = self
                    .assets
                    .named_sounds
                    .get(&sound)
                    .with_context(|| format!("voice {sound} is not prepared"))?;
                let voice = match prepared {
                    PreparedSound::Stream(clip) => {
                        let clip = if let Some(rate) = sample_rate {
                            ensure!((8000..=96000).contains(&rate), "invalid voice rate");
                            Arc::new(Clip {
                                bytes: clip.bytes.clone(),
                                pcm: clip.pcm.clone(),
                                samples: clip.samples,
                                rate,
                                channels: clip.channels,
                            })
                        } else {
                            clip.clone()
                        };
                        VoiceSource::Recorded(clip)
                    }
                    PreparedSound::Score(effect) => {
                        ensure!(
                            sample_rate.is_none(),
                            "synthesized voices use their program clock"
                        );
                        VoiceSource::Synthesized(ScorePlayer::new(effect.clone(), &self.synth)?)
                    }
                };
                self.start_voice(voice, completion, lease)?;
            }
            NamedAudioCommand::Music { music, mode } => {
                self.play_music(
                    Some(self.assets.music_source(music)?),
                    mode == MusicMode::Background,
                )?;
            }
        }
        Ok(())
    }
    fn start_voice(
        &mut self,
        source: VoiceSource,
        completion: Option<Arc<AtomicBool>>,
        lease: Option<resonance_events::Operation>,
    ) -> Result<()> {
        self.stop_voice()?;
        self.voice = Some(FieldVoice {
            source,
            completion,
            lease,
            frame: 0,
        });
        Ok(())
    }
    fn start_native_sound(
        &mut self,
        id: i16,
        pan: u8,
        volume: u8,
        slot: Option<u8>,
        repeat: bool,
    ) -> Result<()> {
        ensure!(pan < 128 && volume < 128, "invalid cue controls");
        let score = self.assets.native_sound(id)?.clone();
        let battle_entry = id == resonance_content::field_audio::ServiceCue::BattleEntry as i16;
        let cue = BoundSound::new(score, pan, volume, battle_entry);
        self.start_sound(cue, slot, repeat)
    }
    fn start_sound(&mut self, cue: BoundSound, slot: Option<u8>, repeat: bool) -> Result<()> {
        let mut player = ScorePlayer::new(cue.prepared.clone(), &self.synth)?;
        player.effect = true;
        player.volume = f32::from(cue.volume) / 127.;
        player.controls.pan = Some(cue.pan);
        player.controls.priority = cue.battle_entry.then_some(u16::from(u8::MAX - 1));
        player.battle_entry = cue.battle_entry;
        player.slot = slot.map(u16::from);
        player.repeat = repeat.then(|| cue.prepared.clone());
        if let Some(slot) = player.slot {
            self.replace_sound_slot(slot, (!repeat).then_some(cue));
        }
        self.sounds.push(player);
        Ok(())
    }
    fn play_music(&mut self, selected: Option<MusicSource>, background: bool) -> Result<()> {
        if self.music.as_ref().map(|music| &music.key)
            != selected.as_ref().map(|source| &source.key)
        {
            self.music = if let Some(source) = &selected {
                let player = MusicPlayer::recording(&source.recording)?;
                if let Some(parameters) = source.reverb {
                    self.studio.set_music_reverb(parameters)?;
                }
                Some(Music {
                    key: source.key.clone(),
                    player,
                    fade: Fade::new(0., 1., 100)?,
                })
            } else {
                None
            };
        }
        if background {
            self.background_music = selected;
        }
        Ok(())
    }
    fn replace_sound_slot(&mut self, slot: u16, cue: Option<BoundSound>) {
        if let Some(binding) = self.sound_bindings.get_mut(usize::from(slot)) {
            *binding = cue;
        }
        self.sounds.retain_mut(|sound| {
            if sound.slot != Some(slot) {
                return true;
            }
            // Cancel queued starts. Playing effects relinquish the slot immediately
            // and finish their own release, even if another cue takes the slot.
            sound.slot = None;
            sound.repeat = None;
            sound.controls.release = true;
            sound.stream.started()
        });
    }
    fn frame(&mut self) -> Result<Option<[f32; 2]>> {
        if self.receive.is_none() {
            return Ok(None);
        }
        loop {
            match self.receive.as_ref().unwrap().try_recv() {
                Ok(Message::Battle(command_id, command)) => {
                    self.battle_command(command_id, command)?
                }
                Ok(Message::LeaveField) => {
                    self.sound_bindings.fill(None);
                    self.sounds.clear();
                    self.stop_voice()?;
                }
                Ok(Message::FieldBank {
                    assets,
                    entering,
                    reset_music_volume,
                }) => {
                    self.initialize_studio(&assets)?;
                    self.assets = assets;
                    if entering {
                        self.sound_bindings.fill(None);
                        if reset_music_volume && let Some(music) = &mut self.music {
                            music.fade = Fade::new(1., 1., 0)?;
                        }
                    }
                }
                Ok(Message::Script(command)) => {
                    let completion = voice_completion(&command);
                    if let Err(error) = self.command(command) {
                        if let Some(token) = completion {
                            token.store(true, Ordering::Release);
                        }
                        return Err(error.context("audio command"));
                    }
                }
                Ok(Message::Stereo(stereo)) => self.stereo = stereo,
                Ok(Message::Levels(levels)) => self.levels = levels,
                Ok(Message::Movie(active)) => {
                    self.movie_active = active;
                    self.master = Fade::new(
                        self.master.value(),
                        if active { 0. } else { 1. },
                        if active { 0 } else { 2000 },
                    )?;
                }
                Err(mpsc::TryRecvError::Empty) => break,
                Err(mpsc::TryRecvError::Disconnected) => {
                    self.retire("audio controls disconnected".into());
                    return Ok(None);
                }
            }
        }
        if self
            .voice
            .as_ref()
            .and_then(|voice| voice.lease.as_ref())
            .is_some_and(|operation| !operation.is_pending())
        {
            self.stop_voice()?;
        }
        if self.frame.is_multiple_of(BLOCK_FRAMES as u64) {
            self.stream_block.fill([[0; 2]; 3]);
            self.music_block.fill([0.; 2]);
            if let Some(battle) = &mut self.battle {
                battle.prepare_stream_block(&mut self.stream_block, self.frame, &self.synth);
            }
        }
        let mut buses = [[0; 2]; 3];
        let master = self.master;
        let mut levels = self.levels;
        if let Some(battle) = &self.battle {
            levels[1..].copy_from_slice(&battle.event_audio_levels());
        }
        let effects_level = f32::from(levels[1]) / 127.;
        let voice_level = self.assets.voice_gains[usize::from(levels[2])];
        for sound in &mut self.sounds {
            sound.controls.mono = !self.stereo;
            sound.prepare_shared(|| block_gains(master, None).map(|v| v * effects_level))?;
        }
        if let Some(FieldVoice {
            source: VoiceSource::Synthesized(player),
            ..
        }) = &mut self.voice
        {
            player.controls.mono = !self.stereo;
            player.prepare_shared(|| block_gains(master, None).map(|v| v * voice_level))?;
        }
        if let Some(battle) = &mut self.battle {
            battle.prepare_shared()?;
        }
        // The synthesizer has already retired only failed entries and prepared
        // the healthy players' current frame before reporting its errors.
        if let Err(error) = self.synth.advance() {
            self.sounds.retain(|sound| {
                !matches!(&sound.stream, Stream::Synthesized(stream) if stream.shared_frame().is_none())
            });
            return Err(error).context("audio synthesizer");
        }
        // A failed cue must not consume an unrelated recording's next block.
        if let Some(music) = &mut self.music
            && self.frame.is_multiple_of(BLOCK_FRAMES as u64)
        {
            // Interpolate between points on the recording's gain curve. A scene
            // leaves the user level and the track's own transition untouched.
            let mut gains = block_gains(master, Some(music.fade));
            let full = music.player.gain(levels[0]);
            if let Some((level, fade)) = self.battle.as_ref().and_then(|b| b.scene_music(levels[0]))
            {
                let reduced = music.player.gain(level);
                for (quantum, gain) in gains.iter_mut().enumerate() {
                    let mix = fade.value_at((quantum * CONTROL_FRAMES) as u64);
                    *gain *= full + (reduced - full) * mix;
                }
            } else {
                gains = gains.map(|v| v * full);
            }
            music
                .player
                .prepare(gains, self.frame, &mut self.music_block)
                .with_context(|| format!("music {}", music.key))?;
        }
        if self
            .music
            .as_ref()
            .is_some_and(|music| music.player.finished(self.frame))
        {
            self.music = None;
        }
        if let Some(music) = &mut self.music {
            music.fade.advance(1);
            if self.battle.as_ref().is_some_and(|state| state.stop_music())
                && music.fade.value() == 0.
            {
                self.music = None;
            }
        }
        self.master.advance(1);
        let mut index = 0;
        while index < self.sounds.len() {
            let sound = &mut self.sounds[index];
            sound.controls.mono = !self.stereo;
            if let Some(frame) = sound.frame() {
                for (bus, source) in buses.iter_mut().zip(frame) {
                    for (target, sample) in bus.iter_mut().zip(source) {
                        *target += sample;
                    }
                }
            } else {
                if let Some(package) = &sound.repeat {
                    let mut restarted = ScorePlayer::new(package.clone(), &self.synth)?;
                    restarted.repeat = Some(package.clone());
                    restarted.battle_entry = sound.battle_entry;
                    restarted.effect = sound.effect;
                    restarted.slot = sound.slot;
                    restarted.volume = sound.volume;
                    restarted.controls = sound.controls;
                    *sound = restarted;
                    index += 1;
                    continue;
                }
                self.sounds.remove(index);
                continue;
            }
            index += 1;
        }
        if let Some(battle) = &mut self.battle {
            battle.frame(&mut buses, self.frame, &self.completions)?;
        }
        if let Some(FieldVoice {
            source: VoiceSource::Synthesized(player),
            frame,
            ..
        }) = &mut self.voice
        {
            *frame += 1;
            if let Some(source) = player.frame() {
                for (bus, source) in buses.iter_mut().zip(source) {
                    for (target, sample) in bus.iter_mut().zip(source) {
                        *target += sample;
                    }
                }
            } else {
                self.stop_voice()?;
            }
        }
        // Read after every player so submitted PCM and release tails reach
        // the shared studio exactly once, including after a player stops.
        for (bus, unread) in buses.iter_mut().zip(self.synth.unread_frame()) {
            for (sample, unread) in bus.iter_mut().zip(unread) {
                *sample += unread;
            }
        }
        // Submitted stream PCM belongs to this mixer block even if its source
        // was stopped, paused or removed after the block was prepared.
        for (bus, stream) in buses
            .iter_mut()
            .zip(self.stream_block[self.frame as usize % BLOCK_FRAMES])
        {
            for (sample, stream) in bus.iter_mut().zip(stream) {
                *sample += stream;
            }
        }
        // Scores and battle streams share one studio; auxiliary tails outlive
        // their source. Keep wide PCM until the final mix and clip only once.
        let mut output = self
            .studio
            .process(buses)
            .map(|value| value as f32 / 32768.);
        // Recorded music already contains its effects. A prepared block remains
        // audible after a mid-block handoff, like the synthesizer's queued PCM.
        for (target, music) in output
            .iter_mut()
            .zip(self.music_block[self.frame as usize % BLOCK_FRAMES])
        {
            *target += music;
        }
        if let Some(FieldVoice {
            source: VoiceSource::Recorded(clip),
            frame,
            ..
        }) = &mut self.voice
        {
            let position = *frame * u64::from(clip.rate);
            *frame += 1;
            // Center mono speech at equal-power stereo gain. Stereo speech retains its own pan.
            let gain = if clip.channels == 1 {
                std::f32::consts::FRAC_1_SQRT_2
            } else {
                1.
            };
            if let Some(frame) = clip.sample(position, RATE, [gain; 2]) {
                for (target, value) in output.iter_mut().zip(frame) {
                    *target += value * voice_level;
                }
            } else {
                self.stop_voice()?;
            }
        }
        self.frame += 1;
        self.rendered.store(self.frame, Ordering::Relaxed);
        if !self.stereo {
            output = [(output[0] + output[1]) * 0.5; 2];
        }
        if let Some(battle) = &mut self.battle {
            battle.limit_output(&mut output);
        }
        let output = output.map(|value| {
            if self.movie_active {
                0.
            } else {
                value.clamp(-1.0, 1.0)
            }
        });
        if !self
            .previous_settings
            .is_some_and(|previous| previous.stereo == self.stereo && previous.levels == levels)
        {
            let settings = ConsumedSettings {
                stereo: self.stereo,
                levels,
                frame: self.frame,
            };
            *self
                .consumed_settings
                .lock()
                .map_err(|_| anyhow::anyhow!("consumed audio settings lock poisoned"))? =
                Some(settings);
            self.previous_settings = Some(settings);
        }
        Ok(Some(output))
    }
}

/// Preview the control updates in the next transport block.
fn block_gains(master: Fade, music: Option<Fade>) -> [f32; CONTROLS_PER_BLOCK] {
    std::array::from_fn(|quantum| {
        let frames = quantum as u64 * CONTROL_FRAMES as u64;
        master.value_at(frames) * music.as_ref().map_or(1., |fade| fade.value_at(frames))
    })
}
impl Iterator for Frames {
    type Item = f32;
    fn next(&mut self) -> Option<f32> {
        if self.channel == 0 {
            match self.frame() {
                Ok(Some(frame)) => self.output = frame,
                Ok(None) => return None,
                Err(error) => {
                    self.retire(format!("audio mixer: {error:#}"));
                    return None;
                }
            }
        }
        let sample = self.output[self.channel];
        self.channel ^= 1;
        Some(sample)
    }
}
impl Source for Frames {
    fn current_span_len(&self) -> Option<usize> {
        None
    }
    fn channels(&self) -> ChannelCount {
        ChannelCount::new(2).unwrap()
    }
    fn sample_rate(&self) -> SampleRate {
        SampleRate::new(RATE).unwrap()
    }
    fn total_duration(&self) -> Option<Duration> {
        None
    }
}
impl Decodable for FieldSource {
    type Decoder = Frames;
    fn decoder(&self) -> Frames {
        Frames {
            synth: Synthesizer::default(),
            battle: None,
            completions: self.completions.clone(),
            assets: self.assets.clone(),
            receive: self
                .receive
                .lock()
                .expect("field audio consumer lock")
                .take(),
            error: self.error.clone(),
            rendered: self.rendered.clone(),
            consumed_settings: self.consumed_settings.clone(),
            previous_settings: None,
            music: None,
            background_music: None,
            sounds: Vec::new(),
            sound_bindings: SoundBindings::default(),
            studio: Studio::new(self.assets.reverbs).expect("validated field studio effects"),
            studio_initialized: self.assets.prepared,
            stream_block: [[[0; 2]; 3]; BLOCK_FRAMES],
            music_block: [[0.; 2]; BLOCK_FRAMES],
            voice: None,
            master: Fade::new(1.0, 1.0, 0).unwrap(),
            movie_active: false,
            frame: 0,
            channel: 0,
            output: [0.; 2],
            stereo: true,
            levels: [127; 3],
        }
    }
}

pub(super) fn update(world: &mut World) {
    if world.contains_resource::<battle::Playback>()
        || world.contains_resource::<super::new_game::TransitionFailure>()
    {
        return;
    }
    if !world.contains_resource::<super::new_game::Session>() {
        retire(world);
        return;
    }
    // Keep the current music running through loading. The destination's opening
    // cues wait for its prepared scene, then use the new bank on the same mixer.
    if !world
        .resource::<super::loading::Resident>()
        .active
        .load(Ordering::Acquire)
    {
        return;
    }
    let result = (|| -> Result<()> {
        if world.resource::<super::new_game::Session>().audio.is_some()
            && !super::new_game::scene_ready(world)
        {
            return Ok(());
        }
        if !prepare_scene(world)? {
            return Ok(());
        }
        if let Err(error) = synchronize_settings(world).and_then(|()| flush_commands(world)) {
            recover_handoff(world, error)?;
        }
        Ok(())
    })();
    if let Err(error) = result {
        if let Some(mut session) = world.get_resource_mut::<super::new_game::Session>() {
            session.events_mut().cancel();
        }
        crate::diagnostics::fatal(world, "field audio adapter", error);
    }
}

// The ordinary update and immediate handoffs must enqueue the same settings
// before any cues. A partial queue admission remains retryable on Control.
fn synchronize_settings(world: &mut World) -> Result<()> {
    let owner = world.resource::<super::new_game::Session>();
    let party = owner.events().world.party.as_ref();
    let stereo = party.is_none_or(|p| p.settings.preferences.stereo);
    let mut levels = party.map_or([127; 3], |p| p.field_audio_levels());
    // Music previews while editing. New cues and stereo use the committed
    // settings, including the Back cue emitted when Customize commits.
    if let Some(preview) = owner
        .menu()
        .and_then(resonance_game::menu::Menu::preferences)
    {
        levels[0] = preview.volumes.music;
    }
    world
        .resource_mut::<Control>()
        .stereo(stereo)
        .context("audio stereo setting")?;
    world
        .resource_mut::<Control>()
        .levels(levels)
        .context("audio volume setting")?;
    let session = world.resource::<super::new_game::Session>();
    let movie_active = session.movie_owns_audio();
    world.resource_mut::<Control>().movie(movie_active)?;
    Ok(())
}

/// World cinematics inherit the score and its current fade from the preceding scene.
fn scene_music(session: &super::new_game::Session) -> Option<(Arc<Assets>, bool)> {
    let cinematic = session
        .overworld()
        .is_some_and(|s| s.session.cinematic.is_some());
    Some((session.audio.clone()?, !cinematic))
}

/// Install the current scene's captured bank before its commands or a handoff.
/// Immediate transitions can precede the ordinary render-ready audio update.
/// False leaves the bank pending until a full mixer queue can accept it.
fn prepare_scene(world: &mut World) -> Result<bool> {
    // Mutable access invalidates the predicted pose even when nothing changes.
    if world
        .get_resource::<super::new_game::Session>()
        .is_some_and(super::new_game::Session::needs_media_poll)
    {
        let resident = world
            .get_resource::<super::loading::Resident>()
            .context("scene media preparation requires its resident owner")?
            .clone();
        if !world
            .resource_mut::<super::new_game::Session>()
            .media_ready(&resident)?
        {
            return Ok(false);
        }
    }
    if let Some(control) = world.get_resource::<Control>()
        && let Err(error) = control.check()
    {
        recover_handoff(world, error)?;
    }
    let Some((assets, reset_music_volume)) = world
        .get_resource::<super::new_game::Session>()
        .and_then(scene_music)
    else {
        return Ok(true);
    };
    if let Some(Err(error)) = world
        .get_resource_mut::<Control>()
        .map(|mut control| control.enter_scene(assets.clone(), reset_music_volume))
        && !recover_handoff(world, error)?
    {
        return Ok(false);
    }
    if !world.contains_resource::<Control>() {
        let (source, control) = assets.session();
        let handle = world
            .resource_mut::<bevy::asset::Assets<FieldSource>>()
            .add(source);
        world.spawn((AudioPlayer(handle), PlaybackSettings::ONCE));
        world.insert_resource(control);
    }
    let mut session = world.resource_mut::<super::new_game::Session>();
    session.audio = None;
    if session.is_field() {
        session.field_mut().voice_feedback = true;
    }
    Ok(true)
}

fn flush_commands(world: &mut World) -> Result<()> {
    let control = world
        .get_resource::<Control>()
        .context("field audio session is unavailable")?
        .clone();
    control.check()?;
    // Polling an empty queue must not mark the whole simulation as changed:
    // field and world predictions retain endpoints between committed updates.
    if world
        .resource::<super::new_game::Session>()
        .events()
        .world
        .audio_commands
        .is_empty()
    {
        return Ok(());
    }
    let mut commands = std::mem::take(
        &mut world
            .resource_mut::<super::new_game::Session>()
            .events_mut()
            .world
            .audio_commands,
    );
    let mut admitted = 0;
    let frame = control.rendered_frames();
    let result = commands.iter().try_for_each(|command| {
        control.enqueue(Message::Script(command.clone()))?;
        admitted += 1;
        Ok(())
    });
    // Preserve the failed command and its successors in their original order.
    // In particular, a full queue must not lose a cue or complete a pending voice.
    world
        .resource_mut::<super::new_game::Session>()
        .events_mut()
        .world
        .audio_commands = commands.split_off(admitted);
    if world.contains_resource::<Trace>() {
        let tick = world.resource::<super::new_game::Session>().events().tick();
        let mut trace = world.resource_mut::<Trace>();
        for command in commands {
            trace.0.push(serde_json::json!({"tick":tick,"source_frame":frame,"command":format!("{command:?}")}));
        }
    }
    if result.is_ok() {
        world
            .resource_mut::<super::new_game::Session>()
            .retire_skit_media();
    }
    result
}

/// Every scene handoff reconciles its mixer and drains outgoing script commands
/// before ownership changes. Queue pressure or decoder retirement defers entry,
/// but only briefly: see `recover_handoff`.
pub(super) fn prepare_handoff(world: &mut World) -> Result<bool> {
    // A resumed script can request another scene while End waits for queue space.
    if world
        .get_resource::<battle::Playback>()
        .is_some_and(battle::Playback::returning)
    {
        return Ok(false);
    }
    if !prepare_scene(world)? {
        return Ok(false);
    }
    if world.contains_resource::<Control>()
        && let Err(error) = synchronize_settings(world).and_then(|()| flush_commands(world))
    {
        recover_handoff(world, error)?;
        return Ok(false);
    }
    Ok(true)
}

/// Field effects and dialogue end at the boundary; music and its clock survive.
/// A full queue defers the transition; a stopped optional mixer cannot block it.
pub(super) fn leave_field(world: &mut World) -> Result<bool> {
    if !prepare_handoff(world)? {
        return Ok(false);
    }
    let result = world
        .get_resource_mut::<Control>()
        .map_or(Ok(()), |mut control| control.leave_field());
    if let Err(error) = result {
        return recover_handoff(world, error);
    }
    Ok(true)
}

const QUEUE_STALL: std::time::Duration = std::time::Duration::from_secs(2);

pub(super) fn recover_handoff(world: &mut World, error: anyhow::Error) -> Result<bool> {
    let diagnostics = world
        .get_resource::<Control>()
        .map(|control| control.diagnostics.clone())
        .unwrap_or_else(|| super::diagnostics::policy(world));
    let mut full = matches!(
        error.downcast_ref::<mpsc::TrySendError<Message>>(),
        Some(mpsc::TrySendError::Full(_))
    );
    if full && let Some(mut control) = world.get_resource_mut::<Control>() {
        full = !control.queue_stalled();
    }
    if !full {
        if let Some(assets) = world
            .get_resource::<Control>()
            .map(|control| control.assets.clone())
            && let Some(mut session) = world.get_resource_mut::<super::new_game::Session>()
        {
            session.audio.get_or_insert(assets);
        }
        retire(world);
    }
    diagnostics.report("field audio handoff", error)?;
    Ok(!full)
}

pub(super) fn retire(world: &mut World) {
    world.remove_resource::<Control>();
    let retired: Vec<_> = world
        .query_filtered::<Entity, With<AudioPlayer<FieldSource>>>()
        .iter(world)
        .collect();
    for entity in retired {
        world.despawn(entity);
    }
}

pub(super) fn acknowledge(world: &mut World) {
    let Some(control) = world.get_resource::<Control>().cloned() else {
        return;
    };
    let position = world
        .query_filtered::<&super::audio_output::Sink, With<AudioPlayer<FieldSource>>>()
        .iter(world)
        .next()
        .map(|sink| sink.0.audible_frames());
    if let Some(position) = position {
        control.acknowledge_frames(position);
    }
}

#[cfg(test)]
pub(super) mod tests {
    use super::*;
    use resonance_events::input::{Button, Buttons};

    fn native_field(root: &Path, original: u32) -> Result<resonance_content::field::document::Key> {
        let library = resonance_content::library::Library::open(root, &[])?;
        library.native_key::<resonance_content::field::document::Definition>(original)
    }

    #[test]
    #[ignore = "requires RESONANCE_TEST_ASSETS; original Meltokio sewer script and PCM synthesis without a device"]
    fn meltokio_sewer_background_audio_survives_idle_updates() -> Result<()> {
        let root = std::path::PathBuf::from(
            std::env::var_os("RESONANCE_TEST_ASSETS").context("set RESONANCE_TEST_ASSETS")?,
        );
        let mut scene = crate::field_test::Scene::story(&root, 466, 1_304_000, |entry| {
            entry.position = [472.98508, 3736.6846, 1170.];
            entry.persistent.event_flags.insert(65);
            Ok(())
        })?;
        scene.advance_until(resonance_game::field::FieldSession::player_has_control)?;
        scene.ticks(1800, Default::default())?;
        ensure!(scene.player_has_control(), "sewer idle scene lost control");
        let background = scene.native_sound(318)?;
        let cues = scene
            .audio
            .commands
            .iter()
            .filter(|(_, _, command)| {
                matches!(command,
                    AudioCommand::Named(NamedAudioCommand::Sound { sound, repeat: false, .. })
                        if sound == &background
                )
            })
            .count();
        ensure!(cues >= 2, "sewer background audio did not repeat: {cues}");
        Ok(())
    }

    #[test]
    #[ignore = "requires named RESONANCE_TEST_ASSETS; plays recorded world music and native vehicle cues without a device"]
    fn original_world_music_and_vehicle_sounds_render_from_verified_assets() -> Result<()> {
        let root = std::path::PathBuf::from(
            std::env::var_os("RESONANCE_TEST_ASSETS").context("set RESONANCE_TEST_ASSETS")?,
        );
        let package = crate::overworld::Package::prepare(
            &root,
            &mut Default::default(),
            || false,
            Diagnostics::new(true),
        )?;
        let bank = package.audio;
        for id in [2, 3, 4, 5] {
            let (source, control) = bank.clone().session();
            let mut frames = source.decoder();
            control.send(AudioCommand::Music(MusicCommand::Play(id)))?;
            let mut audible = false;
            for _ in 0..RATE * 2 {
                let frame = frames.frame()?.context("world music ended")?;
                ensure!(frame.iter().all(|v| v.is_finite()), "invalid music sample");
                audible |= frame.iter().any(|v| v.abs() > 0.001);
            }
            ensure!(audible, "silent world music {id}");
        }
        for id in [24, 25] {
            let (source, control) = bank.clone().session();
            let mut frames = source.decoder();
            control.send(AudioCommand::RepeatSound {
                id,
                pan: 64,
                volume: 64,
                slot: 15,
            })?;
            let mut audible = false;
            for index in 0..RATE * 8 {
                let frame = frames.frame()?.context("world vehicle sound ended")?;
                ensure!(
                    frame.iter().all(|v| v.is_finite()),
                    "invalid vehicle sample"
                );
                if index >= RATE * 7 {
                    audible |= frame.iter().any(|v| v.abs() > 0.001);
                }
            }
            ensure!(audible, "silent world vehicle {id}");
            assert_eq!(
                frames
                    .sounds
                    .iter()
                    .filter(|sound| sound.slot == Some(15))
                    .count(),
                1
            );
            control.send(AudioCommand::StopSound(15))?;
            frames.frame()?;
            assert!(frames.sounds.iter().all(|sound| sound.slot != Some(15)));
            assert!(frames.sounds.iter().all(|sound| sound.repeat.is_none()));
            // Both engine loops have a fade longer than a mixer block.
            for _ in 0..RATE / 20 {
                frames.frame()?;
            }
            ensure!(
                !frames.sounds.is_empty(),
                "vehicle sound {id} lost its fade"
            );
            for _ in 0..RATE * 2 {
                if frames.sounds.is_empty() {
                    break;
                }
                frames.frame()?;
            }
            ensure!(frames.sounds.is_empty(), "vehicle sound {id} kept playing");
        }
        Ok(())
    }

    pub(crate) fn assert_cinematic_inherits_muted_music(
        session: crate::new_game::Session,
    ) -> Result<crate::new_game::Session> {
        let bank = session.audio.clone().expect("destination bank");
        let mut assets = synthetic_assets();
        // Keep the recording longer than the rendered blocks to observe its clock.
        let recording = crate::audio::Recording::test(&[[12000; 2]; BLOCK_FRAMES * 3], None)?.0;
        test_insert_music(&mut assets, 0, recording, None);
        let (source, mut control) = Arc::new(assets).session();
        control.send(AudioCommand::Music(MusicCommand::Play(0)))?;
        control.send(AudioCommand::MusicVolume {
            volume: 0,
            duration_ticks: 0,
        })?;
        let mut frames = source.decoder();
        assert_eq!(frames.frame()?.unwrap(), [0.; 2]);
        control.leave_field()?;
        let mut world = World::new();
        world.insert_resource(control);
        world.insert_resource(session);
        assert!(prepare_handoff(&mut world)?);
        assert!(Arc::ptr_eq(&world.resource::<Control>().assets, &bank));
        for _ in 0..BLOCK_FRAMES {
            assert_eq!(frames.frame()?.unwrap(), [0.; 2]);
        }
        let music = frames.music.as_ref().expect("inherited music");
        assert_eq!(music.key, test_music_key(0));
        assert_eq!(music.player.player.position(), (2 * BLOCK_FRAMES) as u64);
        Ok(world.remove_resource().unwrap())
    }

    fn synthetic_assets() -> Assets {
        Assets {
            reverbs: [[0.5, 0.5, 1., 0.5, 0.]; 2],
            voice_gains: [1.; 128],
            prepared: true,
            ..Assets::silent(Diagnostics::new(true))
        }
    }

    #[test]
    fn failed_sound_preserves_music_and_reports_once_in_each_error_policy() -> Result<()> {
        use resonance_audio::data::{Command, EventKind, ScoreOrigin, VoiceSource};
        for paranoid in [false, true] {
            let mut assets = synthetic_assets();
            assets.diagnostics = Diagnostics::new(paranoid);
            let samples: Vec<_> = (0..500)
                .map(|frame| [frame * 23 - 5000, 5000 - frame * 19])
                .collect();
            let music = crate::audio::Recording::test(&samples, Some(0..500))?.0;
            test_insert_music(&mut assets, 0, music, None);
            let (mut resources, mut score, tables) = test_score_data(ScoreOrigin::SoundEffect);
            resources.programs.insert(
                1,
                vec![Command::Jump {
                    program: 1,
                    instruction: 0,
                }],
            );
            let EventKind::Notes { source, .. } = &mut score.first_events[0].kind else {
                unreachable!()
            };
            *source = VoiceSource::SoundEffect { id: 9 };
            let effect = Arc::new(Loaded::new(resources, score, tables, assets.reverbs)?.into());
            test_insert_sound(&mut assets, 9, effect);
            let (source, control) = Arc::new(assets.clone()).session();
            let (reference, reference_control) = Arc::new(assets).session();
            let mut frames = source.decoder();
            let mut reference = reference.decoder();
            control.send(AudioCommand::Music(resonance_events::MusicCommand::Play(0)))?;
            reference_control.send(AudioCommand::Music(resonance_events::MusicCommand::Play(0)))?;
            control.send(AudioCommand::Sound {
                id: 9,
                pan: 64,
                volume: 127,
                slot: None,
            })?;
            let error = frames.frame().unwrap_err();
            assert!(format!("{error:#}").contains("instruction budget exhausted"));
            assert!(frames.music.is_some());
            assert!(frames.sounds.is_empty());
            assert_eq!(frames.music.as_ref().unwrap().player.player.position(), 0);
            assert_eq!(frames.frame, 0);
            let mut audible = false;
            for _ in 0..320 {
                let actual = frames.frame()?;
                assert_eq!(actual, reference.frame()?);
                audible |= actual.is_some_and(|frame| frame.iter().any(|sample| *sample != 0.));
            }
            assert_eq!((frames.frame, reference.frame), (320, 320));
            assert!(audible);
        }
        Ok(())
    }

    #[test]
    fn interrupted_voices_finish_at_their_last_consumed_frame() -> Result<()> {
        let mut assets = synthetic_assets();
        test_insert_voice(
            &mut assets,
            7,
            Arc::new(test_clip(vec![16384; RATE as usize * 12], RATE, 1)),
        );
        let (source, control) = Arc::new(assets).session();
        let mut frames = source.decoder();
        let replaced = Arc::new(AtomicBool::new(false));
        control.send(AudioCommand::Voice {
            resource: 7,
            completion: Some(replaced.clone()),
        })?;
        assert!(frames.frame()?.unwrap()[0] > 0.);
        let stopped = Arc::new(AtomicBool::new(false));
        control.send(AudioCommand::Voice {
            resource: 7,
            completion: Some(stopped.clone()),
        })?;
        assert!(frames.frame()?.unwrap()[0] > 0.);
        control.acknowledge_frames(0);
        assert!(!replaced.load(Ordering::Acquire));
        control.acknowledge_frames(1);
        assert!(replaced.load(Ordering::Acquire));
        assert!(!stopped.load(Ordering::Acquire));
        control.send(AudioCommand::StopVoice)?;
        assert_eq!(frames.frame()?.unwrap(), [0.; 2]);
        control.acknowledge_frames(1);
        assert!(!stopped.load(Ordering::Acquire));
        control.acknowledge_frames(2);
        assert!(stopped.load(Ordering::Acquire));
        assert!(control.completions.lock().unwrap().is_empty());
        Ok(())
    }

    #[test]
    fn rejected_field_handoff_can_retry_the_same_prepared_bank() -> Result<()> {
        let (source, mut control) = Arc::new(synthetic_assets()).session();
        while control.enqueue(Message::Stereo(true)).is_ok() {}
        let mut destination = synthetic_assets();
        test_insert_voice(
            &mut destination,
            7,
            Arc::new(test_clip([16384; 32], RATE, 1)),
        );
        let destination = Arc::new(destination);
        assert!(control.enter_field(destination.clone()).is_err());
        let mut frames = source.decoder();
        frames.frame()?;
        assert!(frames.assets.native_voice(7).is_err());
        control.enter_field(destination.clone())?;
        control.send(AudioCommand::voice(7))?;
        assert!(frames.frame()?.unwrap()[0] > 0.);
        assert!(Arc::ptr_eq(&frames.assets, &destination));
        Ok(())
    }

    // Share immutable preparation across these device-free handoff cases; each
    // invocation still gets a fresh VM, party, commands and audio owner.
    pub(super) fn handoff_session() -> Result<crate::new_game::Session> {
        static PACKAGE: std::sync::OnceLock<
            std::result::Result<Arc<crate::new_game::FieldPackage>, String>,
        > = std::sync::OnceLock::new();
        let package = PACKAGE
            .get_or_init(|| {
                (|| -> Result<_> {
                    let root =
                        std::env::var_os("RESONANCE_TEST_ASSETS").context("assets required")?;
                    Ok(Arc::new(crate::new_game::FieldPackage::prepare(
                        Path::new(&root),
                        &native_field(Path::new(&root), 5)?,
                        &mut Default::default(),
                        || false,
                    )?))
                })()
                .map_err(|error| format!("{error:#}"))
            })
            .as_ref()
            .map_err(|error| anyhow::anyhow!(error.clone()))?;
        crate::new_game::Session::load_prepared(package.clone(), None, None)
    }

    #[test]
    #[ignore = "requires RESONANCE_TEST_ASSETS; no window or audio device"]
    fn handoff_applies_saved_settings_before_cues_on_new_and_recovered_mixers() -> Result<()> {
        for recovered in [false, true] {
            for muted in [false, true] {
                let mut session = handoff_session()?;
                let settings = &mut session
                    .events_mut()
                    .world
                    .party
                    .as_mut()
                    .unwrap()
                    .settings
                    .preferences;
                settings.volumes.music = 71;
                settings.volumes.effects = if muted { 0 } else { 127 };
                settings.stereo = false;
                settings.event_voiceover = false;
                let mut assets = synthetic_assets();
                assets.diagnostics = Diagnostics::default();
                assets.voice_gains = std::array::from_fn(|level| level as f32 / 127.);
                test_insert_sound(&mut assets, 1, test_score());
                test_insert_voice(&mut assets, 7, Arc::new(test_clip([16384; 64], RATE, 1)));
                let assets = Arc::new(assets);
                let mut world = World::new();
                world.insert_resource(crate::loading::Resident::default());
                world.init_resource::<bevy::asset::Assets<FieldSource>>();
                session.select_audio(assets.clone());
                if recovered {
                    let (source, control) = assets.session();
                    drop(source.decoder());
                    world.insert_resource(control);
                    session.audio = None;
                }
                session.events_mut().world.audio_commands = vec![
                    AudioCommand::Sound {
                        id: 1,
                        pan: 0,
                        volume: 127,
                        slot: None,
                    },
                    AudioCommand::voice(7),
                ];
                world.insert_resource(session);
                assert!(prepare_handoff(&mut world)?);
                let handle = world
                    .query::<&AudioPlayer<FieldSource>>()
                    .single(&world)?
                    .0
                    .clone();
                let mut frames = world
                    .resource::<bevy::asset::Assets<FieldSource>>()
                    .get(&handle)
                    .unwrap()
                    .decoder();
                let mut peak = 0.0_f32;
                for _ in 0..4096 {
                    let frame = frames.frame()?.unwrap();
                    assert_eq!(frame[0], frame[1], "saved mono setting was not applied");
                    peak = peak.max(frame[0].abs());
                }
                assert_eq!(frames.levels, [71, if muted { 0 } else { 127 }, 0]);
                assert!(!frames.stereo);
                assert_eq!(
                    peak == 0.,
                    muted,
                    "saved effects/voice settings were not applied"
                );
            }
        }
        Ok(())
    }

    #[test]
    #[ignore = "requires RESONANCE_TEST_ASSETS; no window or audio device"]
    fn handoff_defers_cues_until_settings_fit_in_the_queue() -> Result<()> {
        for (paranoid, stalled) in [(false, false), (true, false), (false, true)] {
            let mut assets = synthetic_assets();
            assets.diagnostics = Diagnostics::new(paranoid);
            assets.voice_gains = std::array::from_fn(|level| level as f32 / 127.);
            test_insert_voice(&mut assets, 7, Arc::new(test_clip([16384; 64], RATE, 1)));
            let (source, control) = Arc::new(assets).session();
            for _ in 0..511 {
                control.enqueue(Message::Stereo(true))?;
            }
            let mut session = handoff_session()?;
            let settings = &mut session
                .events_mut()
                .world
                .party
                .as_mut()
                .unwrap()
                .settings
                .preferences;
            settings.stereo = false;
            settings.event_voiceover = false;
            session.select_audio(control.assets.clone());
            session.audio = None;
            let completion = Arc::new(AtomicBool::new(false));
            session.events_mut().world.audio_commands = vec![AudioCommand::Voice {
                resource: 7,
                completion: Some(completion.clone()),
            }];
            let mut world = World::new();
            world.insert_resource(crate::loading::Resident::default());
            world.insert_resource(session);
            world.insert_resource(control);
            world.init_resource::<Trace>();
            let result = prepare_handoff(&mut world);
            assert_eq!(result.is_err(), paranoid);
            if !paranoid {
                assert!(!result?);
            }
            assert_eq!(
                world
                    .resource::<crate::new_game::Session>()
                    .events()
                    .world
                    .audio_commands
                    .len(),
                1
            );
            assert!(!completion.load(Ordering::Acquire));
            assert!(world.resource::<Trace>().0.is_empty());
            if stalled {
                // Retire a mixer that never drains while preserving its pending command.
                world.resource_mut::<Control>().stalled.as_mut().unwrap().1 =
                    std::time::Instant::now() - QUEUE_STALL;
                assert!(!prepare_handoff(&mut world)?);
                assert!(!world.contains_resource::<Control>());
                assert!(world.resource::<crate::new_game::Session>().audio.is_some());
                assert_eq!(
                    world
                        .resource::<crate::new_game::Session>()
                        .events()
                        .world
                        .audio_commands
                        .len(),
                    1
                );
                continue;
            }
            let mut frames = source.decoder();
            frames.frame()?;
            assert!(prepare_handoff(&mut world)?);
            assert_eq!(frames.frame()?.unwrap(), [0.; 2]);
            assert_eq!(frames.levels[2], 0);
            assert!(!frames.stereo);
            assert_eq!(world.resource::<Trace>().0.len(), 1);
        }
        Ok(())
    }

    #[test]
    #[ignore = "requires RESONANCE_TEST_ASSETS; no window or audio device"]
    fn stalled_handoffs_distinguish_empty_retries_from_partial_decoder_progress() -> Result<()> {
        for command_count in [0, 2] {
            let mut assets = synthetic_assets();
            assets.diagnostics = Diagnostics::default();
            let (source, control) = Arc::new(assets).session();
            let mut frames = source.decoder();
            let mut session = handoff_session()?;
            session.select_audio(control.assets.clone());
            session.audio = None;
            session.events_mut().world.audio_commands =
                vec![AudioCommand::StopVoice; command_count];
            let mut world = World::new();
            world.insert_resource(crate::loading::Resident::default());
            world.insert_resource(session);
            world.insert_resource(control);
            synchronize_settings(&mut world)?;
            while world
                .resource::<Control>()
                .enqueue(Message::Stereo(true))
                .is_ok()
            {}
            assert!(!leave_field(&mut world)?);
            world.resource_mut::<Control>().stalled.as_mut().unwrap().1 =
                std::time::Instant::now() - QUEUE_STALL;

            if command_count != 0 {
                frames.frame()?;
                for _ in 0..511 {
                    world.resource::<Control>().enqueue(Message::Stereo(true))?;
                }
                // One script cue fits, the second must retry. Decoder progress
                // restarts the timeout even though the complete batch did not fit.
                assert!(!leave_field(&mut world)?);
                assert!(world.contains_resource::<Control>());
                assert_eq!(
                    world
                        .resource::<crate::new_game::Session>()
                        .events()
                        .world
                        .audio_commands
                        .len(),
                    1,
                );
                world.resource_mut::<Control>().stalled.as_mut().unwrap().1 =
                    std::time::Instant::now() - QUEUE_STALL;
            }

            assert_eq!(leave_field(&mut world)?, command_count == 0);
            assert!(!world.contains_resource::<Control>());
            assert!(world.resource::<crate::new_game::Session>().audio.is_some());
        }
        Ok(())
    }

    #[test]
    #[ignore = "requires RESONANCE_TEST_ASSETS; no window or audio device"]
    fn scene_bank_handoff_defers_queue_pressure_and_recovers_decoder_failure() -> Result<()> {
        for paranoid in [false, true] {
            let mut assets = synthetic_assets();
            assets.diagnostics = Diagnostics::new(paranoid);
            let destination = Arc::new(assets.clone());
            let (source, control) = Arc::new(assets).session();
            while control.enqueue(Message::Stereo(true)).is_ok() {}
            let mut session = handoff_session()?;
            session.select_audio(destination.clone());
            let mut world = World::new();
            world.insert_resource(crate::loading::Resident::default());
            world.init_resource::<bevy::asset::Assets<FieldSource>>();
            world.insert_resource(session);
            world.insert_resource(control);
            let result = prepare_scene(&mut world);
            assert_eq!(result.is_err(), paranoid);
            if !paranoid {
                assert!(!result?);
            }
            assert!(Arc::ptr_eq(
                world
                    .resource::<crate::new_game::Session>()
                    .audio
                    .as_ref()
                    .unwrap(),
                &destination
            ));

            let mut frames = source.decoder();
            frames.frame()?;
            assert!(prepare_scene(&mut world)?);
            assert!(world.resource::<crate::new_game::Session>().audio.is_none());
            assert!(Arc::ptr_eq(
                &world.resource::<Control>().assets,
                &destination
            ));

            drop(frames);
            world
                .resource_mut::<crate::new_game::Session>()
                .select_audio(destination.clone());
            let result = prepare_scene(&mut world);
            assert_eq!(result.is_err(), paranoid);
            assert!(world.contains_resource::<crate::new_game::Session>());
            if paranoid {
                assert!(world.resource::<crate::new_game::Session>().audio.is_some());
                assert!(!world.contains_resource::<Control>());
            } else {
                assert!(result?);
                world.resource::<Control>().check()?;
                assert!(world.resource::<crate::new_game::Session>().audio.is_none());
            }
        }
        Ok(())
    }

    #[test]
    #[ignore = "requires RESONANCE_TEST_ASSETS; no window or audio device"]
    fn handoff_retains_unsent_commands_and_records_only_admitted_cues() -> Result<()> {
        for paranoid in [false, true] {
            let mut assets = synthetic_assets();
            assets.diagnostics = Diagnostics::new(paranoid);
            test_insert_voice(&mut assets, 7, Arc::new(test_clip([16384; 64], RATE, 1)));
            let (source, control) = Arc::new(assets).session();
            for _ in 0..511 {
                control.enqueue(Message::Stereo(true))?;
            }
            let completion = Arc::new(AtomicBool::new(false));
            let mut session = handoff_session()?;
            session.select_audio(control.assets.clone());
            session.audio = None;
            session.events_mut().world.audio_commands = vec![
                AudioCommand::StopSound(1),
                AudioCommand::Voice {
                    resource: 7,
                    completion: Some(completion.clone()),
                },
                AudioCommand::StopSound(2),
            ];
            let mut world = World::new();
            world.insert_resource(crate::loading::Resident::default());
            world.insert_resource(session);
            world.insert_resource(control);
            world.init_resource::<Trace>();
            let result = prepare_handoff(&mut world);
            assert_eq!(result.is_err(), paranoid);
            if !paranoid {
                assert!(!result?);
            }
            let pending = &world
                .resource::<crate::new_game::Session>()
                .events()
                .world
                .audio_commands;
            assert!(matches!(
                pending.as_slice(),
                [
                    AudioCommand::Voice { resource: 7, .. },
                    AudioCommand::StopSound(2)
                ]
            ));
            assert!(!completion.load(Ordering::Acquire));
            assert_eq!(world.resource::<Trace>().0.len(), 1);

            let mut frames = source.decoder();
            frames.frame()?;
            assert!(prepare_handoff(&mut world)?);
            assert!(
                world
                    .resource::<crate::new_game::Session>()
                    .events()
                    .world
                    .audio_commands
                    .is_empty()
            );
            assert_eq!(world.resource::<Trace>().0.len(), 3);
            let receive = frames.receive.as_ref().unwrap();
            assert!(matches!(
                receive.try_recv()?,
                Message::Script(AudioCommand::Voice { resource: 7, .. })
            ));
            assert!(matches!(
                receive.try_recv()?,
                Message::Script(AudioCommand::StopSound(2))
            ));
            assert!(
                receive.try_recv().is_err(),
                "admitted cue was duplicated on retry"
            );
        }
        Ok(())
    }

    #[test]
    fn stopped_field_slots_cancel_pending_starts_and_play_authored_releases() -> Result<()> {
        use resonance_audio::data::{Command, ScoreOrigin};
        let (mut resources, score, tables) = test_score_data(ScoreOrigin::SoundEffect);
        let program = resources.programs.get_mut(&1).unwrap();
        let wait = |milliseconds, key_off| Command::Wait {
            milliseconds,
            key_off,
            from_start: false,
            sample_end: false,
        };
        // Hold until released, sustain for 10 ms, then park the looping sample.
        *program.last_mut().unwrap() = wait(None, true);
        program.extend([wait(Some(10), false), wait(None, false)]);
        let mut assets = synthetic_assets();
        let sound_effect = Loaded::new(resources, score, tables, assets.reverbs)?;
        test_insert_sound(&mut assets, 1, Arc::new(sound_effect.into()));
        let assets = Arc::new(assets);
        for elapsed in [0, 73] {
            let (source, control) = assets.clone().session();
            let (reference, reference_control) = assets.clone().session();
            let mut frames = source.decoder();
            let mut reference = reference.decoder();
            let sound = AudioCommand::Sound {
                id: 1,
                pan: 64,
                volume: 127,
                slot: Some(3),
            };
            control.send(sound.clone())?;
            reference_control.send(sound)?;
            for _ in 0..elapsed {
                assert_eq!(frames.frame()?, reference.frame()?);
            }
            control.send(AudioCommand::StopSound(3))?;
            // This includes both the submitted block and the note's own release.
            for _ in elapsed..320 {
                let output = frames.frame()?.unwrap();
                if elapsed == 0 {
                    assert_eq!(output, [0.; 2]);
                } else {
                    assert_eq!(Some(output), reference.frame()?);
                    assert!(output[0] > 0.);
                }
            }
            assert!(frames.sounds.iter().all(|s| s.slot.is_none()));
            for _ in 0..960 {
                frames.frame()?;
            }
            assert!(frames.sounds.is_empty());
            assert_eq!(frames.frame()?.unwrap(), [0.; 2]);
        }
        Ok(())
    }

    #[test]
    fn failed_field_slot_replacements_leave_the_old_sound_playing() -> Result<()> {
        for paranoid in [false, true] {
            let mut assets = synthetic_assets();
            assets.diagnostics = Diagnostics::new(paranoid);
            test_insert_sound(&mut assets, 1, test_score());
            let (source, control) = Arc::new(assets.clone()).session();
            let (reference, reference_control) = Arc::new(assets).session();
            let mut frames = source.decoder();
            let mut reference = reference.decoder();
            let sound = |id| AudioCommand::Sound {
                id,
                pan: 64,
                volume: 127,
                slot: Some(3),
            };
            control.send(sound(1))?;
            reference_control.send(sound(1))?;
            for _ in 0..73 {
                assert_eq!(frames.frame()?, reference.frame()?);
            }
            for command in [
                sound(99),
                AudioCommand::Sound {
                    id: 1,
                    pan: 128,
                    volume: 127,
                    slot: Some(3),
                },
            ] {
                control.send(command)?;
                let result = frames.frame();
                assert!(result.is_err());
                assert_eq!(frames.sounds.len(), 1);
                assert_eq!(frames.sounds[0].slot, Some(3));
                for _ in 0..200 {
                    assert_eq!(frames.frame()?, reference.frame()?);
                }
            }
        }
        Ok(())
    }

    #[test]
    fn occupied_sound_slots_can_be_replaced_at_the_polyphony_limit() -> Result<()> {
        let mut assets = synthetic_assets();
        test_insert_sound(&mut assets, 1, test_score());
        let (source, control) = Arc::new(assets).session();
        let mut frames = source.decoder();
        for slot in 0..resonance_audio::sequence::VOICE_BUDGET as u8 {
            control.send(AudioCommand::Sound {
                id: 1,
                pan: 64,
                volume: 127,
                slot: Some(slot),
            })?;
        }
        for _ in 0..73 {
            frames.frame()?;
        }
        control.send(AudioCommand::Sound {
            id: 1,
            pan: 0,
            volume: 32,
            slot: Some(3),
        })?;
        frames.frame()?;
        let replacement = frames
            .sounds
            .iter()
            .filter(|sound| sound.slot == Some(3))
            .collect::<Vec<_>>();
        assert_eq!(replacement.len(), 1);
        assert_eq!(replacement[0].controls.pan, Some(0));
        assert_eq!(replacement[0].volume, 32. / 127.);
        for _ in 0..480 {
            frames.frame()?;
        }
        control.check()?;
        Ok(())
    }

    #[test]
    fn music_replacement_does_not_compete_with_cue_wrappers() -> Result<()> {
        let mut assets = synthetic_assets();
        let changed_reverb = [0.8, 0.7, 2., 0.4, 0.02];
        test_insert_music(&mut assets, 1, test_music(), None);
        test_insert_music(&mut assets, 2, test_music(), Some(changed_reverb));
        let (source, control) = Arc::new(assets).session();
        let mut frames = source.decoder();
        control.send(AudioCommand::Music(resonance_events::MusicCommand::Play(1)))?;
        for _ in 0..73 {
            frames.frame()?;
        }
        let held = (0..64)
            .map(|_| ScorePlayer::new(test_score(), &frames.synth))
            .collect::<Result<Vec<_>>>()?;
        control.send(AudioCommand::Music(resonance_events::MusicCommand::Play(2)))?;
        frames.frame()?;
        assert_eq!(
            frames.music.as_ref().map(|music| &music.key),
            Some(&test_music_key(2))
        );
        assert_eq!(frames.studio.music_reverb(), changed_reverb);
        drop(held);
        let mut audible = false;
        for _ in 0..640 {
            audible |= frames.frame()?.unwrap() != [0.; 2];
        }
        assert!(audible);
        control.check()?;
        Ok(())
    }

    fn prepared_voice() -> (resonance_content::field_audio::Voice, Arc<[u8]>) {
        let bytes = resonance_asset_writer::flac::encode(1, RATE, &[16384], None)
            .unwrap()
            .into();
        (
            resonance_content::field_audio::Voice {
                path: "audio/valid.flac".into(),
                frames: 1,
                sample_rate: RATE,
                source_sample_rate: RATE,
                channels: 1,
            },
            bytes,
        )
    }

    #[test]
    fn release_reaches_dry_and_aux_once_across_field_and_preset_changes() -> Result<()> {
        let assets = synthetic_assets();
        let mut reference = Studio::new(assets.reverbs)?;
        let (source, mut control) = Arc::new(assets).session();
        let mut frames = source.decoder();
        frames.synth.release([[160, -160], [160, -320], [0; 2]], 0);
        for frame in 0..640 {
            if frame == 73 {
                control.enter_field(synthetic_assets())?;
            }
            if frame == 199 {
                let parameters = [0.2, 0.7, 0.5, 0.4, 0.];
                frames.studio.set_music_reverb(parameters)?;
                reference.set_music_reverb(parameters)?;
            }
            let remaining = (160 - frame).max(0);
            let expected = reference
                .process([[remaining, -remaining], [remaining, -2 * remaining], [0; 2]])
                .map(|sample| sample as f32 / 32768.);
            assert_eq!(frames.frame()?.unwrap(), expected, "frame {frame}");
        }
        Ok(())
    }

    #[test]
    fn silent_start_initializes_both_effects_once_when_valid_assets_arrive() -> Result<()> {
        let (source, mut control) = Arc::new(Assets::silent(Diagnostics::new(false))).session();
        let mut frames = source.decoder();
        assert!(!frames.studio_initialized);
        let assets = synthetic_assets();
        let mut reference = Studio::new(assets.reverbs)?;
        control.enter_field(assets)?;
        assert_eq!(frames.frame()?.unwrap(), [0.; 2]);
        reference.process([[0; 2]; 3]);
        assert!(frames.studio_initialized);
        let mut audible_a = false;
        let mut audible_b = false;
        for frame in 0..6007 {
            let buses = if frame < 3000 {
                [[0; 2], [1000; 2], [0; 2]]
            } else {
                [[0; 2], [0; 2], [2000; 2]]
            };
            let expected = reference.process(buses);
            if frame < 3000 {
                audible_a |= expected != [0; 2];
            } else {
                audible_b |= expected != [0; 2];
            }
            assert_eq!(frames.studio.process(buses), expected);
        }
        assert!(audible_a && audible_b);
        let mut another = synthetic_assets();
        another.reverbs = [[0.1, 0.2, 0.3, 0.4, 0.01]; 2];
        control.enter_field(another)?;
        for _ in 0..337 {
            let expected = reference
                .process([[0; 2]; 3])
                .map(|v| (v as f32 / 32768.).clamp(-1., 1.));
            assert_eq!(frames.frame()?.unwrap(), expected);
        }
        Ok(())
    }

    #[test]
    fn invalid_audio_headers_fail_before_loading_media() -> Result<()> {
        use super::named_tests::{fixture, write};
        let root = fixture()?;
        let path = resonance_content::field_audio::mix::PATH;
        let original: serde_json::Value =
            serde_json::from_slice(&fs::read(root.path().join(path))?)?;
        for defect in ["missing_gains", "invalid_reverb", "voice_gains"] {
            let mut value = original.clone();
            match defect {
                "missing_gains" => {
                    value.as_object_mut().unwrap().remove("voice_gains");
                }
                "invalid_reverb" => value["reverbs"]["field"]["decay_seconds"] = (-1).into(),
                _ => value["voice_gains"] = serde_json::json!([]),
            }
            write(root.path(), path, &serde_json::to_vec(&value)?)?;
            assert!(resonance_content::library::Library::open(root.path(), &[]).is_err());
        }
        Ok(())
    }

    #[test]
    fn invalid_selected_music_is_fatal_under_both_diagnostic_policies() -> Result<()> {
        use super::named_tests::{fixture, write};
        let root = fixture()?;
        write(root.path(), "audio/music/test-song.flac", b"not a FLAC")?;
        let library = resonance_content::library::Library::open(root.path(), &[])?;
        for paranoid in [false, true] {
            assert!(
                Cache::default()
                    .capture_test_field(
                        "fields/iselia/field.jsonc",
                        &mut library.snapshot(),
                        Diagnostics::new(paranoid),
                        || false,
                    )
                    .is_err()
            );
        }
        Ok(())
    }

    #[test]
    fn music_without_a_preset_preserves_the_current_effect_and_invalid_presets_fail_admission()
    -> Result<()> {
        use super::named_tests::{fixture, write};
        let root = fixture()?;
        let preset = [0.8, 0.7, 2., 0.4, 0.02];
        let mut assets = synthetic_assets();
        test_insert_music(&mut assets, 1, test_music(), Some(preset));
        test_insert_music(&mut assets, 0, test_music(), None);
        let (source, _control) = Arc::new(assets).session();
        let mut frames = source.decoder();
        frames.command(AudioCommand::Music(MusicCommand::Play(1)))?;
        assert_eq!(frames.studio.music_reverb(), preset);
        frames.command(AudioCommand::Music(MusicCommand::Play(0)))?;
        assert_eq!(
            frames.music.as_ref().map(|music| &music.key),
            Some(&test_music_key(0))
        );
        assert_eq!(frames.studio.music_reverb(), preset);
        write(
            root.path(),
            "audio/music/test-song/music.jsonc",
            &serde_json::to_vec(&serde_json::json!({
                "file":"audio/music/test-song.flac", "reverb":{
                    "coloration":2., "mix":0., "decay_seconds":1., "damping":0., "predelay_seconds":0.
                }
            }))?,
        )?;
        assert!(resonance_content::library::Library::open(root.path(), &[]).is_err());
        Ok(())
    }

    #[test]
    fn named_voice_curve_controls_native_volume() -> Result<()> {
        let root = super::named_tests::fixture()?;
        let library = resonance_content::library::Library::open(root.path(), &[])?;
        let loaded = Cache::default().capture_test_field(
            "fields/iselia/field.jsonc",
            &mut library.snapshot(),
            Diagnostics::new(true),
            || false,
        )?;
        let (source, mut control) = loaded.session();
        let mut frames = source.decoder();
        let mut sample_at = |level| -> Result<[f32; 2]> {
            control.levels([127, 127, level])?;
            control.send(AudioCommand::voice(65543))?;
            frames.frame()?.context("voice mixer stopped")
        };
        let full = sample_at(127)?;
        assert!(full.into_iter().any(|sample| sample != 0.));
        assert_eq!(sample_at(0)?, [0.; 2]);
        for (sample, full) in sample_at(64)?.into_iter().zip(full) {
            assert!((sample - full * 64. / 127.).abs() < 0.000001);
        }
        Ok(())
    }

    #[test]
    fn missing_selected_audio_fails_without_consuming_successor_commands() {
        for paranoid in [false, true] {
            let diagnostics = Diagnostics::new(paranoid);
            let mut assets = synthetic_assets();
            assets.diagnostics = diagnostics.clone();
            test_insert_voice(
                &mut assets,
                7,
                Arc::new(test_clip(vec![16384; 32], RATE, 1)),
            );
            let (source, control) = Arc::new(assets).session();
            let missing = Arc::new(AtomicBool::new(false));
            control
                .send(AudioCommand::Voice {
                    resource: 99,
                    completion: Some(missing.clone()),
                })
                .unwrap();
            control
                .send(AudioCommand::Sound {
                    id: 999,
                    pan: 64,
                    volume: 127,
                    slot: None,
                })
                .unwrap();
            let played = Arc::new(AtomicBool::new(false));
            control
                .send(AudioCommand::Voice {
                    resource: 7,
                    completion: Some(played.clone()),
                })
                .unwrap();
            let mut frames = source.decoder();
            assert!(frames.frame().is_err());
            assert!(missing.load(Ordering::Acquire));
            assert!(!played.load(Ordering::Acquire));
            assert!(frames.voice.is_none());
            drop(frames);
            assert!(played.load(Ordering::Acquire));
        }
    }

    #[test]
    fn rejected_voice_requests_complete_and_the_queue_recovers() -> Result<()> {
        for paranoid in [false, true] {
            let diagnostics = Diagnostics::new(paranoid);
            let mut assets = synthetic_assets();
            assets.diagnostics = diagnostics.clone();
            test_insert_voice(
                &mut assets,
                7,
                Arc::new(test_clip(vec![16384; 32], RATE, 1)),
            );
            let (source, control) = Arc::new(assets).session();
            while control.enqueue(Message::Stereo(true)).is_ok() {}
            let rejected = Arc::new(AtomicBool::new(false));
            let result = control.send(AudioCommand::Voice {
                resource: 7,
                completion: Some(rejected.clone()),
            });
            assert!(result.is_err());
            assert!(rejected.load(Ordering::Acquire));
            let mut frames = source.decoder();
            frames.frame()?;
            let played = Arc::new(AtomicBool::new(false));
            control.send(AudioCommand::Voice {
                resource: 7,
                completion: Some(played.clone()),
            })?;
            assert!(frames.frame()?.unwrap().iter().any(|sample| *sample > 0.));
            assert!(!played.load(Ordering::Acquire));
            for _ in 0..32 {
                frames.frame()?;
            }
            control.acknowledge_frames(frames.frame);
            assert!(played.load(Ordering::Acquire));
            let waiting = std::array::from_fn::<_, 3, _>(|_| Arc::new(AtomicBool::new(false)));
            for (index, token) in waiting.iter().enumerate() {
                control.send(AudioCommand::Voice {
                    resource: 7,
                    completion: Some(token.clone()),
                })?;
                if index < 2 {
                    frames.frame()?;
                }
            }
            // One interrupted voice awaits sink consumption, one is playing,
            // and the third request is still queued when the decoder vanishes.
            assert_eq!(control.completions.lock().unwrap().len(), 1);
            assert!(waiting.iter().all(|token| !token.load(Ordering::Acquire)));
            drop(frames);
            assert!(waiting.iter().all(|token| token.load(Ordering::Acquire)));
            assert!(control.completions.lock().unwrap().is_empty());
            let disconnected = Arc::new(AtomicBool::new(false));
            let result = control.send(AudioCommand::Voice {
                resource: 7,
                completion: Some(disconnected.clone()),
            });
            assert!(result.is_err());
            assert!(disconnected.load(Ordering::Acquire));
        }
        Ok(())
    }

    #[test]
    #[ignore = "requires cooked fields; no window or audio device"]
    fn idle_field_observes_decoder_failure_and_recovers_or_exits() -> Result<()> {
        let root = std::env::var_os("RESONANCE_TEST_ASSETS").map_or_else(
            || Path::new(env!("CARGO_MANIFEST_DIR")).join("../../local/steam-assets"),
            std::path::PathBuf::from,
        );
        for paranoid in [false, true] {
            let diagnostics = Diagnostics::new(paranoid);
            let mut assets = synthetic_assets();
            assets.diagnostics = diagnostics.clone();
            test_insert_voice(&mut assets, 7, Arc::new(test_clip([16384; 32], RATE, 1)));
            let (source, control) = Arc::new(assets).session();
            let mut frames = source.decoder();
            let waiting = Arc::new(AtomicBool::new(false));
            let mut session = super::super::new_game::Session::load(&root)?;
            session.select_audio(control.assets.clone());
            session.audio = None;
            session.field_mut().voice_feedback = true;
            session.field_mut().events.world.audio_commands = vec![AudioCommand::Voice {
                resource: 7,
                completion: Some(waiting.clone()),
            }];
            let resident = super::super::loading::Resident::default();
            resident.active.store(true, Ordering::Release);
            let mut app = App::new();
            app.add_plugins((MinimalPlugins, AssetPlugin::default()))
                .init_asset::<Image>();
            let art = crate::field_view::prepared_live_test_art(
                &session,
                app.world().resource::<AssetServer>(),
            );
            app.init_resource::<bevy::asset::Assets<FieldSource>>()
                .add_message::<AppExit>()
                .insert_resource(super::super::diagnostics::Diagnostics(diagnostics))
                .insert_resource(art)
                .insert_resource(resident)
                .insert_resource(session)
                .insert_resource(control)
                .add_systems(Update, update);
            crate::field_weapons::without_models_for_test(app.world_mut());
            let handle = app
                .world_mut()
                .resource_mut::<bevy::asset::Assets<FieldSource>>()
                .add(source);
            let retired = app.world_mut().spawn(AudioPlayer(handle)).id();
            app.update();
            assert!(frames.frame()?.unwrap()[0] > 0.);
            assert!(!waiting.load(Ordering::Acquire));
            // An accepted voice is still waiting when a later selected command fails.
            app.world()
                .resource::<Control>()
                .send(AudioCommand::Music(MusicCommand::Play(999)))?;
            assert_eq!(frames.next(), None);
            drop(frames);
            assert!(
                app.world()
                    .resource::<super::super::new_game::Session>()
                    .field()
                    .events
                    .world
                    .audio_commands
                    .is_empty()
            );
            app.update();
            assert!(waiting.load(Ordering::Acquire));
            assert!(app.world().get_entity(retired).is_err());
            assert_eq!(
                !app.world().resource::<Messages<AppExit>>().is_empty(),
                paranoid
            );
            if paranoid {
                assert!(!app.world().contains_resource::<Control>());
                continue;
            }
            let handle = {
                let world = app.world_mut();
                world
                    .query::<&AudioPlayer<FieldSource>>()
                    .single(world)?
                    .0
                    .clone()
            };
            let mut replacement = app
                .world()
                .resource::<bevy::asset::Assets<FieldSource>>()
                .get(&handle)
                .unwrap()
                .decoder();
            let completed = Arc::new(AtomicBool::new(false));
            app.world_mut()
                .resource_mut::<super::super::new_game::Session>()
                .field_mut()
                .events
                .world
                .audio_commands
                .push(AudioCommand::Voice {
                    resource: 7,
                    completion: Some(completed.clone()),
                });
            app.update();
            assert!(replacement.frame()?.unwrap()[0] > 0.);
            for _ in 0..32 {
                replacement.frame()?;
            }
            let control = app.world().resource::<Control>();
            control.acknowledge_frames(replacement.frame);
            assert!(completed.load(Ordering::Acquire));
            control.check()?;
        }
        Ok(())
    }

    #[test]
    #[ignore = "requires cooked fields; no window or audio device"]
    fn field_transition_retries_full_audio_and_retires_stopped_audio() -> Result<()> {
        use super::super::{loading::Resident, new_game};
        let root = std::env::var_os("RESONANCE_TEST_ASSETS").map_or_else(
            || Path::new(env!("CARGO_MANIFEST_DIR")).join("../../local/steam-assets"),
            std::path::PathBuf::from,
        );
        for paranoid in [false, true] {
            for stopped in [false, true] {
                let diagnostics = Diagnostics::new(paranoid);
                let opening = native_field(&root, 5)?;
                let destination = native_field(&root, 340)?;
                let mut session = new_game::Session::load(&root)?;
                for tick in 0..3000 {
                    if session.field().events.world.field_transition.is_some() {
                        break;
                    }
                    session
                        .field_mut()
                        .step(resonance_game::field::FieldInput {
                            pressed_buttons: (resonance_events::input::Buttons::default())
                                .with(resonance_events::input::Button::Accept, tick % 120 == 0),
                            ..Default::default()
                        })?;
                }
                let request = session
                    .field()
                    .events
                    .world
                    .field_transition
                    .as_ref()
                    .unwrap();
                assert_eq!(request.map, native_field(&root, 340)?);
                let operation = request.operation.clone();
                session.field_mut().events.world.audio_commands.clear();
                let mut assets = synthetic_assets();
                assets.diagnostics = diagnostics.clone();
                test_insert_voice(&mut assets, 7, Arc::new(test_clip([16384; 32], RATE, 1)));
                let (source, control) = Arc::new(assets).session();
                session.select_audio(control.assets.clone());
                session.audio = None;
                let mut decoder = Some(source.decoder());
                let waiting = std::array::from_fn::<_, 2, _>(|_| Arc::new(AtomicBool::new(false)));
                for (index, token) in waiting.iter().enumerate() {
                    control.send(AudioCommand::Voice {
                        resource: 7,
                        completion: Some(token.clone()),
                    })?;
                    if index == 0 {
                        decoder.as_mut().unwrap().frame()?;
                    }
                }
                if stopped {
                    drop(decoder.take());
                } else {
                    while control.enqueue(Message::Stereo(true)).is_ok() {}
                }
                let mut resident = Resident::default();
                resident.diagnostics = diagnostics.clone();
                resident.active.store(true, Ordering::Release);
                let mut app = App::new();
                app.init_resource::<bevy::asset::Assets<FieldSource>>()
                    .init_resource::<ButtonInput<KeyCode>>()
                    .add_message::<AppExit>()
                    .insert_resource(super::super::diagnostics::Diagnostics(diagnostics.clone()))
                    .insert_resource(resident)
                    .insert_resource(crate::test_support::run_options(&root))
                    .insert_resource(session)
                    .insert_resource(control)
                    // Match the ordinary player: transition precedes audio update.
                    .add_systems(Update, (new_game::transition, update).chain());
                let handle = app
                    .world_mut()
                    .resource_mut::<bevy::asset::Assets<FieldSource>>()
                    .add(source);
                let entity = app.world_mut().spawn(AudioPlayer(handle)).id();
                app.update();
                assert!(app.world().resource::<Messages<AppExit>>().is_empty());
                if !stopped || paranoid {
                    let session = app.world().resource::<new_game::Session>();
                    assert_eq!(session.field_key(), Some(&opening));
                    assert!(session.field().events.world.field_transition.is_some());
                    assert!(operation.is_pending());
                }
                if let Some(frames) = &mut decoder {
                    assert!(waiting.iter().all(|token| !token.load(Ordering::Acquire)));
                    frames.frame()?;
                }
                if paranoid {
                    app.world_mut()
                        .resource_mut::<ButtonInput<KeyCode>>()
                        .press(KeyCode::Enter);
                }
                app.update();
                if !stopped {
                    let frames = decoder.as_mut().unwrap();
                    frames.frame()?;
                    app.world()
                        .resource::<Control>()
                        .acknowledge_frames(frames.frame);
                }
                let began = std::time::Instant::now();
                while app.world().resource::<new_game::Session>().field_key() == Some(&opening) {
                    ensure!(began.elapsed().as_secs() < 30, "field preparation stalled");
                    app.update();
                    std::thread::sleep(std::time::Duration::from_millis(1));
                }
                let session = app.world().resource::<new_game::Session>();
                assert_eq!(session.field_key(), Some(&destination));
                assert!(
                    session.audio.is_some(),
                    "destination audio was not retained"
                );
                assert!(app.world().resource::<Messages<AppExit>>().is_empty());
                assert!(waiting.iter().all(|token| token.load(Ordering::Acquire)));
                assert_eq!(app.world().get_entity(entity).is_err(), stopped);
                assert!(
                    diagnostics
                        .entries()
                        .iter()
                        .all(|entry| entry.scope == "field audio handoff")
                );
            }
        }
        Ok(())
    }

    #[test]
    fn voice_loader_handles_metadata_missing_files_and_replaced_pcm() {
        let (mut voice, bytes) = prepared_voice();
        let mut files = resonance_content::prepared::Files::default();
        files.insert(voice.path.clone(), bytes.clone());
        let load = |voice: &resonance_content::field_audio::Voice,
                    files: &resonance_content::prepared::Files| {
            Clip::capture(voice, &mut |asset, limit| {
                let bytes = files.read(asset)?;
                ensure!(bytes.len() <= limit, "voice exceeds size limit");
                Ok(bytes)
            })
        };
        let first = load(&voice, &files).unwrap();
        voice.sample_rate = 48000;
        let faster = load(&voice, &files).unwrap();
        assert!(!Arc::ptr_eq(&first, &faster));
        assert!(Arc::ptr_eq(&first.bytes, &faster.bytes));
        assert_eq!(faster.rate, 48000);
        voice.frames = 2;
        assert!(load(&voice, &files).is_err());
        voice.frames = 1;
        files.remove(&voice.path);
        assert!(load(&voice, &files).is_err());

        let bytes = resonance_asset_writer::flac::encode(1, RATE, &[8192], None)
            .unwrap()
            .into();
        files.insert(voice.path.clone(), bytes);
        let replaced = load(&voice, &files).unwrap();
        assert_eq!(replaced.value(0), 8192);
        assert_eq!(first.value(0), 16384);
        let released = Arc::downgrade(&first);
        let replacement = Arc::downgrade(&replaced);
        drop((first, faster, replaced));
        assert!(released.upgrade().is_none());
        assert!(replacement.upgrade().is_none());
        assert_eq!(load(&voice, &files).unwrap().value(0), 8192);
    }

    #[test]
    fn field_audio_rejects_oversized_owner_before_decoding() -> Result<()> {
        let root = super::named_tests::fixture()?;
        let path = "fields/iselia/field.jsonc";
        fs::File::create(root.path().join(path))?
            .set_len(resonance_content::preparation::JSON_LIMIT as u64 + 1)?;
        let error = resonance_content::library::Library::open(root.path(), &[])
            .err()
            .context("oversized document was accepted")?;
        assert!(format!("{error:#}").contains("exceeds"));
        Ok(())
    }

    #[test]
    fn valid_audio_banks_admit_entries_beyond_former_count_limits() -> Result<()> {
        let root = super::named_tests::fixture()?;
        let mut snapshot = resonance_content::library::Library::open(root.path(), &[])?.snapshot();
        let definition = snapshot
            .json::<resonance_content::field::document::Definition>(
                "fields/iselia/field.jsonc",
                resonance_content::preparation::JSON_LIMIT,
            )?
            .audio;
        let mut resolved = definition.resolve(&mut snapshot)?;
        let music = resolved.music.values().next().unwrap().clone();
        let effect = resolved
            .sounds
            .values()
            .find(|sound| sound.effect_file().is_some())
            .unwrap()
            .clone();
        let voice = resolved.sounds[&super::named_tests::sound_key(65543)].clone();
        resolved.music = (0..257)
            .map(|id| (test_music_key(id), music.clone()))
            .collect();
        let sound_key = |kind, id| {
            resonance_content::sound::Key::new(format!("audio/sounds/{kind}-{id}")).unwrap()
        };
        resolved.sounds = (0..1025)
            .map(|id| (sound_key("effect", id), effect.clone()))
            .collect();
        resolved
            .sounds
            .extend((0..4097).map(|id| (sound_key("voice", id), voice.clone())));
        resolved.bindings.music = resonance_content::resources::NativeBindings::new(
            (0..257).map(|id| (id as u32, test_music_key(id))),
        )?;
        resolved.bindings.sounds = resonance_content::resources::NativeBindings::new(
            (0..1025).map(|id| (id, sound_key("effect", id))),
        )?;
        resolved.bindings.voices = resonance_content::resources::NativeBindings::new(
            (0..4097).map(|id| (id, sound_key("voice", id))),
        )?;
        let environment = definition.environment(&mut snapshot)?;
        let loaded = Cache::default().capture_resolved(
            &environment,
            resolved,
            &mut snapshot,
            Diagnostics::new(true),
            &|| false,
        )?;
        assert_eq!(
            (
                loaded.named_recordings.len(),
                loaded
                    .named_sounds
                    .values()
                    .filter(|source| source.effect().is_some())
                    .count(),
                loaded
                    .named_sounds
                    .values()
                    .filter(|source| source.clip().is_some())
                    .count()
            ),
            (257, 1025, 4097)
        );
        assert!(Arc::ptr_eq(
            loaded.native_sound(0)?,
            loaded.native_sound(1024)?
        ));
        assert!(Arc::ptr_eq(
            loaded.native_voice(0)?,
            loaded.native_voice(4096)?
        ));
        Ok(())
    }

    #[test]
    #[ignore = "requires cooked Iselia fields; no window or audio device"]
    fn field_handoffs_preserve_music_pcm_and_retire_scene_voices() {
        let root = std::env::var_os("RESONANCE_TEST_ASSETS").map_or_else(
            || std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../local/cooked"),
            Into::into,
        );
        let library = resonance_content::library::Library::open(&root, &[]).unwrap();
        let mut banks = [332, 330, 340]
            .into_iter()
            .map(|id| Assets::for_native_field(&library, id).unwrap())
            .collect::<Vec<_>>();
        // A pending line belongs to the old scene even when its ID is reused.
        test_insert_voice(
            Arc::make_mut(&mut banks[0]),
            1,
            Arc::new(test_clip(vec![16384; 1000], RATE, 1)),
        );
        let initial = banks[0].clone();
        let (reference, reference_control) = initial.clone().session();
        let (source, mut control) = initial.session();
        let mut reference = reference.decoder();
        let mut frames = source.decoder();
        reference_control
            .send(AudioCommand::Music(MusicCommand::Play(7)))
            .unwrap();
        control
            .send(AudioCommand::Music(MusicCommand::Play(7)))
            .unwrap();
        let mut audible = false;
        for bank in banks.into_iter().skip(1) {
            // Cross score block boundaries and leave a live reverb tail.
            for _ in 0..RATE + 31 {
                let expected = reference.frame().unwrap().unwrap();
                assert_eq!(frames.frame().unwrap().unwrap(), expected);
                audible |= expected.iter().any(|sample| sample.abs() > 0.001);
            }
            let completion = Arc::new(AtomicBool::new(false));
            if frames.assets.native_voice(1).is_ok() {
                control
                    .send(AudioCommand::Voice {
                        resource: 1,
                        completion: Some(completion.clone()),
                    })
                    .unwrap();
            }
            let sound = frames
                .assets
                .bindings
                .sounds
                .iter()
                .find(|(_, key)| {
                    matches!(
                        frames.assets.named_sounds.get(key),
                        Some(PreparedSound::Score(_))
                    )
                })
                .unwrap()
                .0 as i16;
            control
                .send(AudioCommand::Sound {
                    id: sound,
                    pan: 64,
                    volume: 127,
                    slot: Some(1),
                })
                .unwrap();
            control.leave_field().unwrap();
            control.leave_field().unwrap();
            // Loading can last arbitrarily long without pausing the music.
            for _ in 0..913 {
                assert_eq!(frames.frame().unwrap(), reference.frame().unwrap());
            }
            assert!(frames.voice.is_none() && frames.sounds.is_empty());
            control.acknowledge_frames(frames.frame);
            assert!(control.completions.lock().unwrap().is_empty());
            assert_eq!(
                completion.load(Ordering::Acquire),
                frames.assets.native_voice(1).is_ok()
            );
            control.enter_field(bank).unwrap();
            control
                .send(AudioCommand::Music(MusicCommand::Play(7)))
                .unwrap();
        }
        for _ in 0..RATE {
            assert_eq!(frames.frame().unwrap(), reference.frame().unwrap());
        }
        assert!(audible);
        assert_eq!(
            control.rendered_frames(),
            reference_control.rendered_frames()
        );
        // A destination request resolves against its bank, including speech.
        let voice = frames
            .assets
            .bindings
            .voices
            .iter()
            .find(|(_, key)| {
                matches!(
                    frames.assets.named_sounds.get(key),
                    Some(PreparedSound::Stream(_))
                )
            })
            .unwrap()
            .0;
        let complete = Arc::new(AtomicBool::new(false));
        control
            .send(AudioCommand::Voice {
                resource: voice,
                completion: Some(complete.clone()),
            })
            .unwrap();
        frames.frame().unwrap();
        assert_eq!(frames.voice.as_ref().unwrap().frame, 1);
        assert!(control.completions.lock().unwrap().is_empty());
        assert!(!complete.load(Ordering::Acquire));
        control.check().unwrap();
        drop(control);
        assert!(frames.frame().unwrap().is_none());
    }

    #[test]
    #[ignore = "requires RESONANCE_TEST_ASSETS with the Tower of Salvation; no devices"]
    fn salvation_scene_keeps_kratos_theme_audible_after_battle() -> Result<()> {
        let root = std::path::PathBuf::from(
            std::env::var_os("RESONANCE_TEST_ASSETS").context("set RESONANCE_TEST_ASSETS")?,
        );
        let mut field = crate::field_test::Scene::story(&root, 535, 2_302_000, |entry| {
            let data = entry.data.as_ref().context("field metadata missing")?;
            entry.persistent.party.as_mut().unwrap().formation = [1, 2, 3, 4, 9]
                .into_iter()
                .map(|id| {
                    data.namespace
                        .as_ref()
                        .context("character namespace missing")?
                        .native_key::<resonance_content::characters::Entry>(id)
                })
                .collect::<Result<_>>()?;
            Ok(())
        })?;
        let theme = field
            .events
            .resources()
            .namespace()
            .map_err(anyhow::Error::msg)?
            .native_key::<resonance_content::music::Definition>(
                symphonia_constants::MusicId::Kratos.raw().into(),
            )?;
        let introduction =
            symphonia_constants::VoiceArchiveReference::EventScenes041Through050.raw() + 245;
        let mut heard_introduction = false;
        let battles = field.replay(|field| {
            let introducing = field.events.world.dialogue.values().any(|d| {
                d.body.tokens.iter().any(|token| {
                    matches!(token, resonance_events::dialogue::TextToken::Control { opcode, value }
                        if *opcode == symphonia_constants::MessageControl::Voice.raw()
                            && *value as u32 == introduction)
                })
            });
            if introducing && !heard_introduction {
                assert_eq!(
                    field.audio.frames.music.as_ref().map(|music| &music.key),
                    Some(&theme)
                );
                // The introduction opens on the same tick as a 300-tick fade.
                // Leave the window open until the music has reached its target.
                field.ticks(300, Default::default())?;
                let frames = &field.audio.frames;
                let music = frames
                    .music
                    .as_ref()
                    .context("Kratos theme stopped during its fade")?;
                assert_eq!(music.key, theme);
                assert!(
                    music.fade.value() > 0.5,
                    "Kratos theme was muted after the battle"
                );
                assert!(
                    frames
                        .music_block
                        .iter()
                        .flatten()
                        .any(|sample| sample.abs() > 0.001)
                );
                heard_introduction = true;
            }
            Ok(field.events.world.field_transition.is_some())
        })?;
        assert!(heard_introduction);
        assert_eq!(battles, 3);
        assert_eq!(field.story_progress()?, 2_306_000);
        assert_eq!(
            field.events.world.field_transition.as_ref().unwrap().map,
            native_field(&root, 277)?
        );
        Ok(())
    }

    #[test]
    #[ignore = "requires RESONANCE_TEST_ASSETS with Triet; no window or audio device"]
    fn colette_room_exit_restores_inn_music_before_the_next_scene() -> Result<()> {
        use crate::new_game::{FieldPackage, Session};
        use resonance_game::field::{FieldEntry, FieldInput};

        let mut app = crate::movie::tests::fixture();
        let root = app.world().resource::<crate::RunOptions>().assets.clone();
        let mut session = Session::load(&root)?;
        let namespace = session
            .events()
            .resources()
            .namespace()
            .map_err(anyhow::Error::msg)?;
        let room = native_field(&root, 528)?;
        let exterior = native_field(&root, 526)?;
        let scene_music = namespace.native_key::<resonance_content::music::Definition>(51)?;
        let inn_music = namespace.native_key::<resonance_content::music::Definition>(8)?;
        let package = FieldPackage::prepare(&root, &room, &mut Default::default(), || false)?;
        let mut persistent = session.field().events.persistent_state()?;
        persistent
            .memory
            .write(0x40, symphonia_script::Width::S32, 1_203_000)?;
        let field = package.enter(FieldEntry {
            persistent,
            data: Some(Arc::new(resonance_content::session::SessionData::load(
                &package.files,
            )?)),
            available_fields: package.files.catalogue()?.clone(),
            ..Default::default()
        })?;
        let package = Arc::new(package);
        session.activate(field, package.clone(), false);
        let mut audio = validation::Playback::new((*package.audio).clone(), session.field_mut());
        app.insert_resource(session);
        app.insert_resource(audio.control.clone());
        let mut heard_scene_music = false;
        for tick in 0..5000 {
            app.world_mut()
                .resource_mut::<Session>()
                .field_mut()
                .step(FieldInput {
                    pressed_buttons: Buttons::default().with(Button::Accept, tick % 2 == 0),
                    held_buttons: Buttons::default().with(Button::Accept, true),
                    ..Default::default()
                })?;
            let exiting = app
                .world()
                .resource::<Session>()
                .events()
                .world
                .field_transition
                .is_some();
            if exiting {
                // Exercise the production scene handoff before its usual audio update.
                let start = std::time::Instant::now();
                while app.world().resource::<Session>().field_key() == Some(&room) {
                    crate::new_game::transition(app.world_mut());
                    ensure!(start.elapsed().as_secs() < 30, "inn transition stalled");
                    std::thread::yield_now();
                }
            } else {
                flush_commands(app.world_mut())?;
            }
            audio.advance()?;
            heard_scene_music |=
                audio.frames.music.as_ref().map(|music| &music.key) == Some(&scene_music);
            if exiting {
                break;
            }
        }
        assert!(heard_scene_music);
        assert_eq!(
            app.world().resource::<Session>().field_key(),
            Some(&exterior)
        );
        assert_eq!(
            audio.frames.music.as_ref().map(|music| &music.key),
            Some(&inn_music)
        );

        // The next room inherits the same mixer; its script only changes volume.
        let package = FieldPackage::prepare(
            &root,
            &native_field(&root, 529)?,
            &mut Default::default(),
            || false,
        )?;
        let persistent = app
            .world()
            .resource::<Session>()
            .field()
            .events
            .persistent_state()?;
        let field = package.enter(FieldEntry {
            persistent,
            data: Some(Arc::new(resonance_content::session::SessionData::load(
                &package.files,
            )?)),
            available_fields: package.files.catalogue()?.clone(),
            ..Default::default()
        })?;
        let package = Arc::new(package);
        app.world_mut()
            .resource_mut::<Session>()
            .activate(field, package.clone(), false);
        app.world_mut()
            .resource_mut::<Control>()
            .enter_field((*package.audio).clone())?;
        for tick in 0..5000 {
            app.world_mut()
                .resource_mut::<Session>()
                .field_mut()
                .step(FieldInput {
                    pressed_buttons: Buttons::default().with(Button::Accept, tick % 2 == 0),
                    held_buttons: Buttons::default().with(Button::Accept, true),
                    ..Default::default()
                })?;
            flush_commands(app.world_mut())?;
            audio.advance()?;
            assert_eq!(
                audio.frames.music.as_ref().map(|music| &music.key),
                Some(&inn_music)
            );
            if app.world().resource::<Session>().field().story_progress()? == 1_204_000 {
                break;
            }
        }
        assert_eq!(
            app.world().resource::<Session>().field().story_progress()?,
            1_204_000
        );
        Ok(())
    }

    #[test]
    #[ignore = "requires imported Steam inn music; no window or audio device"]
    fn one_shot_music_finishes_and_can_be_requested_again() -> Result<()> {
        let root = std::env::var_os("RESONANCE_TEST_ASSETS").context("assets required")?;
        let library = resonance_content::library::Library::open(Path::new(&root), &[])?;
        let assets = Assets::for_native_field(&library, 96)?;
        let id = symphonia_constants::MusicId::HaveASweatDream.raw();
        let inn = assets.bindings.music.target(id.into())?.clone();
        let mut snapshot = library.snapshot();
        let music = snapshot.capture_resource(&inn)?;
        let song = resonance_content::music::capture(&mut snapshot, &music.file, &|| false)?;
        let recording = resonance_audio::recording::Prepared::from_source(song)?;
        assert!(recording.repeat().is_none());
        let duration = (u64::from(recording.frames()) * u64::from(RATE))
            .div_ceil(u64::from(recording.sample_rate()));
        let (source, _control) = assets.session();
        let mut frames = source.decoder();
        frames.command(AudioCommand::Music(MusicCommand::PlayJingle(id)))?;
        let mut audible = false;
        for _ in 0..duration {
            let frame = frames.frame()?.context("mixer stopped")?;
            audible |= frame.iter().any(|sample| sample.abs() > 0.001);
            assert!(frames.music.is_some(), "one-shot music ended early");
        }
        assert!(audible);
        assert!(frames.frame()?.is_some());
        assert!(frames.music.is_none(), "one-shot music did not finish");
        frames.command(AudioCommand::Music(MusicCommand::PlayJingle(id)))?;
        assert_eq!(frames.music.as_ref().map(|music| &music.key), Some(&inn));
        assert!((0..RATE * 2).any(|_| {
            frames
                .frame()
                .unwrap()
                .expect("mixer stopped on replay")
                .iter()
                .any(|sample| sample.abs() > 0.001)
        }));
        Ok(())
    }

    #[test]
    fn score_block_gains_preview_elapsed_time_without_advancing_the_fade() {
        let master = Fade::new(1., 1., 0).unwrap();
        let duration_ms = 10;
        let duration_frames = (duration_ms * u64::from(RATE)).div_ceil(1000);
        let mut fade = Fade::new(1., 0., duration_ms).unwrap();
        let elapsed_frames = 64;
        fade.advance(elapsed_frames);
        let expected = std::array::from_fn(|quantum| {
            let elapsed = elapsed_frames + quantum as u64 * CONTROL_FRAMES as u64;
            (1. - elapsed as f64 / duration_frames as f64) as f32
        });
        assert_eq!(block_gains(master, Some(fade)), expected);
        assert_eq!(
            fade.value(),
            expected[0],
            "preview must not advance the fade"
        );
        fade.advance(duration_frames - elapsed_frames - 1);
        assert!(fade.value() > 0.);
        fade.advance(1);
        assert_eq!(block_gains(master, Some(fade)), [0.; CONTROLS_PER_BLOCK]);
    }

    #[test]
    fn field_entry_clears_scripted_music_fades_before_destination_commands() -> Result<()> {
        let mut assets = synthetic_assets();
        test_insert_music(&mut assets, 0, test_music(), None);
        let assets = Arc::new(assets);
        let (source, mut control) = assets.clone().session();
        let mut frames = source.decoder();
        control.send(AudioCommand::Music(MusicCommand::Play(0)))?;
        control.levels([80, 127, 127])?;
        frames.frame()?;
        for (volume, duration_ticks) in [(0, 0), (50, 0), (0, 120)] {
            control.send(AudioCommand::MusicVolume {
                volume,
                duration_ticks,
            })?;
            for _ in 0..BLOCK_FRAMES {
                frames.frame()?;
            }
            let fade = frames.music.as_ref().unwrap().fade;
            // A skit returns the base bank while its volume ramp is still running.
            control.enter_field(assets.clone())?;
            frames.frame()?;
            let previous = frames.music.as_ref().unwrap().fade;
            assert_eq!(previous.value(), fade.value_at(1));
            if duration_ticks > 0 {
                assert!(previous.value() > previous.value_at(2));
            }
            control.leave_field()?;
            frames.frame()?;
            assert_eq!(
                frames.music.as_ref().unwrap().fade.value(),
                previous.value_at(1)
            );

            control.enter_scene(assets.clone(), false)?;
            frames.frame()?;
            assert_eq!(
                frames.music.as_ref().unwrap().fade.value(),
                previous.value_at(2)
            );
            control.leave_field()?;
            control.enter_field(assets.clone())?;
            control.send(AudioCommand::Music(MusicCommand::Play(0)))?;
            frames.frame()?;
            assert_eq!(frames.music.as_ref().unwrap().fade.value(), 1.);
            assert_eq!(frames.levels[0], 80, "keep the user's music setting");
        }
        control.enter_field(assets)?;
        control.send(AudioCommand::MusicVolume {
            volume: 50,
            duration_ticks: 0,
        })?;
        frames.frame()?;
        assert_eq!(frames.music.as_ref().unwrap().fade.value(), 50. / 127.);
        Ok(())
    }

    #[test]
    fn script_volume_uses_the_game_clock_and_accepts_long_fades() -> Result<()> {
        let mut assets = synthetic_assets();
        test_insert_music(&mut assets, 0, test_music(), None);
        let (source, _control) = Arc::new(assets).session();
        let mut frames = source.decoder();
        frames.command(AudioCommand::Music(resonance_events::MusicCommand::Play(0)))?;
        frames.command(AudioCommand::MusicVolume {
            volume: 50,
            duration_ticks: 0,
        })?;
        assert_eq!(frames.music.as_ref().unwrap().fade.value(), 50. / 127.);
        frames.command(AudioCommand::MusicVolume {
            volume: 0,
            duration_ticks: 1,
        })?;
        // An update is 1001/60000 seconds: 535 frames at the source's 32,028 Hz.
        let one_update = (u64::from(RATE) * 1001).div_ceil(60_000);
        for _ in 0..one_update - 1 {
            frames.frame()?;
        }
        assert!(frames.music.as_ref().unwrap().fade.value() > 0.);
        frames.frame()?;
        assert_eq!(frames.music.as_ref().unwrap().fade.value(), 0.);

        frames.command(AudioCommand::MusicVolume {
            volume: 72,
            duration_ticks: 7200,
        })?;
        // Two minutes of game updates include the rational clock's extra time.
        let duration = (120_120 * u64::from(RATE)).div_ceil(1000);
        frames.music.as_mut().unwrap().fade.advance(duration - 1);
        assert!(frames.music.as_ref().unwrap().fade.value() < 72. / 127.);
        frames.frame()?;
        assert_eq!(frames.music.as_ref().unwrap().fade.value(), 72. / 127.);
        Ok(())
    }

    #[test]
    fn sound_mode_changes_the_mixed_channels_without_restarting_sources() {
        let mut voice_gains = [1.; 128];
        voice_gains[0] = 0.;
        voice_gains[64] = 0.25;
        let mut assets = Assets {
            diagnostics: Diagnostics::new(true),
            voice_gains,
            ..synthetic_assets()
        };
        test_insert_voice(
            &mut assets,
            1,
            Arc::new(test_clip([16384, -8192].repeat(1000), RATE, 2)),
        );
        let (source, mut control) = Arc::new(assets).session();
        let mut frames = source.decoder();
        control.send(AudioCommand::voice(1)).unwrap();
        control.stereo(false).unwrap();
        assert_eq!(control.consumed_settings().unwrap(), None);
        assert_eq!([frames.next(), frames.next()], [Some(0.125); 2]);
        let mono = ConsumedSettings {
            stereo: false,
            levels: [127; 3],
            frame: 1,
        };
        assert_eq!(control.consumed_settings().unwrap(), Some(mono));
        control.stereo(true).unwrap();
        assert_eq!(control.consumed_settings().unwrap(), Some(mono));
        assert_eq!([frames.next(), frames.next()], [Some(0.5), Some(-0.25)]);
        assert_eq!(
            control.consumed_settings().unwrap(),
            Some(ConsumedSettings {
                stereo: true,
                levels: [127; 3],
                frame: 2,
            })
        );
        assert_eq!(frames.voice.as_ref().unwrap().frame, 2);
        control.levels([0, 0, 127]).unwrap();
        assert_eq!([frames.next(), frames.next()], [Some(0.5), Some(-0.25)]);
        control.levels([127, 127, 0]).unwrap();
        assert_eq!([frames.next(), frames.next()], [Some(0.); 2]);
        assert_eq!(frames.voice.as_ref().unwrap().frame, 4);
        control.levels([127, 127, 64]).unwrap();
        assert_eq!([frames.next(), frames.next()], [Some(0.125), Some(-0.0625)]);
        assert_eq!(
            control.consumed_settings().unwrap().unwrap().levels,
            [127, 127, 64]
        );
        control.check().unwrap();
    }

    #[test]
    fn movie_mutes_the_game_bus_without_pausing_sources_and_teardown_disconnects() {
        let mut assets = Assets {
            diagnostics: Diagnostics::new(true),
            ..synthetic_assets()
        };
        test_insert_voice(
            &mut assets,
            1,
            Arc::new(test_clip(vec![16384; 100000], RATE, 1)),
        );
        let (source, mut control) = Arc::new(assets).session();
        let mut frames = source.decoder();
        control.movie(true).unwrap();
        control.send(AudioCommand::voice(1)).unwrap();
        assert!(frames.by_ref().take(320).all(|sample| sample == 0.));
        assert_eq!(frames.voice.as_ref().unwrap().frame, 160);
        control.movie(false).unwrap();
        // Speech is outside the two synthesizer groups restored over two
        // seconds, so it returns immediately at centered mono gain.
        let restored: Vec<_> = frames.by_ref().take(130000).collect();
        assert!(
            restored
                .iter()
                .all(|sample| (*sample - 0.5 * std::f32::consts::FRAC_1_SQRT_2).abs() < 0.00001)
        );
        assert_eq!(frames.master.value(), 1.);
        control.check().unwrap();
        drop(control);
        assert_eq!(frames.next(), None);
        assert!(frames.voice.is_none());
    }
}

#[test]
fn explicit_silence_preserves_clock_without_allocating_pcm() -> Result<()> {
    let clock = resonance_content::field_audio::speech::Clock {
        frames: 64000,
        sample_rate: 32000,
        channels: 2,
    };
    let clip = Clip::silence(clock, Some(32028))?;
    assert_eq!(
        (clip.sample_count(), clip.rate, clip.channels),
        (128000, 32028, 2)
    );
    assert!(clip.bytes.is_empty());
    assert_eq!((clip.value(0), clip.value(127999)), (0, 0));
    assert!(Clip::silence(clock, Some(0)).is_err());
    Ok(())
}
