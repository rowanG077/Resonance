//! Field audio adapter: recorded music, live cue lifetimes and spoken lines.
//! The same source feeds Bevy and the device-free recorder.
pub(super) use crate::audio::PCM_SPEC;
use crate::audio_output::{PlaybackSettings, Player as AudioPlayer};
use crate::{audio::Feedback, new_game::Session};
use resonance_audio::playback::{ChannelCount, Decodable, SampleRate, Source};
#[path = "battle_audio.rs"]
pub(crate) mod battle;
mod effects;
mod music;
#[cfg(test)]
mod named_tests;
pub(crate) mod preview;
mod voices;
use music::MusicPlayer;
#[path = "field_audio_record.rs"]
mod record;
#[path = "field_audio_validation.rs"]
pub(super) mod validation;
#[cfg(test)]
#[path = "field_voice_tests.rs"]
mod voice_tests;
#[cfg(test)]
use crate::audio::fixtures::{Package, broken_score, rejected, score_data};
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
use resonance_content::{
    diagnostics::Diagnostics, library::Snapshot, music as music_resource, sound,
};
use resonance_events::{AudioCommand, MusicCommand, MusicMode, NamedAudioCommand};
use resonance_game::clock::{UPDATE_RATE_DENOMINATOR, UPDATE_RATE_NUMERATOR};
use std::{
    collections::BTreeMap,
    sync::{
        Arc, Mutex,
        atomic::{AtomicBool, AtomicU64, Ordering},
        mpsc::{self, Receiver, SyncSender},
    },
};
#[cfg(test)]
use std::{fs, path::Path};
use symphonia_script::authored::AssetReference;

const RATE: u32 = resonance_audio::SOURCE_RATE;
const COMMAND_CAPACITY: usize = 512;
#[derive(Clone)]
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
        bytes: Arc<[u8]>,
    ) -> Result<Arc<Self>> {
        voice.validate()?;
        let count = voice.frames as usize * usize::from(voice.channels);
        ensure!(
            bytes.len() <= count * 2 + 1024 * 1024,
            "voice exceeds size limit: {}",
            voice.path
        );
        Ok(Arc::new(Self::prepare(bytes, voice)?))
    }

    fn silence(
        clock: resonance_content::field_audio::speech::Clock,
        rate: Option<u32>,
    ) -> Result<Self> {
        clock.validate()?;
        let rate = rate.unwrap_or(clock.sample_rate);
        ensure!(
            resonance_content::field_audio::VOICE_RATES.contains(&rate),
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

    fn duration_frames(&self) -> u64 {
        ((self.sample_count() / self.channels) as u64 * u64::from(RATE))
            .div_ceil(u64::from(self.rate))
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
#[derive(Clone)]
pub(super) struct Assets {
    diagnostics: Diagnostics,
    named_music: BTreeMap<music_resource::Key, MusicSource>,
    named_sounds: BTreeMap<sound::Key, PreparedSound>,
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

fn script_audio<'a>(
    references: impl IntoIterator<Item = &'a AssetReference>,
) -> Result<Vec<AudioResource>> {
    references
        .into_iter()
        .filter_map(|reference| match reference.family.as_str() {
            "sound" => Some(
                sound::Key::new(reference.key.clone()).map(|key| AudioResource::Sound(key, None)),
            ),
            "music" => {
                Some(music_resource::Key::new(reference.key.clone()).map(AudioResource::Music))
            }
            _ => None,
        })
        .collect()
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

/// A borrowed view of the three operations that select an asset. Playback
/// keeps the original script command until its queue position is reached.
enum Request<'a> {
    Music(&'a music_resource::Key, bool),
    Effect {
        sound: &'a sound::Key,
        pan: u8,
        volume: u8,
        slot: Option<u8>,
        repeat: bool,
        entry: bool,
    },
    Voice {
        sound: &'a sound::Key,
        rate: Option<u32>,
        role: sound::Role,
    },
}

impl PreparedSound {
    fn supports(&self, role: sound::Role) -> bool {
        match role {
            sound::Role::Effect => self.effect().is_some(),
            sound::Role::RecordedVoice => self.clip().is_some(),
            sound::Role::ActionVoice => true,
        }
    }

    fn voice(
        &self,
        synth: &Synthesizer,
        role: sound::Role,
        rate: Option<u32>,
    ) -> Result<VoiceSource> {
        ensure!(
            self.supports(role),
            "synthesized voices use their program clock"
        );
        Ok(match self {
            Self::Score(effect) => {
                VoiceSource::Synthesized(ScorePlayer::new(effect.clone(), synth)?)
            }
            Self::Stream(clip) => {
                let mut clip = clip.clone();
                if let Some(rate) = rate {
                    ensure!(
                        resonance_content::field_audio::VOICE_RATES.contains(&rate),
                        "invalid voice rate"
                    );
                    Arc::make_mut(&mut clip).rate = rate;
                }
                VoiceSource::Recorded(clip)
            }
        })
    }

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
        snapshot: &mut Snapshot,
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
        snapshot: &mut Snapshot,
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
        snapshot: &mut Snapshot,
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
                .prepare(sound, snapshot.reader(cancelled))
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
        references: impl IntoIterator<Item = &'a AssetReference>,
        snapshot: &mut Snapshot,
        cancelled: &impl Fn() -> bool,
    ) -> Result<()> {
        let resources = script_audio(references)?;
        self.augment(assets, resources, snapshot, cancelled)
    }

    pub(super) fn augment(
        &mut self,
        assets: &mut Arc<Assets>,
        resources: Vec<AudioResource>,
        snapshot: &mut Snapshot,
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
                    if !assets.named_music.contains_key(&key) && !selected.music.contains_key(&key)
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
        assets.named_music.extend(extra.named_music);
        assets.named_sounds.extend(extra.named_sounds);
        assets.bindings = extra.bindings;
        Ok(())
    }
    pub(crate) fn capture_named(
        &mut self,
        definition: &resonance_content::field_audio::document::Definition,
        snapshot: &mut Snapshot,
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
        references: Vec<AssetReference>,
        snapshot: &mut Snapshot,
        cancelled: &impl Fn() -> bool,
    ) -> Result<()> {
        ensure!(!cancelled(), "skit audio preparation cancelled");
        let mut resources = script_audio(&references)?;
        resources.extend(
            skits
                .voices
                .keys()
                .cloned()
                .map(|key| AudioResource::Sound(key, None)),
        );
        self.augment(assets, resources, snapshot, cancelled)?;
        Arc::make_mut(assets).bindings.voices = skits.voice_bindings.clone();
        ensure!(!cancelled(), "skit audio preparation cancelled");
        Ok(())
    }

    pub(crate) fn capture_resolved(
        &mut self,
        definition: &resonance_content::field_audio::mix::Environment,
        resolved: resonance_content::field_audio::document::Resolved,
        snapshot: &mut Snapshot,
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
            ensure!(!cancelled(), "audio preparation cancelled");
            let prepared = self
                .recordings
                .capture(snapshot, &path, cancelled)
                .with_context(|| format!("music resource {id}: {path}"));
            ensure!(!cancelled(), "audio preparation cancelled");
            assets.named_music.insert(
                id.clone(),
                MusicSource {
                    key: id,
                    recording: prepared?,
                    reverb: music.reverb.map(Into::into),
                },
            );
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
            if assets.named_music.contains_key(key) {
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
    pub(super) fn references(&self) -> impl Iterator<Item = AssetReference> {
        self.named_music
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

    fn music_source(&self, key: &music_resource::Key) -> Result<MusicSource> {
        self.named_music
            .get(key)
            .cloned()
            .with_context(|| format!("music {key} is not prepared"))
    }

    /// Bind numeric and named requests against the bank that owns this
    /// command. Preloading and playback use exactly the same selector rules.
    fn request<'a>(&'a self, command: &'a AudioCommand) -> Result<Option<Request<'a>>> {
        use AudioCommand::*;
        use NamedAudioCommand as NamedCue;
        let native_effect = |id: i16, pan, volume, slot, repeat| -> Result<_> {
            let sound = self.bindings.sounds.target(id as u32)?;
            let entry = id == resonance_content::field_audio::ServiceCue::BattleEntry as i16;
            Ok(Request::Effect {
                sound,
                pan,
                volume,
                slot,
                repeat,
                entry,
            })
        };
        Ok(Some(match *command {
            Music(cmd @ (MusicCommand::Play(id) | MusicCommand::PlayJingle(id))) => {
                let key = self.bindings.music.target(i16::try_from(id)? as u32)?;
                Request::Music(key, matches!(cmd, MusicCommand::Play(_)))
            }
            Sound {
                id,
                pan,
                volume,
                slot,
            } => native_effect(id, pan, volume, slot, false)?,
            RepeatSound {
                id,
                pan,
                volume,
                slot,
            } => native_effect(id, pan, volume, Some(slot), true)?,
            Voice { resource, .. } => Request::Voice {
                sound: self.bindings.voices.target(resource)?,
                role: sound::Role::RecordedVoice,
                rate: None,
            },
            Named(NamedCue::Music { ref music, mode }) => {
                Request::Music(music, mode == MusicMode::Background)
            }
            Named(NamedCue::Sound {
                ref sound,
                pan,
                volume,
                slot,
                repeat,
            }) => Request::Effect {
                sound,
                pan,
                volume,
                slot,
                repeat,
                entry: false,
            },
            Named(NamedCue::Voice {
                ref sound,
                sample_rate,
                ..
            }) => Request::Voice {
                sound,
                rate: sample_rate,
                role: if sample_rate.is_some() {
                    sound::Role::RecordedVoice
                } else {
                    sound::Role::ActionVoice
                },
            },
            _ => return Ok(None),
        }))
    }

    /// Missing numeric bindings are command errors, not candidates for lazy loading.
    pub(super) fn missing_commands(&self, commands: &[AudioCommand]) -> Vec<AudioResource> {
        commands
            .iter()
            .filter_map(|command| {
                let (key, role) = match self.request(command).ok()?? {
                    Request::Music(key, _) => {
                        return (!self.named_music.contains_key(key))
                            .then(|| AudioResource::Music(key.clone()));
                    }
                    Request::Effect { sound, .. } => (sound, sound::Role::Effect),
                    Request::Voice { sound, role, .. } => (sound, role),
                };
                let ready = self
                    .named_sounds
                    .get(key)
                    .is_some_and(|source| source.supports(role));
                (!ready).then(|| AudioResource::Sound(key.clone(), Some(role)))
            })
            .collect()
    }
    fn silent(diagnostics: Diagnostics) -> Self {
        Self {
            diagnostics,
            named_music: BTreeMap::new(),
            named_sounds: BTreeMap::new(),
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
        self.named_music
            .iter()
            .map(|(key, source)| (key.as_str().to_owned(), observe_source(&source.recording)))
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
        let (send, receive) = mpsc::sync_channel(COMMAND_CAPACITY);
        let feedback = Arc::new(Feedback::default());
        let control = Control {
            assets: self.clone(),
            diagnostics: self.diagnostics.clone(),
            feedback: feedback.clone(),
            send,
            movie_active: false,
            stereo: true,
            levels: [127; 3],
            in_field: true,
            stalled: None,
        };
        (
            FieldSource {
                feedback,
                assets: self,
                receive: Arc::new(Mutex::new(Some(receive))),
            },
            control,
        )
    }
}

#[derive(Resource, Clone)]
pub(super) struct Control {
    assets: Arc<Assets>,
    diagnostics: Diagnostics,
    feedback: Arc<Feedback<FieldFeedback>>,
    send: SyncSender<Message>,
    movie_active: bool,
    stereo: bool,
    levels: [u8; 3],
    in_field: bool,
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
/// Complete lines on acknowledgement, independently of the order in which
/// field and battle streams submitted their final samples.
#[derive(Default)]
struct Completions(Mutex<Vec<(u64, Arc<AtomicBool>)>>);

impl Completions {
    fn schedule(&self, frame: u64, token: Arc<AtomicBool>) -> Result<()> {
        self.0
            .lock()
            .map_err(|_| anyhow::anyhow!("voice completion queue poisoned"))?
            .push((frame, token));
        Ok(())
    }

    fn release_through(&self, position: u64) {
        self.0
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .retain(|(end, token)| {
                if *end <= position {
                    token.store(true, Ordering::Release);
                }
                *end > position
            });
    }
}

#[derive(Default)]
struct FieldFeedback {
    completions: Completions,
    consumed_settings: Mutex<Option<ConsumedSettings>>,
    skipping: AtomicBool,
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

impl Message {
    fn completion(&self) -> Option<&Arc<AtomicBool>> {
        match self {
            Self::Battle(_, battle::Command::Voice { complete, .. }) => Some(complete),
            Self::Script(AudioCommand::Voice { completion, .. }) => completion.as_ref(),
            Self::Script(AudioCommand::Named(NamedAudioCommand::Voice { completion, .. })) => {
                completion.as_ref().map(|request| &request.signal)
            }
            _ => None,
        }
    }

    fn apply(self, frames: &mut Frames) -> Result<()> {
        let completion = self.completion().cloned();
        let result = match self {
            Self::Battle(command_id, command) => frames.battle_command(command_id, command),
            Self::Script(command) => frames.command(command).context("audio command"),
            Self::LeaveField => {
                frames.sound_bindings.fill(None);
                frames.sounds.clear();
                frames.stop_voice()
            }
            Self::FieldBank {
                assets,
                entering,
                reset_music_volume,
            } => {
                frames.initialize_studio(&assets)?;
                frames.assets = assets;
                if entering {
                    frames.sound_bindings.fill(None);
                    if reset_music_volume && let Some(music) = &mut frames.music {
                        music.fade = Fade::new(1., 1., 0)?;
                    }
                }
                Ok(())
            }
            Self::Stereo(stereo) => {
                frames.stereo = stereo;
                Ok(())
            }
            Self::Levels(levels) => {
                frames.levels = levels;
                Ok(())
            }
            Self::Movie(active) => {
                frames.movie_active = active;
                frames.master = Fade::new(
                    frames.master.value(),
                    if active { 0. } else { 1. },
                    if active { 0 } else { 2000 },
                )?;
                Ok(())
            }
        };
        finish_failed(result, completion)
    }
}

fn finish_failed(result: Result<()>, completion: Option<Arc<AtomicBool>>) -> Result<()> {
    result.inspect_err(|_| {
        if let Some(token) = completion {
            token.store(true, Ordering::Release);
        }
    })
}

/// Only bounded replay sessions collect this log. Recording an accepted
/// command must never block the next command from reaching the mixer.
#[derive(Resource, Default)]
pub(super) struct Trace(pub Vec<serde_json::Value>);
impl Control {
    pub(super) fn set_skipping(&self, skipping: bool) -> Result<()> {
        let state = &self.feedback.state;
        let previous = state.skipping.swap(skipping, Ordering::AcqRel);
        if skipping && !previous {
            state.completions.release_through(u64::MAX);
            self.enqueue(Message::Script(AudioCommand::StopVoice))?;
        }
        Ok(())
    }
    fn wait_for_queue(&mut self, error: anyhow::Error) -> Result<bool> {
        if queue_full(&error) && !self.queue_stalled() {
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
        let message = Message::Script(command);
        let token = message.completion().cloned();
        finish_failed(self.enqueue(message), token).context("audio request")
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
            .feedback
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
        self.feedback.state.completions.release_through(position);
    }
    pub fn rendered_frames(&self) -> u64 {
        self.feedback.rendered.load(Ordering::Relaxed)
    }
    pub(crate) fn consumed_settings(&self) -> Result<Option<ConsumedSettings>> {
        self.feedback
            .state
            .consumed_settings
            .lock()
            .map(|settings| *settings)
            .map_err(|_| anyhow::anyhow!("consumed audio settings lock poisoned"))
    }
}
#[derive(Asset, TypePath, Clone)]
pub(super) struct FieldSource {
    feedback: Arc<Feedback<FieldFeedback>>,
    assets: Arc<Assets>,
    receive: Arc<Mutex<Option<Receiver<Message>>>>,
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
    fn prepare_shared(&mut self, stereo: bool, gains: [f32; CONTROLS_PER_BLOCK]) -> Result<()> {
        self.controls.mono = !stereo;
        self.stream.set_shared_controls(gains.map(|gain| {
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
    fn mix(&mut self, buses: &mut BusFrame) -> bool {
        let frame = self.stream.shared_frame();
        if self.stream.shared_control_boundary() {
            self.controls.release = false;
        }
        let Some(frame) = frame else { return false };
        mix_buses(buses, frame);
        true
    }
}

/// Retain in one pass on the mixer thread. On an error leave that player
/// and all later players untouched, so the caller can apply its failure policy.
fn retain_active<T>(
    players: &mut Vec<T>,
    mut step: impl FnMut(&mut T) -> Result<bool>,
) -> Result<()> {
    let mut result = Ok(());
    players.retain_mut(|player| {
        if result.is_err() {
            return true;
        }
        match step(player) {
            Ok(active) => active,
            Err(error) => {
                result = Err(error);
                true
            }
        }
    });
    result
}

fn mix_buses(target: &mut BusFrame, source: BusFrame) {
    for (out, value) in target
        .iter_mut()
        .flatten()
        .zip(source.into_iter().flatten())
    {
        *out += value;
    }
}
struct Music {
    player: MusicPlayer,
    key: music_resource::Key,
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
            VoiceSource::Recorded(clip) => {
                Some(clip.duration_frames().saturating_sub(self.frame) + 1)
            }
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
    feedback: Arc<Feedback<FieldFeedback>>,
    assets: Arc<Assets>,
    receive: Option<Receiver<Message>>,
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
        let mut error = self
            .feedback
            .error
            .lock()
            .unwrap_or_else(|error| error.into_inner());
        error.get_or_insert(reason);
        if let Some(receive) = self.receive.take() {
            for message in receive.try_iter() {
                if let Some(token) = message.completion() {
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
        self.feedback.state.completions.release_through(u64::MAX);
        self.music = None;
        self.sounds.clear();
    }
    fn stop_voice(&mut self) -> Result<()> {
        if let Some(voice) = self.voice.take()
            && let Some(completion) = voice.completion
        {
            self.feedback
                .state
                .completions
                .schedule(self.frame, completion)?;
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
            AudioCommand::SoundReverb(preset) => self.studio.set_sound_preset(preset)?,
            AudioCommand::Music(MusicCommand::Resume) => {
                self.play_music(self.background_music.clone(), false)?
            }
            AudioCommand::Music(MusicCommand::Stop) => self.play_music(None, true)?,
            AudioCommand::Music(MusicCommand::Suspend) => self.play_music(None, false)?,
            AudioCommand::MusicVolume {
                volume,
                duration_ticks,
            } => {
                ensure!(volume < 128, "invalid music volume");
                let duration =
                    (u64::from(duration_ticks) * u64::from(RATE) * UPDATE_RATE_DENOMINATOR)
                        .div_ceil(UPDATE_RATE_NUMERATOR);
                if let Some(music) = &mut self.music {
                    let current = music.fade.with_ceiling(self.levels[0]);
                    music.fade =
                        Fade::from_frames(current.value(), f32::from(volume) / 127., duration)?;
                }
            }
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
            AudioCommand::StopVoice => self.stop_voice()?,
            // The cooker resolves unique owners across all eight native event banks.
            AudioCommand::SelectBank(bank) => ensure!(bank < 8, "invalid event sound bank {bank}"),
            request => self.start_request(request)?,
        }
        Ok(())
    }

    fn start_request(&mut self, command: AudioCommand) -> Result<()> {
        match self
            .assets
            .request(&command)?
            .context("missing playback selector")?
        {
            Request::Music(key, background) => {
                self.play_music(Some(self.assets.music_source(key)?), background)
            }
            Request::Effect {
                sound,
                pan,
                volume,
                slot,
                repeat,
                entry,
            } => {
                ensure!(
                    pan < 128 && volume < 128 && (!repeat || slot.is_some()),
                    "invalid cue controls"
                );
                let score = self
                    .assets
                    .named_sounds
                    .get(sound)
                    .and_then(PreparedSound::effect)
                    .with_context(|| format!("sound {sound} is not prepared"))?;
                self.start_sound(
                    BoundSound::new(score.clone(), pan, volume, entry),
                    slot,
                    repeat,
                )
            }
            Request::Voice { sound, rate, role } => {
                let source = self
                    .assets
                    .named_sounds
                    .get(sound)
                    .with_context(|| format!("voice {sound} is not prepared"))?
                    .voice(&self.synth, role, rate)?;
                let (completion, lease) = match command {
                    AudioCommand::Voice { completion, .. } => (completion, None),
                    AudioCommand::Named(NamedAudioCommand::Voice {
                        completion: Some(c),
                        ..
                    }) => (Some(c.signal), Some(c.operation)),
                    _ => (None, None),
                };
                self.stop_voice()?;
                self.voice = Some(FieldVoice {
                    source,
                    completion,
                    lease,
                    frame: 0,
                });
                Ok(())
            }
        }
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
    fn drain_commands(&mut self) -> Result<bool> {
        if self.receive.is_none() {
            return Ok(false);
        }
        loop {
            match self.receive.as_ref().unwrap().try_recv() {
                Ok(message) => message.apply(self)?,
                Err(mpsc::TryRecvError::Empty) => return Ok(true),
                Err(mpsc::TryRecvError::Disconnected) => {
                    self.retire("audio controls disconnected".into());
                    return Ok(false);
                }
            }
        }
    }

    fn frame(&mut self) -> Result<Option<[f32; 2]>> {
        if !self.drain_commands()? {
            return Ok(None);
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
        let mut levels = self.levels;
        if let Some(battle) = &self.battle {
            levels[1..].copy_from_slice(&battle.event_audio_levels());
        }
        let voice_level = self.assets.voice_gains[usize::from(levels[2])];
        self.advance_scores(f32::from(levels[1]) / 127., voice_level)?;
        // A failed cue must not consume an unrelated recording's next block.
        if let Some(music) = &mut self.music
            && self.frame.is_multiple_of(BLOCK_FRAMES as u64)
        {
            let scene = self.battle.as_ref().and_then(|b| b.scene_music(levels[0]));
            let gains = music
                .player
                .gains(self.master, music.fade, levels[0], scene);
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
        let buses = self.mix_scores()?;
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
        self.feedback.rendered.store(self.frame, Ordering::Relaxed);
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
                .feedback
                .state
                .consumed_settings
                .lock()
                .map_err(|_| anyhow::anyhow!("consumed audio settings lock poisoned"))? =
                Some(settings);
            self.previous_settings = Some(settings);
        }
        Ok(Some(output))
    }

    fn advance_scores(&mut self, effects_level: f32, voice_level: f32) -> Result<()> {
        if !self.sounds.is_empty() {
            let gains = block_gains(self.master).map(|v| v * effects_level);
            for sound in &mut self.sounds {
                sound.prepare_shared(self.stereo, gains)?;
            }
        }
        if let Some(FieldVoice {
            source: VoiceSource::Synthesized(player),
            ..
        }) = &mut self.voice
        {
            player.prepare_shared(
                self.stereo,
                block_gains(self.master).map(|v| v * voice_level),
            )?;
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
        Ok(())
    }

    fn mix_scores(&mut self) -> Result<BusFrame> {
        let mut buses = [[0; 2]; 3];
        retain_active(&mut self.sounds, |sound| {
            if sound.mix(&mut buses) {
                return Ok(true);
            }
            let Some(package) = &sound.repeat else {
                return Ok(false);
            };
            sound.stream = Stream::in_synthesizer(package.clone(), &self.synth)?;
            Ok(true)
        })?;
        if let Some(battle) = &mut self.battle {
            battle.frame(&mut buses, self.frame, &self.feedback.state.completions)?;
        }
        if let Some(FieldVoice {
            source: VoiceSource::Synthesized(player),
            frame,
            ..
        }) = &mut self.voice
        {
            *frame += 1;
            if !player.mix(&mut buses) {
                self.stop_voice()?;
            }
        }
        // Read after every player so submitted PCM and release tails reach
        // the shared studio exactly once, including after a player stops.
        mix_buses(&mut buses, self.synth.unread_frame());
        // A stopped or paused stream still owns the PCM it submitted for this block.
        mix_buses(
            &mut buses,
            self.stream_block[self.frame as usize % BLOCK_FRAMES],
        );
        Ok(buses)
    }
}

/// Preview the control updates in the next transport block.
fn block_gains(fade: Fade) -> [f32; CONTROLS_PER_BLOCK] {
    std::array::from_fn(|quantum| fade.value_at((quantum * CONTROL_FRAMES) as u64))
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
    fn channels(&self) -> ChannelCount {
        ChannelCount::new(2).unwrap()
    }
    fn sample_rate(&self) -> SampleRate {
        SampleRate::new(RATE).unwrap()
    }
}
impl Decodable for FieldSource {
    type Decoder = Frames;
    fn decoder(&self) -> Frames {
        Frames {
            synth: Synthesizer::default(),
            battle: None,
            feedback: self.feedback.clone(),
            assets: self.assets.clone(),
            receive: self
                .receive
                .lock()
                .expect("field audio consumer lock")
                .take(),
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
    if !world.contains_resource::<Session>() {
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
    if world.resource::<Session>().audio.is_some() && !super::new_game::scene_ready(world) {
        return;
    }
    if let Err(error) = prepare_handoff(world) {
        if let Some(mut session) = world.get_resource_mut::<Session>() {
            session.events_mut().cancel();
        }
        crate::diagnostics::fatal(world, "field audio adapter", error);
    }
}

// The ordinary update and immediate handoffs must enqueue the same settings
// before any cues. A partial queue admission remains retryable on Control.
fn synchronize_settings(world: &mut World) -> Result<()> {
    let owner = world.resource::<Session>();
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
    let movie = owner.movie_owns_audio();
    let mut control = world.resource_mut::<Control>();
    control.stereo(stereo).context("audio stereo setting")?;
    control.levels(levels).context("audio volume setting")?;
    control.movie(movie)
}

/// World cinematics inherit the score and its current fade from the preceding scene.
fn scene_music(session: &Session) -> Option<(Arc<Assets>, bool)> {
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
        .get_resource::<Session>()
        .is_some_and(Session::needs_media_poll)
    {
        let resident = world
            .get_resource::<super::loading::Resident>()
            .context("scene media preparation requires its resident owner")?
            .clone();
        if !world.resource_mut::<Session>().media_ready(&resident)? {
            return Ok(false);
        }
    }
    if let Some(control) = world.get_resource::<Control>()
        && let Err(error) = control.check()
    {
        recover_handoff(world, error)?;
    }
    let Some((assets, reset_music_volume)) = world.get_resource::<Session>().and_then(scene_music)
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
    let mut session = world.resource_mut::<Session>();
    session.audio = None;
    if session.is_field() {
        session.field_mut().voice_feedback = true;
    }
    Ok(true)
}

fn flush_commands(world: &mut World) -> Result<()> {
    let control = world
        .get_resource::<Control>()
        .context("field audio session is unavailable")?;
    control.check()?;
    // Empty polls must not invalidate predictions. Read the committed batch
    // in place and keep the first rejected cue and all successors for retry.
    let events = world.resource::<Session>().events();
    let commands = &events.world.audio_commands;
    if commands.is_empty() {
        return Ok(());
    }
    let frame = control.rendered_frames();
    let mut admitted = 0;
    let result = commands.iter().try_for_each(|command| {
        control.enqueue(Message::Script(command.clone()))?;
        admitted += 1;
        Ok(())
    });
    if world.contains_resource::<Trace>() {
        let tick = events.tick();
        let records = commands[..admitted]
            .iter()
            .map(|command| {
                serde_json::json!({
                    "tick":tick,"source_frame":frame,"command":format!("{command:?}")
                })
            })
            .collect::<Vec<_>>();
        world.resource_mut::<Trace>().0.extend(records);
    }
    let mut session = world.resource_mut::<Session>();
    session.events_mut().world.audio_commands.drain(..admitted);
    if result.is_ok() {
        session.retire_skit_media();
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
        || !prepare_scene(world)?
    {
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

fn queue_full(error: &anyhow::Error) -> bool {
    matches!(
        error.downcast_ref::<mpsc::TrySendError<Message>>(),
        Some(mpsc::TrySendError::Full(_))
    )
}

pub(super) fn recover_handoff(world: &mut World, error: anyhow::Error) -> Result<bool> {
    let diagnostics = world
        .get_resource::<Control>()
        .map(|control| control.diagnostics.clone())
        .unwrap_or_else(|| super::diagnostics::policy(world));
    let full = queue_full(&error)
        && world
            .get_resource_mut::<Control>()
            .is_none_or(|mut control| !control.queue_stalled());
    if !full {
        if let Some(assets) = world
            .get_resource::<Control>()
            .map(|control| control.assets.clone())
            && let Some(mut session) = world.get_resource_mut::<Session>()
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
mod fixtures;
#[cfg(test)]
use fixtures::*;
#[cfg(test)]
pub(super) mod tests;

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
