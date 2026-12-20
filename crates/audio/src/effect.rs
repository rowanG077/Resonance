//! Named effects are either editable synthesis programs or ordinary recordings.
//! Both kinds use the caller's cue controls, shared voice budget and effects studio.
use crate::{
    BLOCK_FRAMES, CONTROL_FRAMES, CONTROLS_PER_BLOCK, SOURCE_RATE,
    flac::Format,
    package::{Loaded, SampleCache},
    recording::Page,
    sequence::{
        BusFrame, LiveControls,
        shared::{Reservation, Synthesizer},
    },
};
use anyhow::{Context, Result, ensure};
use std::sync::Arc;
use symphonia_script::asset;

pub mod recipe;
pub use recipe::Recipe;
pub const MAX_FLAC_BYTES: usize = 65 * 1024 * 1024;
const MAX_SAMPLES: usize = 16_000_000;

/// One admitted sound. The content library supplies the supported speech source
/// type so the synthesizer stays independent of media lookup and language policy.
#[asset(kind, strict, omit_none)]
pub enum Definition<Speech> {
    Synthesized(Recipe),
    Effect(Wave),
    Silence(Silence),
    Voice {
        source: Speech,
        sample_rate: Option<u32>,
    },
}

#[asset(strict)]
pub struct Silence {
    pub frames: u32,
    pub sample_rate: u32,
}

impl Silence {
    fn prepare(self, reverbs: [[f32; 5]; 2]) -> Result<Recording> {
        ensure!(
            (1..=8_000_000).contains(&self.frames) && (8000..=192000).contains(&self.sample_rate),
            "invalid silent effect clock"
        );
        let format = Format {
            sample_rate: self.sample_rate,
            channels: 2,
            frames: self.frames,
        };
        Wave::new(String::new()).bind(reverbs, |_, _| Ok(Page::resident(format, Vec::new())))
    }
}

#[asset(strict, Copy, PartialEq, Eq)]
pub struct Loop {
    pub start_frame: u32,
    pub end_frame: u32,
}

/// Try these recordings in order before falling back to the wave's own audio.
#[asset(strict)]
pub struct Alternative {
    pub chance_percent: u8,
    #[asset_schema(as = "crate::package::RecordingReference")]
    pub audio: String,
}

#[asset(strict, omit_none, sparse(alternatives, start_centered, sends))]
pub struct Wave {
    #[serde(rename = "file")]
    #[asset_schema(as = "crate::package::RecordingReference")]
    pub audio: String,
    pub alternatives: Vec<Alternative>,
    #[serde(default, rename = "loop", skip_serializing_if = "Option::is_none")]
    pub repeat: Option<Loop>,
    #[initial(1.)]
    pub gain: f32,
    pub start_centered: bool,
    pub sends: [f32; 2],
    #[initial(5)]
    pub release_ms: u32,
    pub reverbs: Option<crate::reverb::Presets>,
}
impl<Speech> Definition<Speech> {
    pub fn is_effect(&self) -> bool {
        !matches!(self, Self::Voice { .. })
    }
    pub fn voice(&self) -> Option<(&Speech, Option<u32>)> {
        match self {
            Self::Voice {
                source,
                sample_rate,
            } => Some((source, *sample_rate)),
            _ => None,
        }
    }

    pub fn reverbs(&self) -> Option<[[f32; 5]; 2]> {
        match self {
            Self::Synthesized(program) => program.reverbs.map(Into::into),
            Self::Effect(wave) => wave.reverbs.map(Into::into),
            Self::Silence(_) | Self::Voice { .. } => None,
        }
    }

    pub fn prepare_in(
        self,
        environment: Option<[[f32; 5]; 2]>,
        read: &mut impl FnMut(&str, usize) -> Result<Arc<[u8]>>,
        cache: &mut SampleCache,
    ) -> Result<Prepared> {
        ensure!(
            self.is_effect(),
            "expected an effect, found a recorded voice"
        );
        let inline = self.reverbs();
        ensure!(
            inline.is_none() || environment.is_none(),
            "shared effects inherit their playback environment; remove inline reverbs"
        );
        let reverbs = inline
            .or(environment)
            .context("effect requires a playback environment")?;
        Ok(match self {
            Self::Synthesized(program) => program.prepare(reverbs, read, cache)?.into(),
            Self::Effect(wave) => Prepared::Wave(Arc::new(wave.prepare(reverbs, read)?)),
            Self::Silence(clock) => Prepared::Wave(Arc::new(clock.prepare(reverbs)?)),
            Self::Voice { .. } => unreachable!(),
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

pub struct Recording {
    audio: Page,
    alternatives: Vec<(u8, Page)>,
    repeat: Option<std::ops::Range<u32>>,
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
            gain: 1.,
            start_centered: false,
            sends: [0.; 2],
            release_ms: 5,
            reverbs: None,
        }
    }

    fn prepare(
        self,
        reverbs: [[f32; 5]; 2],
        read: &mut impl FnMut(&str, usize) -> Result<Arc<[u8]>>,
    ) -> Result<Recording> {
        ensure!(
            (0.0..=4.0).contains(&self.gain)
                && self.sends.into_iter().all(crate::volume::normalized)
                && self.release_ms <= 5000,
            "invalid recorded effect gain, sends or release"
        );
        let repeat = self.repeat;
        self.bind(reverbs, |path, remaining| {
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
            let pcm = reader.decode(remaining)?;
            if let Some(repeat) = repeat {
                ensure!(
                    repeat.start_frame < repeat.end_frame && repeat.end_frame <= spec.frames,
                    "effect loop exceeds the current FLAC frame count"
                );
            }
            Ok(Page::resident(spec, pcm))
        })
    }

    /// The same mix parameters and frame clock apply to a silent placeholder
    /// and a resident recording. Only their sample providers differ.
    fn bind(
        self,
        reverbs: [[f32; 5]; 2],
        mut read: impl FnMut(&str, usize) -> Result<Page>,
    ) -> Result<Recording> {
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
            let audio = read(path, remaining)?;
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
            repeat: self.repeat.map(|r| r.start_frame..r.end_frame),
            gain: self.gain,
            start_centered: self.start_centered,
            sends: self.sends,
            release_frames: (u64::from(self.release_ms) * u64::from(SOURCE_RATE)).div_ceil(1000),
            reverbs,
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
                position: 0,
                alternative: None,
                controls: Default::default(),
                voice: None,
                started: false,
                released: None,
                frame: None,
                last: None,
            })),
        })
    }
    pub fn set_shared_controls(
        &mut self,
        controls: [LiveControls; CONTROLS_PER_BLOCK],
    ) -> Result<()> {
        let stream = match self {
            Self::Synthesized(stream) => return stream.set_shared_controls(controls),
            Self::Wave(stream) => stream,
        };
        crate::sequence::stream::validate_controls(controls)?;
        stream.controls = controls;
        if stream.synth.frame().is_multiple_of(BLOCK_FRAMES as u64) {
            let priority = controls[0].priority.unwrap_or(0);
            if !stream.started {
                stream.started = true;
                stream.voice = stream.synth.effect_voice(priority);
                if let Some(voice) = &stream.voice {
                    let takes = &stream.recording.alternatives;
                    stream.alternative = takes.iter().position(|(chance, _)| voice.chance(*chance));
                }
            } else if let Some(voice) = &stream.voice {
                voice.priority(priority);
            }
        }
        Ok(())
    }
    #[cfg(any(test, feature = "test-support"))]
    pub fn shared_frame(&mut self) -> Option<BusFrame> {
        match self {
            Self::Synthesized(stream) => stream.shared_frame(),
            Self::Wave(stream) => stream.frame(),
        }
    }
    /// Scores are already in the transport block. Resident recordings react
    /// to live controls at the exact sample where they change.
    pub fn mix(&mut self, buses: &mut BusFrame) -> bool {
        let frame = match self {
            Self::Synthesized(stream) => return stream.playing(),
            Self::Wave(stream) => stream.frame(),
        };
        let Some(frame) = frame else {
            return false;
        };
        crate::sequence::add_frame(buses, frame);
        true
    }
    pub fn started(&self) -> bool {
        match self {
            Self::Synthesized(stream) => stream.started(),
            Self::Wave(stream) => stream.started,
        }
    }
    pub fn shared_control_boundary(&self) -> bool {
        match self {
            Self::Synthesized(stream) => stream.shared_control_boundary(),
            Self::Wave(stream) => {
                stream.started
                    && stream
                        .frame
                        .is_some_and(|frame| frame.is_multiple_of(BLOCK_FRAMES as u64))
            }
        }
    }
    pub fn submitted_until(&self) -> u64 {
        match self {
            Self::Synthesized(stream) => stream.submitted_until(),
            Self::Wave(stream) => stream.frame.map_or(0, |frame| frame + 1),
        }
    }
}

pub struct WaveStream {
    recording: Arc<Recording>,
    synth: Synthesizer,
    // Only the owning mixer advances this cursor. The synthesizer owns
    // the shared frame clock and reservations across all cues.
    position: u64,
    alternative: Option<usize>,
    controls: [LiveControls; CONTROLS_PER_BLOCK],
    voice: Option<Reservation>,
    started: bool,
    released: Option<u64>,
    frame: Option<u64>,
    last: Option<BusFrame>,
}
impl WaveStream {
    fn frame(&mut self) -> Option<BusFrame> {
        let clock = self.synth.frame().saturating_sub(1);
        if self.frame != Some(clock) {
            self.frame = Some(clock);
            self.last = self.render(clock);
            if self.last.is_none() {
                self.voice = None;
            }
        }
        self.last
    }

    fn render(&mut self, clock: u64) -> Option<BusFrame> {
        let recording = &self.recording;
        if !self.started {
            return Some([[0; 2]; 3]);
        }
        // Once admitted, the lease is the only liveness flag. Returning None
        // drops it after the final sample, release, or voice replacement.
        let voice = self.voice.as_ref()?;
        if !voice.active() {
            if let Some(last) = self.last {
                self.synth.release(last, 0);
            }
            return None;
        }
        let controls = self.controls[(clock % BLOCK_FRAMES as u64) as usize / CONTROL_FRAMES];
        if controls.release && self.released.is_none() {
            self.released = Some(0);
        }
        let fade = if let Some(released) = self.released {
            if released >= recording.release_frames {
                return None;
            }
            self.released = Some(released + 1);
            1. - released as f32 / recording.release_frames as f32
        } else {
            1.
        };
        let audio = self
            .alternative
            .map_or(&recording.audio, |i| &recording.alternatives[i].1);
        let first = self.position == 0;
        let mut pcm = audio.frame(
            &mut self.position,
            crate::SOURCE_RATE,
            recording.repeat.clone(),
        )?;
        let pan = controls.pan.unwrap_or(64);
        let pan = if pan <= 64 {
            f32::from(pan) / 128.
        } else {
            0.5 + f32::from(pan - 64) / 126.
        };
        let gains = if audio.format.channels == 2 {
            [1. - pan, pan].map(|p| {
                if p >= 0.5 {
                    1.
                } else {
                    (p * std::f32::consts::PI).sin()
                }
            })
        } else {
            let angle = pan * std::f32::consts::FRAC_PI_2;
            [angle.cos(), angle.sin()]
        };
        pcm = std::array::from_fn(|channel| pcm[channel] * gains[channel]);
        if controls.mono {
            pcm = [(pcm[0] + pcm[1]) * 0.5; 2];
        }
        let gain = recording.gain
            * fade
            * controls.source_volume
            * f32::from(controls.sound_velocity.unwrap_or(127))
            / 127.;
        let [a, b] = recording.sends;
        let buses = [controls.volume, a, b]
            .map(|bus| pcm.map(|sample| (sample * gain * bus).round() as i32));
        if first {
            voice.rendered();
        }
        Some(buses)
    }
}
impl Drop for WaveStream {
    fn drop(&mut self) {
        if (!self.started || self.voice.is_some())
            && let Some(last) = self.last
        {
            self.synth.release(last, 0);
        }
    }
}

#[cfg(test)]
mod tests;
