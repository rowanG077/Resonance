//! Linear and logarithmic ADSR envelopes on the native source-frame clock.
use crate::dls::{self, LOG_MAXIMUM};
use crate::volume::{Ramp, frames_from_millis};

#[cfg_attr(test, derive(PartialEq))]
#[derive(
    Clone, Copy, Debug, serde::Serialize, serde::Deserialize, symphonia_script::AssetSchema,
)]
pub struct Parameters {
    pub attack_ms: u16,
    pub decay_ms: u16,
    /// Linear gain, after the bank's twelve-bit level conversion.
    pub sustain: u16,
    pub release_ms: u16,
}

impl Default for Parameters {
    fn default() -> Self {
        Self {
            attack_ms: 0,
            decay_ms: 0,
            sustain: 32767,
            release_ms: 0,
        }
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Phase {
    Attack,
    Decay,
    Sustain,
    Release,
    Done,
}

/// Linear envelopes do not borrow a conversion table.
pub type Envelope = Generator<'static>;

/// The attack is linear for both curves. DLS decay and release traverse the
/// logarithmic table and scale their durations by the fraction traversed.
pub struct Generator<'a> {
    tables: Option<&'a dls::Tables>,
    parameters: dls::Parameters,
    phase: Phase,
    ramp: Ramp,
    gain: i32,
}

fn scaled_duration(frames: u64, distance: i32) -> u64 {
    (u128::from(frames) * distance as u128).div_ceil(LOG_MAXIMUM as u128) as u64
}

impl<'a> Generator<'a> {
    pub fn new(parameters: Parameters) -> Self {
        let frames = |ms: u16| {
            frames_from_millis(u64::from(ms)).expect("u16 duration fits the source clock")
        };
        Self::start(
            dls::Parameters {
                attack_frames: frames(parameters.attack_ms),
                decay_frames: frames(parameters.decay_ms),
                sustain: parameters.sustain.min(32767),
                release_frames: frames(parameters.release_ms),
            },
            None,
        )
    }

    pub(crate) fn logarithmic(
        parameters: dls::Parameters,
        tables: &'a dls::Tables,
    ) -> anyhow::Result<Self> {
        anyhow::ensure!(parameters.sustain <= 193, "invalid DLS logarithmic sustain");
        Ok(Self::start(parameters, Some(tables)))
    }

    fn start(parameters: dls::Parameters, tables: Option<&'a dls::Tables>) -> Self {
        let peak = if tables.is_some() { 32767 << 16 } else { 32767 };
        let mut env = Self {
            parameters,
            tables,
            phase: Phase::Attack,
            ramp: Ramp::new(0, peak, parameters.attack_frames),
            gain: 0,
        };
        env.settle();
        env
    }

    pub(crate) fn restart(&mut self) {
        *self = Self::start(self.parameters, self.tables);
    }

    fn level(&self) -> i32 {
        let value = self.ramp.value();
        self.tables.map_or(value, |t| t.level(value))
    }

    fn settle(&mut self) {
        while self.ramp.finished() {
            match self.phase {
                Phase::Attack => {
                    self.gain = self.ramp.value();
                    self.phase = Phase::Decay;
                    let target = i32::from(self.parameters.sustain);
                    let duration = self.parameters.decay_frames;
                    self.ramp = if self.tables.is_some() {
                        let target = target << 16;
                        Ramp::new(
                            LOG_MAXIMUM,
                            target,
                            scaled_duration(duration, LOG_MAXIMUM - target),
                        )
                    } else {
                        Ramp::new(32767, target, duration)
                    };
                }
                Phase::Decay if self.parameters.sustain != 0 => {
                    self.phase = Phase::Sustain;
                    self.gain = self.level();
                }
                Phase::Decay | Phase::Release => {
                    self.phase = Phase::Done;
                    self.gain = 0;
                }
                Phase::Done | Phase::Sustain => break,
            }
        }
    }

    /// Start at the current gain, even during attack or between control updates.
    pub fn release(&mut self) {
        if matches!(self.phase, Phase::Release | Phase::Done) {
            return;
        }
        self.phase = Phase::Release;
        let duration = self.parameters.release_frames;
        self.ramp = if let Some(tables) = self.tables {
            let value = tables.logarithmic(self.gain);
            Ramp::new(value, 0, scaled_duration(duration, value))
        } else {
            Ramp::new(self.gain, 0, duration)
        };
        self.settle();
    }

    pub fn next_gain(&mut self) -> u16 {
        let output = if self.tables.is_some() {
            self.gain >> 16
        } else {
            self.gain
        };
        self.ramp.advance(1);
        self.gain = match self.phase {
            Phase::Attack => self.ramp.value(),
            Phase::Decay | Phase::Release => self.level(),
            Phase::Sustain | Phase::Done => self.gain,
        };
        self.settle();
        output as u16
    }

    pub fn is_done(&self) -> bool {
        self.phase == Phase::Done
    }

    #[cfg(test)]
    #[track_caller]
    pub(crate) fn expect_release(&mut self, elapsed: u64, duration: u64) {
        for _ in 0..elapsed {
            self.next_gain();
        }
        let current = if self.tables.is_some() {
            self.gain >> 16
        } else {
            self.ramp.value()
        } as u16;
        self.release();
        assert_eq!(self.next_gain(), current, "release at frame {elapsed}");
        let mut previous = current;
        for frame in 1..duration {
            let gain = self.next_gain();
            assert!(gain <= previous, "gain rose at release frame {frame}");
            previous = gain;
        }
        assert!(self.is_done());
        assert_eq!(self.next_gain(), 0);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn phases_are_monotonic_and_reach_their_native_frame_endpoints() {
        let mut env = Envelope::new(Parameters {
            attack_ms: 60,
            decay_ms: 2,
            sustain: 10000,
            release_ms: 3,
        });
        let attack = frames_from_millis(60).unwrap();
        let decay = frames_from_millis(2).unwrap();
        let mut previous = 0;
        for _ in 0..attack {
            let gain = env.next_gain();
            assert!(gain >= previous);
            previous = gain;
        }
        assert_eq!(env.ramp.value(), 32767);
        previous = 32767;
        for _ in 0..decay {
            let gain = env.next_gain();
            assert!(gain <= previous);
            previous = gain;
        }
        for _ in 0..5 {
            assert_eq!(env.next_gain(), 10000);
        }
        env.release();
        for _ in 0..frames_from_millis(3).unwrap() {
            env.next_gain();
        }
        assert!(env.is_done());
        assert_eq!(env.next_gain(), 0);
    }

    #[test]
    fn release_preserves_the_current_gain_at_any_attack_frame() {
        for elapsed in [1, 31, 33, 80] {
            let mut env = Envelope::new(Parameters {
                attack_ms: 4,
                release_ms: 2,
                ..Default::default()
            });
            env.expect_release(elapsed, frames_from_millis(2).unwrap());
        }
    }

    #[test]
    fn zero_phases_are_immediate_and_small_levels_still_finish() {
        let mut env = Envelope::new(Parameters::default());
        assert_eq!(env.next_gain(), 32767);
        env.release();
        assert!(env.is_done());
        assert_eq!(env.next_gain(), 0);
        let mut env = Envelope::new(Parameters {
            sustain: 1,
            release_ms: 100,
            ..Default::default()
        });
        env.release();
        for _ in 0..frames_from_millis(100).unwrap() {
            env.next_gain();
        }
        assert!(env.is_done());
        assert_eq!(env.next_gain(), 0);
    }
}
