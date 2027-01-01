//! Stereo reverb with authored predelay and retained filter tails.
use anyhow::{Result, ensure};
use std::collections::VecDeque;

mod parameters;
pub use parameters::{Buses, Parameters, Presets};

// Leave time for any queued input, including a delay from a previous preset.
const MAX_PREDELAY_SECONDS: f32 = 0.1;
const TAIL_FADE_FRAMES: u32 = crate::SOURCE_RATE / 10;
const COMB_DELAYS: [usize; 2] = [1789, 1999];
// Auxiliary processing returns two synthesis blocks after the direct bus.
const AUXILIARY_RETURN_FRAMES: usize = 2 * crate::BLOCK_FRAMES;

/// Parameters: coloration, mix, decay seconds, damping, pre-delay seconds.
pub fn validate_parameters(parameters: [f32; 5]) -> Result<()> {
    ensure!(valid(parameters), "invalid standard-reverb parameter");
    Ok(())
}

fn valid([coloration, mix, decay, damping, predelay]: [f32; 5]) -> bool {
    [coloration, mix, damping]
        .into_iter()
        .all(crate::volume::normalized)
        && (0.01..=10.).contains(&decay)
        && (0.0..=MAX_PREDELAY_SECONDS).contains(&predelay)
}

type Stereo = [f32; 2];

// The two channels have identical delay lengths and advance together. The
// previous tap participates in feedback before the next tap is read.
struct Delay {
    ring: VecDeque<Stereo>,
    last: Stereo,
}
impl Delay {
    fn new(frames: usize) -> Self {
        Self {
            ring: vec![[0.; 2]; frames].into(),
            last: [0.; 2],
        }
    }

    fn feedback(&mut self, input: Stereo, gain: f32) -> Stereo {
        let value = std::array::from_fn(|i| gain.mul_add(self.last[i], input[i]));
        self.last = self.ring.pop_front().unwrap();
        self.ring.push_back(value);
        value
    }

    fn all_pass(&mut self, input: Stereo, gain: f32) -> Stereo {
        let old = self.last;
        let value = self.feedback(input, gain);
        // At unity feedback this filter is exactly a sign inversion. Avoid
        // cancellation between large retained values when rendering tiny input.
        if gain == 1. {
            input.map(|v| -v)
        } else {
            std::array::from_fn(|i| (-gain).mul_add(value[i], old[i]))
        }
    }
}

pub struct StandardReverb {
    comb: [Delay; 2],
    all_pass: [Delay; 2],
    low_pass: Stereo,
    pending: VecDeque<Stereo>,
    pre_delay: usize,
    coefficients: [f32; 2],
    parameters: Parameters,
    damping: f32,
    wet: f32,
    dry: f32,
    tail_frames: u32,
    remaining: u32,
}

/// One shared dry/auxiliary studio. Sources submit unclipped buses so their
/// effect tails survive source replacement and overlap before final clipping.
pub struct Studio {
    effects: [StandardReverb; 2],
    returns: VecDeque<[i64; 2]>,
    return_tail: usize,
}
impl Studio {
    pub fn new(parameters: [[f32; 5]; 2]) -> Result<Self> {
        Ok(Self {
            effects: [
                StandardReverb::new(parameters[0])?,
                StandardReverb::new(parameters[1])?,
            ],
            returns: vec![[0; 2]; AUXILIARY_RETURN_FRAMES].into(),
            return_tail: 0,
        })
    }
    pub fn music_reverb(&self) -> [f32; 5] {
        self.effects[0].parameters.into()
    }

    /// No effect has a remaining audible tail. Dry input is never retained.
    pub fn is_silent(&self) -> bool {
        self.return_tail == 0 && self.effects.iter().all(|effect| effect.remaining == 0)
    }

    /// Apply a preset without interrupting the existing effect tail.
    pub fn set_music_reverb(&mut self, parameters: [f32; 5]) -> Result<()> {
        if self.music_reverb() != parameters {
            validate_parameters(parameters)?;
            self.effects[0].configure(parameters);
        }
        Ok(())
    }

    /// Field ambience selects the sound bus preset independently of music.
    pub fn set_sound_preset(&mut self, preset: u8) -> Result<()> {
        let parameters = match preset {
            2 => [0.9, 0.6, 3.6, 0.6, 0.06],
            3 => [0.3, 0.6, 4.0, 0.4, 0.08],
            _ => [1.0, 0.5, 1.0, 0.8, 0.01],
        };
        if self.effects[1].parameters != parameters.into() {
            self.effects[1] = StandardReverb::new(parameters)?;
        }
        Ok(())
    }

    pub fn process(&mut self, buses: [[i32; 2]; 3]) -> [i32; 2] {
        let returned = self.returns.pop_front().unwrap();
        let a = self.effects[0].process(buses[1]);
        let b = self.effects[1].process(buses[2]);
        let next = std::array::from_fn(|i| i64::from(a[i]) + i64::from(b[i]));
        // Track the last nonzero return without scanning the delay line each frame.
        self.return_tail = if next == [0; 2] {
            self.return_tail.saturating_sub(1)
        } else {
            AUXILIARY_RETURN_FRAMES
        };
        self.returns.push_back(next);
        std::array::from_fn(|channel| {
            (i64::from(buses[0][channel]) + returned[channel])
                .clamp(i64::from(i32::MIN), i64::from(i32::MAX)) as i32
        })
    }
}

impl StandardReverb {
    /// Parameters: coloration, mix, decay seconds, damping, pre-delay seconds.
    pub fn new(parameters: [f32; 5]) -> Result<Self> {
        validate_parameters(parameters)?;
        let mut effect = Self {
            comb: COMB_DELAYS.map(Delay::new),
            all_pass: [433, 149].map(Delay::new),
            low_pass: [0.; 2],
            pending: VecDeque::new(),
            pre_delay: 0,
            coefficients: [0.; 2],
            parameters: parameters.into(),
            damping: 0.,
            wet: 0.,
            dry: 0.,
            tail_frames: 0,
            remaining: 0,
        };
        effect.configure(parameters);
        Ok(effect)
    }

    fn configure(&mut self, parameters: [f32; 5]) {
        self.parameters = parameters.into();
        let [_, mix, time, damping, pre_delay] = parameters;
        // Queued input keeps its arrival frame. Only new input uses this delay.
        self.pre_delay = (crate::SOURCE_RATE as f32 * pre_delay) as usize;
        self.coefficients = COMB_DELAYS
            .map(|delay| 10.0f32.powf(-3. * delay as f32 / (crate::SOURCE_RATE as f32 * time)));
        self.damping = 1.0 - (0.05 + 0.8 * damping.max(0.05));
        self.wet = mix * 0.6;
        self.dry = 0.6 - self.wet;
        // New input gets two decay periods, queued-input allowance and a final fade.
        // An existing tail keeps its deadline when the preset changes.
        self.tail_frames = ((2. * time + MAX_PREDELAY_SECONDS) * crate::SOURCE_RATE as f32).ceil()
            as u32
            + TAIL_FADE_FRAMES;
        if self.wet == 0. {
            self.clear();
        } else if self.pending.len() <= self.pre_delay {
            self.pending
                .reserve(self.pre_delay + 1 - self.pending.len());
        }
    }

    fn clear(&mut self) {
        for delay in self.comb.iter_mut().chain(&mut self.all_pass) {
            delay.ring.iter_mut().for_each(|v| *v = [0.; 2]);
            delay.last = [0.; 2];
        }
        self.low_pass = [0.; 2];
        self.pending.clear();
        self.remaining = 0;
    }

    pub fn process(&mut self, input: [i32; 2]) -> [i32; 2] {
        if self.wet == 0. {
            return input.map(|sample| (self.dry * sample as f32) as i32);
        }
        if input != [0; 2] {
            self.remaining = self.tail_frames;
        } else if self.remaining == 0 {
            return [0; 2];
        } else {
            self.remaining -= 1;
        }
        let fade = (self.remaining as f32 / TAIL_FADE_FRAMES as f32).min(1.);
        let wet = self.wet * fade * fade;
        let dry = input.map(|v| v as f32);
        // Index zero is due now, even when changing to a zero-delay preset.
        if self.pending.len() <= self.pre_delay {
            self.pending.resize(self.pre_delay + 1, [0.; 2]);
        }
        for (sum, sample) in self.pending[self.pre_delay].iter_mut().zip(dry) {
            *sum += sample;
        }
        let delayed = self.pending.pop_front().unwrap();
        for (comb, gain) in self.comb.iter_mut().zip(self.coefficients) {
            comb.feedback(delayed, gain);
        }
        let sum = std::array::from_fn(|i| self.comb[0].last[i] + self.comb[1].last[i]);
        let colored = self.all_pass[0].all_pass(sum, self.parameters.coloration);
        self.low_pass =
            std::array::from_fn(|i| self.damping.mul_add(self.low_pass[i], colored[i] * 0.3));
        let filtered = self.all_pass[1].all_pass(self.low_pass, self.parameters.coloration);
        let next = std::array::from_fn(|i| wet.mul_add(filtered[i], self.dry * dry[i]) as i32);
        if self.remaining == 0 {
            self.clear();
        }
        next
    }
}

/// Mix stereo voice buses and finish the same bounded, faded tail as live playback.
/// Trim trailing silence without shortening the supplied input.
pub fn mix_studio<S: Copy + Into<i32>>(
    buses: &[Vec<S>; 3],
    parameters: [[f32; 5]; 2],
) -> Result<Vec<i16>> {
    let length = buses[0].len();
    ensure!(
        length.is_multiple_of(2) && buses.iter().all(|bus| bus.len() == length),
        "studio buses must have matching stereo lengths"
    );
    let mut studio = Studio::new(parameters)?;
    let mut output = Vec::with_capacity(length);

    for frame in 0..length / 2 {
        let input = buses
            .each_ref()
            .map(|bus| std::array::from_fn(|channel| bus[frame * 2 + channel].into()));
        output.extend(crate::sequence::pcm16(studio.process(input)));
    }
    while !studio.is_silent() {
        output.extend(crate::sequence::pcm16(studio.process([[0; 2]; 3])));
    }
    let audible = output
        .as_chunks::<2>()
        .0
        .iter()
        .rposition(|frame| *frame != [0, 0])
        .map_or(1, |at| at + 1);
    output.truncate((audible * 2).max(length));
    Ok(output)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::fixtures::{DRY, SILENCE};

    #[test]
    fn simultaneous_buses_preserve_cancellation_and_clamp_after_summing() {
        let full = [i32::MAX, i32::MIN];
        for second_aux in [full, [i32::MIN, i32::MAX]] {
            let mut studio = Studio::new(DRY).unwrap();
            // Exercise both saturating sums and cancellation after an
            // intermediate sum exceeds i32, in both stereo polarities.
            for _ in 0..=AUXILIARY_RETURN_FRAMES {
                assert_eq!(studio.process([full, full, second_aux]), full);
            }
        }
    }

    #[test]
    fn studio_delays_auxiliary_returns_without_delaying_direct_audio() {
        let mut studio = Studio::new(DRY).unwrap();
        assert_eq!(
            studio.process([[2000, -3000], [10000, -20000], [30000, 40000]]),
            [2000, -3000]
        );
        for _ in 1..AUXILIARY_RETURN_FRAMES {
            assert!(!studio.is_silent());
            assert_eq!(studio.process(SILENCE), [0; 2]);
        }
        assert!(!studio.is_silent());
        assert_eq!(studio.process(SILENCE), [24000, 12000]);
        assert!(studio.is_silent());
    }

    #[test]
    fn music_reverb_changes_preserve_filter_tails_and_the_other_effect() {
        let initial = [0.8, 0.7, 3.6, 0.6, 0.08];
        let changed = [0.7, 0.7, 2.5, 0.6, 0.05];
        let parameters = [initial, [1., 0.5, 1., 0.8, 0.01]];
        let mut studio = Studio::new(parameters).unwrap();
        let mut reference = Studio::new(parameters).unwrap();
        for i in 0..6007 {
            let buses = [[0; 2], [10000 + i % 97, -2000], [-3000, 5000 + i % 53]];
            assert_eq!(studio.process(buses), reference.process(buses));
        }
        assert!(
            studio
                .set_music_reverb([f32::NAN, 0.7, 2.5, 0.6, 0.05])
                .is_err()
        );
        assert_eq!(studio.music_reverb(), initial);
        studio.set_music_reverb(initial).unwrap();
        // Invalid and unchanged settings must leave the audible tail alone.
        let mut audible = false;
        // Drain the pre-delay too, so the later check exercises filter history.
        for _ in 0..4000 {
            let expected = reference.process(SILENCE);
            audible |= expected != [0; 2];
            assert_eq!(studio.process(SILENCE), expected);
        }
        assert!(audible);
        studio.set_music_reverb(changed).unwrap();
        assert_eq!(studio.music_reverb(), changed);
        let mut music_tail = false;
        for _ in 0..6400 {
            music_tail |= studio.effects[0].process([0; 2]) != [0; 2];
            assert_eq!(
                studio.effects[1].process([0; 2]),
                reference.effects[1].process([0; 2])
            );
        }
        assert!(music_tail, "preset change erased the filter tail");
    }

    #[test]
    fn predelay_changes_preserve_queued_audio_and_apply_to_new_input() {
        let parameters = |frames: usize| {
            [
                0.7,
                1.,
                0.05,
                0.6,
                (frames as f32 + 0.25) / crate::SOURCE_RATE as f32,
            ]
        };
        let changes = [(1, 4), (2, 16), (3, 0), (4, 8)];
        let mut changed = StandardReverb::new(parameters(8)).unwrap();
        let mut reference = StandardReverb::new(parameters(0)).unwrap();
        let mut scheduled = [[0; 2]; 32];
        let mut delay = 8;
        for frame in 0..scheduled.len() {
            if let Some(&(_, frames)) = changes.iter().find(|(at, _)| *at == frame) {
                delay = frames;
                changed.configure(parameters(delay));
            }
            let input = if frame < 5 {
                [100000 + frame as i32 * 10000, -100000]
            } else {
                [0; 2]
            };
            if input != [0; 2] {
                for (queued, sample) in scheduled[frame + delay].iter_mut().zip(input) {
                    *queued += sample;
                }
            }
            assert_eq!(changed.process(input), reference.process(scheduled[frame]));
        }
        let mut audible = false;
        for _ in 0..crate::SOURCE_RATE / 10 {
            let output = changed.process([0; 2]);
            assert_eq!(output, reference.process([0; 2]));
            audible |= output != [0; 2];
        }
        assert!(audible, "queued input never reached the wet output");
    }

    #[test]
    fn offline_tail_includes_delayed_input_and_decays() {
        let parameters = [[0.7, 1., 0.4, 0.6, 0.1]; 2];
        let buses = [vec![0i16; 2], vec![i16::MAX; 2], vec![0; 2]];
        let output = mix_studio(&buses, parameters).unwrap();
        let delay = (0.1 * crate::SOURCE_RATE as f32) as usize;
        assert!(output[..delay * 2].iter().all(|&sample| sample == 0));
        let first = output.iter().position(|&sample| sample != 0).unwrap();
        let peak = |samples: &[i16]| {
            samples
                .iter()
                .map(|sample| sample.unsigned_abs())
                .max()
                .unwrap()
        };
        assert!(peak(&output[first..first + 1000]) > peak(&output[output.len() - 1000..]));
        assert!(output.len() <= 2 * (crate::SOURCE_RATE as usize + 1));
    }

    #[test]
    fn wide_bus_tail_fades_to_silence_within_its_duration() {
        let mut studio = Studio::new([[0.99, 1., 0.01, 0.6, 0.1]; 2]).unwrap();
        studio.process([[0; 2], [i32::MAX, i32::MIN], [0; 2]]);
        let mut tail = Vec::new();
        // 20 ms of decay, 100 ms for queued input and a 100 ms fade.
        let limit =
            (0.22 * crate::SOURCE_RATE as f32).ceil() as usize + AUXILIARY_RETURN_FRAMES + 1;
        while !studio.is_silent() {
            assert!(tail.len() < limit);
            tail.push(studio.process(SILENCE));
        }
        let peak = tail
            .iter()
            .flatten()
            .map(|sample| sample.unsigned_abs())
            .max()
            .unwrap();
        assert!(peak > 0, "delayed wet input must be heard");
        assert!(
            tail[tail.len() - 32..]
                .iter()
                .flatten()
                .all(|sample| sample.unsigned_abs() < peak / 20)
        );
        for _ in 0..crate::SOURCE_RATE / 10 {
            assert_eq!(studio.process(SILENCE), [0; 2]);
        }
    }

    #[test]
    fn reverb_filter_keeps_the_unfiltered_return_and_channels_separate() {
        let mut reverb = StandardReverb::new([1.0, 0.5, 1.0, 0.8, 0.01]).unwrap();
        assert_eq!(reverb.process([10000, -10000]), [3000, -3000]);
        for _ in 0..100 {
            assert_eq!(reverb.process([0; 2]), [0; 2]);
        }
        assert!(StandardReverb::new([0.0, 0.0, f32::NAN, 0.0, 0.0]).is_err());
    }
}
