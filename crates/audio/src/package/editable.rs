//! Authored instrument bindings, sample decoding and PCM sharing.
use super::*;
use anyhow::Context;
use std::sync::Arc;

pub const MAX_SAMPLE_BYTES: usize = 64 * 1024 * 1024 + 1024 * 1024;
#[symphonia_script::asset(strict, sparse, PartialEq, Eq)]
pub struct Sample {
    #[asset_schema(as = "crate::package::SampleReference")]
    pub path: String,
    pub silence: Option<Silence>,
    /// MIDI root note; changing it changes the instrument's tuning.
    #[initial(60)]
    pub key: u8,
    pub loop_start: u32,
    /// Native repeated-loop PCM follows the first-pass PCM in the FLAC. Keeping
    /// these frames separately preserves the original decoder's loop history.
    pub loop_length: u32,
}

/// Mono silence includes first-pass and repeated-loop frames, just like a FLAC.
#[symphonia_script::asset(strict, PartialEq, Eq)]
pub struct Silence {
    pub frames: u32,
    pub sample_rate: u16,
}

impl SampleCache {
    /// Capture each source once. Charge every binding, including cache hits,
    /// against the decoded budget of this bank.
    pub(crate) fn load(
        &mut self,
        bindings: BTreeMap<u16, Sample>,
        read: &mut impl FnMut(&str, usize) -> Result<Arc<[u8]>>,
    ) -> Result<BTreeMap<u16, Arc<super::Sample>>> {
        self.prune();
        let mut captured = BTreeMap::<String, Arc<[u8]>>::new();
        let mut remaining = 32_000_000usize;
        let mut samples = BTreeMap::new();
        let mut capture = |path: &str| -> Result<Arc<[u8]>> {
            recording_path(path)?;
            if let Some(bytes) = captured.get(path) {
                return Ok(bytes.clone());
            }
            let bytes = read(path, MAX_SAMPLE_BYTES)
                .with_context(|| format!("instrument sample {path}"))?;
            ensure!(
                bytes.len() <= MAX_SAMPLE_BYTES,
                "instrument sample exceeds read budget"
            );
            captured.insert(path.into(), bytes.clone());
            Ok(bytes)
        };

        for (id, binding) in bindings {
            let sample = binding.decode(&mut capture, remaining, self)?;
            remaining = remaining
                .checked_sub(sample.pcm.len() + sample.loop_pcm.len())
                .context(BUDGET_ERROR)?;
            samples.insert(id, sample);
        }
        Ok(samples)
    }
}

const BUDGET_ERROR: &str = "music bank exceeds decoded frame budget";

impl Sample {
    fn decode(
        self,
        capture: impl FnOnce(&str) -> Result<Arc<[u8]>>,
        remaining: usize,
        cache: &mut SampleCache,
    ) -> Result<Arc<super::Sample>> {
        let Self {
            path,
            silence,
            key,
            loop_start,
            loop_length,
        } = self;
        // A silence clock and a decoded recording own the same two PCM regions.
        let bind = |rate, pcm, loop_pcm| {
            Arc::new(super::Sample {
                key,
                rate,
                loop_start,
                loop_length,
                pcm,
                loop_pcm,
            })
        };
        if let Some(clock) = silence {
            ensure!(
                path.is_empty() && clock.sample_rate > 0 && clock.frames > loop_length,
                "invalid silent instrument"
            );
            ensure!(clock.frames as usize <= remaining, BUDGET_ERROR);
            return Ok(bind(
                clock.sample_rate,
                vec![0; (clock.frames - loop_length) as usize],
                vec![0; loop_length as usize],
            ));
        }

        // The weak input keeps its allocation address unique while cached.
        // Never compare the contents of captured files.
        let bytes = capture(&path)?;
        let identity = (bytes.as_ptr() as usize, key, loop_start, loop_length);
        if let Some((_, entry)) = cache.0.get(&identity)
            && let Some(sample) = entry.upgrade()
        {
            return Ok(sample);
        }
        let reader = crate::flac::Reader::from_bytes(&bytes)
            .with_context(|| format!("decode instrument {path}"))?;
        let spec = reader.format();
        ensure!(spec.frames as usize <= remaining, BUDGET_ERROR);
        ensure!(
            spec.channels == 1,
            "instrument {path} requires mono PCM16 FLAC"
        );
        let first = spec
            .frames
            .checked_sub(loop_length)
            .with_context(|| format!("loop waveform exceeds instrument {path}"))?;
        let rate = spec
            .sample_rate
            .try_into()
            .context("unsupported instrument sample rate")?;
        let mut pcm = reader.decode(remaining)?;
        let loop_pcm = pcm.split_off(first as usize);
        let sample = bind(rate, pcm, loop_pcm);
        cache
            .0
            .insert(identity, (Arc::downgrade(&bytes), Arc::downgrade(&sample)));
        Ok(sample)
    }
}
