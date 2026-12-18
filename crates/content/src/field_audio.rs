//! Cooked music, cue, and spoken-line references for a field route.
pub mod document;
pub mod mix;
pub mod reverb;
pub mod speech;
mod wave;
use anyhow::{Result, ensure};
use serde::Serialize;

/// Native movement sounds, selected outside scenario bytecode. Keep these in
/// prepared field/world banks, including libraries imported before footsteps.
pub const FOOTSTEP_EFFECTS: [u32; 14] = [11, 12, 13, 14, 15, 16, 17, 18, 19, 20, 21, 22, 23, 27];

pub use symphonia_constants::ServiceCue;

#[derive(Debug, Clone, Serialize)]
pub struct Voice {
    pub path: String,
    pub frames: u32,
    /// Playback clock selected by the caller, without resampling shared PCM.
    pub sample_rate: u32,
    /// Native sample rate stored in the shared FLAC header.
    pub source_sample_rate: u32,
    pub channels: u16,
}
impl Voice {
    pub fn validate(&self) -> Result<()> {
        crate::validate_asset_path(&self.path)?;
        ensure!(
            (1..=2).contains(&self.channels)
                && (8000..=96000).contains(&self.sample_rate)
                && (8000..=96000).contains(&self.source_sample_rate)
                && (1..=32_000_000).contains(&self.frames),
            "invalid voice format or length"
        );
        Ok(())
    }
}
fn validate_voice_gains(gains: &[f32]) -> Result<[f32; 128]> {
    ensure!(
        gains.len() == 128
            && gains[0] == 0.
            && gains[127] == 1.
            && gains
                .iter()
                .all(|v| v.is_finite() && (0.0..=1.0).contains(v))
            && gains.windows(2).all(|v| v[0] <= v[1]),
        "invalid dialogue volume curve"
    );
    Ok(gains.try_into().unwrap())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reverb_parameters_reject_nonfinite_and_out_of_range_units() {
        let presets = [
            [0.8, 0.7, 3.6, 0.6, 1. / 32000.],
            [0.7, 0.7, 2.5, 0.6, 0.05],
        ];
        for preset in presets {
            assert_eq!(
                <[f32; 5]>::from(reverb::Parameters::from(preset).validate().unwrap()),
                preset
            );
        }
        for (index, invalid) in [(0, f32::NAN), (4, 0.11), (2, 0.)] {
            let mut preset = presets[0];
            preset[index] = invalid;
            assert!(reverb::Parameters::from(preset).validate().is_err());
        }
    }
}
