//! Named effects are either editable synthesis programs or ordinary recordings.
//! Both kinds use the caller's cue controls, shared voice budget and effects studio.
use crate::{
    BLOCK_FRAMES, CONTROL_FRAMES, CONTROLS_PER_BLOCK, SOURCE_RATE,
    package::{Loaded, SampleCache, editable::Program},
    recording::{Point, stereo_sample},
    sequence::{
        BusFrame, LiveControls,
        shared::{EffectVoice, Synthesizer},
    },
};
use anyhow::{Context, Result, ensure};
use serde::{Deserialize, Serialize};
use std::sync::{Arc, Mutex, MutexGuard};

pub mod bake;
pub mod recipe;
pub use recipe::Recipe;
pub const MAX_FLAC_BYTES: usize = 65 * 1024 * 1024;
const MAX_SAMPLES: usize = 16_000_000;

#[derive(Serialize, Deserialize, symphonia_script::AssetSchema)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum Definition {
    Synthesized(Recipe),
    Wave(Wave),
    Silence(Silence),
}

#[derive(Serialize, Deserialize, symphonia_script::AssetSchema)]
#[serde(deny_unknown_fields)]
pub struct Silence {
    pub frames: u32,
    pub sample_rate: u32,
}

impl Silence {
    fn prepare(self, environment: Option<[[f32; 5]; 2]>) -> Result<Recording> {
        ensure!(
            (1..=8_000_000).contains(&self.frames) && (8000..=192000).contains(&self.sample_rate),
            "invalid silent effect clock"
        );
        let reverbs = environment.context("silent effect requires a playback environment")?;
        for parameters in reverbs {
            crate::reverb::validate_parameters(parameters)?;
        }
        Ok(Recording {
            audio: Samples {
                pcm: Vec::new(),
                frames: self.frames,
                stereo: true,
                rate: self.sample_rate,
            },
            alternatives: Vec::new(),
            repeat: None,
            gain: 1.,
            start_centered: false,
            sends: [0.; 2],
            release_frames: (5 * u64::from(SOURCE_RATE)).div_ceil(1000),
            reverbs,
        })
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Serialize, Deserialize, symphonia_script::AssetSchema)]
#[serde(deny_unknown_fields)]
pub struct Loop {
    pub start_frame: u32,
    pub end_frame: u32,
}

/// Try these recordings in order before falling back to the wave's own audio.
#[derive(Clone, Serialize, Deserialize, symphonia_script::AssetSchema)]
#[serde(deny_unknown_fields)]
pub struct Alternative {
    pub chance_percent: u8,
    #[asset_schema(as = "crate::package::RecordingReference")]
    pub audio: String,
}

#[derive(Clone, Serialize, Deserialize, symphonia_script::AssetSchema)]
#[serde(deny_unknown_fields)]
pub struct Wave {
    #[asset_schema(as = "crate::package::RecordingReference")]
    pub audio: String,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub alternatives: Vec<Alternative>,
    #[serde(default, rename = "loop", skip_serializing_if = "Option::is_none")]
    pub repeat: Option<Loop>,
    #[serde(default = "unit")]
    pub gain: f32,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub start_centered: bool,
    #[serde(default)]
    pub sends: [f32; 2],
    #[serde(default = "release_ms")]
    pub release_ms: u32,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub reverbs: Option<[[f32; 5]; 2]>,
}
fn unit() -> f32 {
    1.
}
fn release_ms() -> u32 {
    5
}

impl Definition {
    pub fn read(
        path: &str,
        read: &mut impl FnMut(&str, usize) -> Result<Arc<[u8]>>,
    ) -> Result<Self> {
        crate::package::recording_path(path)?;
        if path.ends_with(".flac") || path.contains('#') {
            Ok(Self::Wave(Wave::new(path.into())))
        } else {
            ensure!(
                path.ends_with(".jsonc"),
                "effect must be a named recording, FLAC or JSONC recipe"
            );
            Ok(serde_json::from_slice(&read(path, 16 * 1024 * 1024)?)?)
        }
    }

    pub fn reverbs(&self) -> Option<[[f32; 5]; 2]> {
        match self {
            Self::Synthesized(program) => program.reverbs,
            Self::Wave(wave) => wave.reverbs,
            Self::Silence(_) => None,
        }
    }

    /// Native fidelity fixtures can explicitly require a synthesized definition.
    pub fn into_program(
        self,
        read: &mut impl FnMut(&str, usize) -> Result<Arc<[u8]>>,
    ) -> Result<Program> {
        match self {
            Self::Synthesized(program) => program.expand(read),
            Self::Wave(_) | Self::Silence(_) => anyhow::bail!("expected a synthesized effect"),
        }
    }

    pub fn prepare_in(
        self,
        environment: Option<[[f32; 5]; 2]>,
        read: &mut impl FnMut(&str, usize) -> Result<Arc<[u8]>>,
        cache: &mut SampleCache,
    ) -> Result<Prepared> {
        Ok(match self {
            Self::Synthesized(program) => {
                Prepared::from(program.expand(read)?.prepare_in(environment, read, cache)?)
            }
            Self::Wave(wave) => Prepared::Wave(Arc::new(wave.prepare(environment, read)?)),
            Self::Silence(clock) => Prepared::Wave(Arc::new(clock.prepare(environment)?)),
        })
    }
}

#[derive(Clone)]
pub enum Prepared {
    Synthesized(Arc<Loaded>),
    Wave(Arc<Recording>),
}
impl From<Loaded> for Prepared {
    fn from(program: Loaded) -> Self {
        Self::Synthesized(Arc::new(program))
    }
}
impl From<Arc<Loaded>> for Prepared {
    fn from(program: Arc<Loaded>) -> Self {
        Self::Synthesized(program)
    }
}
impl From<Arc<Prepared>> for Prepared {
    fn from(effect: Arc<Prepared>) -> Self {
        (*effect).clone()
    }
}
impl Prepared {
    /// Silent timing placeholders also use the wave player.
    pub fn is_recording(&self) -> bool {
        matches!(self, Self::Wave(wave) if !wave.audio.pcm.is_empty())
    }

    /// Resolve the play request once. Later pan commands use their own value.
    pub fn initial_pan(&self, requested: u8) -> u8 {
        match self {
            Self::Wave(wave) if wave.start_centered => 64,
            _ => requested,
        }
    }

    pub fn reverbs(&self) -> [[f32; 5]; 2] {
        match self {
            Self::Synthesized(program) => program.reverbs(),
            Self::Wave(wave) => wave.reverbs,
        }
    }
    pub fn program(&self) -> Option<&Loaded> {
        match self {
            Self::Synthesized(program) => Some(program),
            Self::Wave(_) => None,
        }
    }
}

struct Samples {
    pcm: Vec<i16>,
    frames: u32,
    stereo: bool,
    rate: u32,
}
pub struct Recording {
    audio: Samples,
    alternatives: Vec<(u8, Samples)>,
    repeat: Option<Loop>,
    gain: f32,
    start_centered: bool,
    sends: [f32; 2],
    release_frames: u64,
    reverbs: [[f32; 5]; 2],
}
impl Wave {
    pub fn new(audio: String) -> Self {
        Self {
            audio,
            alternatives: Vec::new(),
            repeat: None,
            gain: unit(),
            start_centered: false,
            sends: [0.; 2],
            release_ms: release_ms(),
            reverbs: None,
        }
    }

    fn prepare(
        self,
        environment: Option<[[f32; 5]; 2]>,
        read: &mut impl FnMut(&str, usize) -> Result<Arc<[u8]>>,
    ) -> Result<Recording> {
        ensure!(
            self.gain.is_finite()
                && (0.0..=4.0).contains(&self.gain)
                && self
                    .sends
                    .iter()
                    .all(|v| v.is_finite() && (0.0..=1.0).contains(v))
                && self.release_ms <= 5000,
            "invalid recorded effect gain, sends or release"
        );
        ensure!(
            self.reverbs.is_none() || environment.is_none(),
            "shared effects inherit their playback environment; remove inline reverbs"
        );
        let reverbs = self
            .reverbs
            .or(environment)
            .context("recorded effect requires a playback environment")?;
        for parameters in reverbs {
            crate::reverb::validate_parameters(parameters)?;
        }
        ensure!(
            self.alternatives.len() <= 255
                && self
                    .alternatives
                    .iter()
                    .all(|a| (1..100).contains(&a.chance_percent)),
            "invalid recorded effect alternatives"
        );
        // The decoded budget belongs to the whole cue, including every possible take.
        let mut remaining = MAX_SAMPLES;
        let mut load = |path: &str| {
            let audio = Samples::read(path, self.repeat, remaining, read)?;
            remaining -= audio.pcm.len();
            Ok::<_, anyhow::Error>(audio)
        };
        let audio = load(&self.audio)?;
        let alternatives = self
            .alternatives
            .iter()
            .map(|a| Ok((a.chance_percent, load(&a.audio)?)))
            .collect::<Result<Vec<_>>>()?;
        Ok(Recording {
            audio,
            alternatives,
            repeat: self.repeat,
            gain: self.gain,
            start_centered: self.start_centered,
            sends: self.sends,
            release_frames: (u64::from(self.release_ms) * u64::from(SOURCE_RATE)).div_ceil(1000),
            reverbs,
        })
    }
}

impl Samples {
    fn read(
        path: &str,
        repeat: Option<Loop>,
        remaining: usize,
        read: &mut impl FnMut(&str, usize) -> Result<Arc<[u8]>>,
    ) -> Result<Self> {
        crate::package::recording_path(path)?;
        let bytes =
            read(path, MAX_FLAC_BYTES).with_context(|| format!("recorded effect {path}"))?;
        ensure!(
            bytes.len() <= MAX_FLAC_BYTES,
            "recorded effect exceeds read budget"
        );
        let reader = crate::flac::Reader::from_bytes(&bytes)
            .with_context(|| format!("decode effect {path}"))?;
        let spec = reader.format();
        let frames = spec.frames;
        let pcm = reader.decode(remaining)?;
        if let Some(repeat) = repeat {
            ensure!(
                repeat.start_frame < repeat.end_frame && repeat.end_frame <= frames,
                "effect loop exceeds the current FLAC frame count"
            );
        }
        Ok(Self {
            pcm,
            frames,
            stereo: spec.channels == 2,
            rate: spec.sample_rate,
        })
    }
}

pub enum Stream {
    Synthesized(crate::sequence::stream::Stream),
    Wave(Box<WaveStream>),
}
impl Stream {
    pub fn in_synthesizer(effect: impl Into<Prepared>, synth: &Synthesizer) -> Result<Self> {
        Ok(match effect.into() {
            Prepared::Synthesized(program) => Self::Synthesized(
                crate::sequence::stream::Stream::in_synthesizer(program, false, synth)?,
            ),
            Prepared::Wave(recording) => Self::Wave(Box::new(WaveStream {
                recording,
                synth: synth.clone(),
                state: Mutex::new(WaveState::default()),
            })),
        })
    }
    pub fn set_shared_controls(&self, controls: [LiveControls; CONTROLS_PER_BLOCK]) -> Result<()> {
        match self {
            Self::Synthesized(stream) => stream.set_shared_controls(controls),
            Self::Wave(stream) => {
                crate::sequence::stream::validate_controls(controls)?;
                let mut state = stream.state();
                state.controls = controls;
                if stream.synth.frame().is_multiple_of(BLOCK_FRAMES as u64) {
                    let priority = controls[0].priority.unwrap_or(0);
                    if !state.started {
                        state.started = true;
                        state.voice = stream.synth.effect_voice(priority);
                        if let Some(voice) = &state.voice {
                            state.alternative = stream
                                .recording
                                .alternatives
                                .iter()
                                .position(|(chance, _)| voice.chance(*chance));
                        }
                    } else if let Some(voice) = &state.voice {
                        voice.priority(priority);
                    }
                }
                Ok(())
            }
        }
    }
    pub fn shared_frame(&self) -> Option<BusFrame> {
        match self {
            Self::Synthesized(stream) => stream.shared_frame(),
            Self::Wave(stream) => stream.frame(),
        }
    }
    pub fn started(&self) -> bool {
        match self {
            Self::Synthesized(stream) => stream.started(),
            Self::Wave(stream) => stream.state().started,
        }
    }
    pub fn shared_control_boundary(&self) -> bool {
        match self {
            Self::Synthesized(stream) => stream.shared_control_boundary(),
            Self::Wave(stream) => {
                let state = stream.state();
                state.started
                    && state
                        .frame
                        .is_some_and(|frame| frame.is_multiple_of(BLOCK_FRAMES as u64))
            }
        }
    }
    pub fn submitted_until(&self) -> u64 {
        match self {
            Self::Synthesized(stream) => stream.submitted_until(),
            Self::Wave(stream) => stream.state().frame.map_or(0, |frame| frame + 1),
        }
    }
}

pub struct WaveStream {
    recording: Arc<Recording>,
    synth: Synthesizer,
    state: Mutex<WaveState>,
}
#[derive(Default)]
struct WaveState {
    position: u64,
    alternative: Option<usize>,
    controls: [LiveControls; CONTROLS_PER_BLOCK],
    voice: Option<EffectVoice>,
    started: bool,
    released: Option<u64>,
    frame: Option<u64>,
    last: Option<BusFrame>,
}
impl WaveStream {
    fn state(&self) -> MutexGuard<'_, WaveState> {
        self.state.lock().expect("recorded effect lock poisoned")
    }

    fn frame(&self) -> Option<BusFrame> {
        let mut state = self.state();
        let clock = self.synth.frame().saturating_sub(1);
        if state.frame != Some(clock) {
            state.frame = Some(clock);
            state.last = self.render(&mut state, clock);
            if state.last.is_none() {
                state.voice = None;
            }
        }
        state.last
    }

    fn render(&self, state: &mut WaveState, clock: u64) -> Option<BusFrame> {
        if !state.started {
            return Some([[0; 2]; 3]);
        }
        // Once admitted, the lease is the only liveness flag. Returning None
        // drops it after the final sample, release, or voice replacement.
        let voice = state.voice.as_ref()?;
        if !voice.active() {
            if let Some(last) = state.last {
                self.synth.release(last, 0);
            }
            return None;
        }
        let controls = state.controls[(clock % BLOCK_FRAMES as u64) as usize / CONTROL_FRAMES];
        if controls.release && state.released.is_none() {
            state.released = Some(0);
        }
        let fade = if let Some(released) = state.released {
            if released >= self.recording.release_frames {
                return None;
            }
            state.released = Some(released + 1);
            1. - released as f32 / self.recording.release_frames as f32
        } else {
            1.
        };
        let audio = state
            .alternative
            .map_or(&self.recording.audio, |i| &self.recording.alternatives[i].1);
        let repeat = self.recording.repeat.map(|r| r.start_frame..r.end_frame);
        let first = state.position == 0;
        let point = Point::at(&mut state.position, SOURCE_RATE, audio.frames, repeat)?;
        let pcm = if audio.pcm.is_empty() {
            [0.; 2]
        } else {
            let sample = |index| stereo_sample(&audio.pcm, audio.stereo, index);
            point.blend(sample(point.index)?, sample(point.next)?)
        };
        state.position += u64::from(audio.rate);
        let pan = controls.pan.unwrap_or(64);
        let pan = if pan <= 64 {
            f32::from(pan) / 128.
        } else {
            0.5 + f32::from(pan - 64) / 126.
        };
        let gains = if !audio.stereo {
            [
                (pan * std::f32::consts::FRAC_PI_2).cos(),
                (pan * std::f32::consts::FRAC_PI_2).sin(),
            ]
        } else {
            [
                if pan > 0.5 {
                    ((1. - pan) * std::f32::consts::PI).sin()
                } else {
                    1.
                },
                if pan < 0.5 {
                    (pan * std::f32::consts::PI).sin()
                } else {
                    1.
                },
            ]
        };
        let mut pcm = std::array::from_fn::<_, 2, _>(|channel| pcm[channel] * gains[channel]);
        if controls.mono {
            pcm = [(pcm[0] + pcm[1]) * 0.5; 2];
        }
        let gain = self.recording.gain
            * fade
            * controls.source_volume
            * f32::from(controls.sound_velocity.unwrap_or(127))
            / 127.;
        let buses = [
            controls.volume,
            self.recording.sends[0],
            self.recording.sends[1],
        ]
        .map(|bus| pcm.map(|sample| (sample * gain * bus).round() as i32));
        if first {
            voice.rendered();
        }
        Some(buses)
    }
}
impl Drop for WaveStream {
    fn drop(&mut self) {
        let state = self.state.get_mut().expect("recorded effect lock poisoned");
        if (!state.started || state.voice.is_some())
            && let Some(last) = state.last
        {
            self.synth.release(last, 0);
        }
    }
}

#[cfg(test)]
mod tests;
