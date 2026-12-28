use super::Voice;
use anyhow::Result;

impl Voice {
    /// Infer disposable playback metadata from the actual audio bytes.
    pub fn from_wave(path: &str, sample_rate: Option<u32>, bytes: &[u8]) -> Result<Voice> {
        let spec = crate::flac::Reader::from_bytes(bytes)?.format();
        Self::from_format(path, sample_rate, spec)
    }

    pub(crate) fn from_format(
        path: &str,
        sample_rate: Option<u32>,
        spec: crate::flac::Format,
    ) -> Result<Voice> {
        let voice = Voice {
            path: path.into(),
            frames: spec.frames,
            sample_rate: sample_rate.unwrap_or(spec.sample_rate),
            source_sample_rate: spec.sample_rate,
            channels: spec.channels,
        };
        voice.validate()?;
        Ok(voice)
    }
}
