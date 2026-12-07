//! Convert instrument and group gains using cooked volume tables.
use anyhow::{Result, ensure};

pub const CENTER_PAN: u8 = 64;

#[symphonia_script::asset(PartialEq, omit_none)]
pub struct Spatial {
    pub pan_scale: f32,
    #[serde(with = "crate::package::array")]
    pub left_delay: [u8; 128],
}

#[symphonia_script::asset(PartialEq, omit_none)]
pub struct Tables {
    #[serde(with = "crate::package::array")]
    pub volume: [f32; 129],
    #[serde(with = "crate::package::array")]
    pub alternate_volume: [f32; 129],
    pub pan: [f32; 4],
    pub volume_16_scale: f32,
    pub controller_14_scale: f32,
    pub pan_16_scale: f32,
    pub spatial: Option<Spatial>,
}

pub struct Parameters {
    pub volume: u32,
    pub controller: u16,
    /// Stereo pan in 16.16 units, retaining authored ramp fractions.
    pub pan: u32,
    /// Sends taken before MIDI volume and group gain.
    pub pre: [u16; 2],
    pub post: [u16; 2],
    pub scale: f32,
    pub group_volume: f32,
    pub aux_a: u8,
    pub alternate: bool,
    pub interaural_delay: bool,
}

impl Parameters {
    pub(crate) fn stereo(volume: u32, controller: u16, pan: u32, post: [u16; 2]) -> Self {
        Self {
            volume,
            controller,
            pan,
            post,
            pre: [0; 2],
            scale: 1.,
            group_volume: 1.,
            aux_a: 127,
            alternate: false,
            interaural_delay: false,
        }
    }
}

impl Tables {
    pub fn validate(&self) -> Result<()> {
        ensure!(
            self.volume
                .iter()
                .chain(&self.alternate_volume)
                .chain(&self.pan)
                .copied()
                .all(crate::volume::normalized),
            "invalid audio lookup table"
        );
        ensure!(
            [
                self.volume_16_scale,
                self.controller_14_scale,
                self.pan_16_scale
            ]
            .into_iter()
            .all(|v| v > 0.0 && v <= 1.0),
            "invalid audio normalization"
        );
        if let Some(spatial) = &self.spatial {
            ensure!(
                crate::volume::normalized(spatial.pan_scale)
                    && spatial.left_delay.iter().all(|&delay| delay <= 32),
                "invalid spatial audio table"
            );
        }
        Ok(())
    }

    pub fn gains(&self, volume: u32, controller: u16, pan: u8, post: [u16; 2]) -> [[u16; 2]; 3] {
        self.gains_for(Parameters::stereo(
            volume,
            controller,
            u32::from(pan) << 16,
            post,
        ))
    }

    pub fn gains_for(&self, p: Parameters) -> [[u16; 2]; 3] {
        let volume = self.volume_16_scale * p.volume as f32 * p.scale;
        let send =
            |level: f32, gain: u16| self.controller_14_scale * (level * f32::from(gain.min(16383)));
        let direct = send(volume * p.group_volume, p.controller);
        let post = |bus: usize| send(direct, p.post[bus]);
        let pre = |bus: usize| send(volume, p.pre[bus]);
        // The extra auxiliary A gain is applied after the controller, preserving rounding.
        let buses = [
            direct,
            (1.0_f32 / 127.) * (f32::from(p.aux_a) * post(0)) + pre(0),
            post(1) + pre(1),
        ];
        let mut pan = self.pan_16_scale * p.pan.min(127 << 16).saturating_sub(65536) as f32;
        if p.interaural_delay {
            pan = 1.0 + self.spatial().pan_scale * (pan - 1.0);
        }
        let sides = [2. - pan, pan].map(|v| interpolate(&self.pan, v));
        let curve = if p.alternate {
            &self.alternate_volume
        } else {
            &self.volume
        };
        buses.map(|v| {
            let weight = interpolate(curve, 127.0 * v);
            sides.map(|pan| (32767.0 * (weight * pan)) as u16)
        })
    }

    pub(crate) fn spatial(&self) -> &Spatial {
        self.spatial.as_ref().expect("validated spatial audio")
    }
}

/// A voice's post-envelope history, shared by its direct and auxiliary buses.
pub(crate) struct StereoDelay {
    history: [i16; 33],
    cursor: usize,
    pub shift: [u8; 2],
}
impl Default for StereoDelay {
    fn default() -> Self {
        Self {
            history: [0; 33],
            cursor: 0,
            shift: [16; 2],
        }
    }
}
impl StereoDelay {
    pub fn has_pending(&self) -> bool {
        self.history.iter().any(|sample| *sample != 0)
    }

    pub fn next(&mut self, sample: i16) -> [i16; 2] {
        self.history[self.cursor] = sample;
        let output = self
            .shift
            .map(|shift| self.history[(self.cursor + 33 - usize::from(shift)) % 33]);
        self.cursor = (self.cursor + 1) % 33;
        output
    }
}

fn interpolate(table: &[f32], value: f32) -> f32 {
    let value = value.clamp(0.0, (table.len() - 2) as f32);
    let index = value as usize;
    let fraction = value - index as f32;
    (1.0 - fraction) * table[index] + fraction * table[index + 1]
}

/// The linear ADSR gain is separate from the nonlinear volume lookup.
pub fn apply(sample: i16, envelope: u16, gain: u16) -> i16 {
    let enveloped = (i64::from(sample) * i64::from(envelope)) >> 15;
    ((enveloped * i64::from(gain)) >> 15).clamp(i64::from(i16::MIN), i64::from(i16::MAX)) as i16
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn spatial_delay_keeps_independent_ear_offsets_across_history_wraps() {
        let mut delay = StereoDelay {
            shift: [0, 32],
            ..Default::default()
        };
        for frame in 0..100 {
            let sample = if frame % 33 == 0 { -16384 } else { 0 };
            assert_eq!(
                delay.next(sample),
                [sample, if frame % 33 == 32 { -16384 } else { 0 }]
            );
        }
        let mut delay = StereoDelay::default();
        for frame in 0..34 {
            assert_eq!(
                delay.next(if frame == 0 { 100 } else { 0 }),
                [if frame == 16 { 100 } else { 0 }; 2]
            );
        }
    }
    #[test]
    fn signed_pcm_rounds_down_at_each_gain_stage() {
        assert_eq!(apply(-1, 32767, 32767), -1);
        assert_eq!(apply(1, 32767, 32767), 0);
        assert_eq!(apply(16384, 16384, 16384), 4096);
    }
}
