//! Expanded effect playback data and ordinary FLAC sample bindings.
//! Cooked effects enter through the compact recipe reader.
use super::*;
use crate::data::{default_u8, is_default, is_u8};
use anyhow::Context;
use serde::{Deserialize, Serialize};
use std::sync::Arc;

pub const MAX_SAMPLE_BYTES: usize = 64 * 1024 * 1024 + 1024 * 1024;
#[derive(Clone, Serialize)]
#[cfg_attr(test, derive(Deserialize))]
#[serde(deny_unknown_fields)]
pub struct Program {
    #[serde(deserialize_with = "id_table")]
    pub programs: BTreeMap<u16, Vec<Command>>,
    #[serde(deserialize_with = "id_table")]
    pub samples: BTreeMap<u16, Sample>,
    pub score: Score,
    pub tables: Tables,
    /// Standalone arrangements may own their studio. Shared songs and cues
    /// inherit the selected field/battle environment instead.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub reverbs: Option<[[f32; 5]; 2]>,
}

// JSON object keys remain strings when serde buffers an internally tagged
// effect. Read the keys explicitly so the same program works both on its own
// and inside kind=synthesized, retaining duplicate and canonical-ID checks.
pub(crate) fn id_table<'de, D, V>(
    deserializer: D,
) -> std::result::Result<BTreeMap<u16, V>, D::Error>
where
    D: serde::Deserializer<'de>,
    V: Deserialize<'de>,
{
    use serde::de::{Error, MapAccess, Visitor};
    struct IdTable<V>(std::marker::PhantomData<V>);
    impl<'de, V: Deserialize<'de>> Visitor<'de> for IdTable<V> {
        type Value = BTreeMap<u16, V>;

        fn expecting(&self, formatter: &mut std::fmt::Formatter) -> std::fmt::Result {
            formatter.write_str("an object with canonical u16 IDs")
        }

        fn visit_map<A: MapAccess<'de>>(
            self,
            mut map: A,
        ) -> std::result::Result<Self::Value, A::Error> {
            let mut result = BTreeMap::new();
            while let Some((key, value)) = map.next_entry::<String, V>()? {
                let id = key.parse::<u16>().map_err(A::Error::custom)?;
                if key != id.to_string() || result.insert(id, value).is_some() {
                    return Err(A::Error::custom(format!(
                        "duplicate or noncanonical audio ID {key}"
                    )));
                }
            }
            Ok(result)
        }
    }
    deserializer.deserialize_map(IdTable(std::marker::PhantomData))
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, symphonia_script::AssetSchema)]
#[serde(deny_unknown_fields)]
pub struct Sample {
    #[serde(default, skip_serializing_if = "String::is_empty")]
    #[asset_schema(as = "crate::package::SampleReference")]
    pub path: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub silence: Option<Silence>,
    /// MIDI root note; changing it changes the instrument's tuning.
    #[serde(default = "default_u8::<60>", skip_serializing_if = "is_u8::<60>")]
    pub key: u8,
    #[serde(default, skip_serializing_if = "is_default")]
    pub loop_start: u32,
    /// Native repeated-loop PCM follows the first-pass PCM in the FLAC. Keeping
    /// these frames separately preserves the original decoder's loop history.
    #[serde(default, skip_serializing_if = "is_default")]
    pub loop_length: u32,
}

/// Mono silence includes first-pass and repeated-loop frames, just like a FLAC.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, symphonia_script::AssetSchema)]
#[serde(deny_unknown_fields)]
pub struct Silence {
    pub frames: u32,
    pub sample_rate: u16,
}

impl Program {
    /// Capture all instrument dependencies, derive format facts, and use those
    /// same bytes for decoding. This accepts edits without any stored hash gate.
    pub fn prepare_editable(
        self,
        read: &mut impl FnMut(&str, usize) -> Result<Arc<[u8]>>,
        cache: &mut SampleCache,
    ) -> Result<Loaded> {
        self.prepare_in(None, read, cache)
    }

    pub fn prepare_in(
        self,
        environment: Option<[[f32; 5]; 2]>,
        read: &mut impl FnMut(&str, usize) -> Result<Arc<[u8]>>,
        cache: &mut SampleCache,
    ) -> Result<Loaded> {
        ensure!(
            self.reverbs.is_none() || environment.is_none(),
            "shared audio programs inherit their playback environment; remove inline reverbs"
        );
        let reverbs = self
            .reverbs
            .or(environment)
            .context("audio program requires a playback environment")?;
        cache.prune();
        let mut captured = BTreeMap::<String, Arc<[u8]>>::new();
        const BUDGET_ERROR: &str = "music bank exceeds decoded frame budget";
        let mut remaining = 32_000_000usize;
        let mut samples = BTreeMap::new();
        for (id, sample) in self.samples {
            let Sample {
                path,
                silence,
                key,
                loop_start,
                loop_length,
            } = sample;
            // Silence and recordings have precisely the same first-pass/loop
            // layout. Charge every binding, including cache hits, to this bank.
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
            let decoded = if let Some(clock) = silence {
                ensure!(
                    path.is_empty() && clock.sample_rate > 0 && clock.frames > loop_length,
                    "invalid silent instrument"
                );
                ensure!(clock.frames as usize <= remaining, BUDGET_ERROR);
                bind(
                    clock.sample_rate,
                    vec![0; (clock.frames - loop_length) as usize],
                    vec![0; loop_length as usize],
                )
            } else {
                recording_path(&path)?;
                let bytes = if let Some(bytes) = captured.get(&path) {
                    bytes
                } else {
                    let bytes = read(&path, MAX_SAMPLE_BYTES)
                        .with_context(|| format!("instrument sample {path}"))?;
                    ensure!(
                        bytes.len() <= MAX_SAMPLE_BYTES,
                        "instrument sample exceeds read budget"
                    );
                    captured.entry(path.clone()).or_insert(bytes)
                };
                // The weak input keeps its allocation address unique while
                // cached. Never compare the contents of captured files.
                let identity = (bytes.as_ptr() as usize, key, loop_start, loop_length);
                if let Some(cached) = cache
                    .0
                    .get(&identity)
                    .and_then(|(_, sample)| sample.upgrade())
                {
                    cached
                } else {
                    let reader = crate::flac::Reader::from_bytes(bytes)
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
                    let decoded = bind(rate, pcm, loop_pcm);
                    cache
                        .0
                        .insert(identity, (Arc::downgrade(bytes), Arc::downgrade(&decoded)));
                    decoded
                }
            };
            remaining = remaining
                .checked_sub(decoded.pcm.len() + decoded.loop_pcm.len())
                .context(BUDGET_ERROR)?;
            samples.insert(id, decoded);
        }
        Loaded::new(
            Resources {
                programs: self.programs,
                samples,
            },
            self.score,
            self.tables,
            reverbs,
        )
    }
}
