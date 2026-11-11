//! Validated playback data, current editable programs and decoded sample sharing.
use crate::{
    data::{Command, Resources, Score},
    music_voice::Tables,
    sample::Sample,
};
use anyhow::{Result, ensure};
use std::{
    collections::BTreeMap,
    path::{Component, Path},
};
use symphonia_script::schema::{AssetSchema, Graph, Shape, TypeId};

pub mod editable;

/// A sample can omit its path when it provides an inline silence clock.
pub struct RecordingReference<const SAMPLE: bool = false>;
pub type SampleReference = RecordingReference<true>;

impl<const SAMPLE: bool> AssetSchema for RecordingReference<SAMPLE> {
    fn register(graph: &mut Graph) -> TypeId {
        graph.declare::<Self>(|graph| Shape::StringReference {
            string: graph.register::<String>(),
            family: if SAMPLE {
                "media:sample"
            } else {
                "media:recording"
            }
            .into(),
        })
    }
}

#[cfg(test)]
mod tests;

pub struct Loaded {
    resources: Resources,
    score: Score,
    tables: Tables,
    reverbs: [[f32; 5]; 2],
}

impl Loaded {
    /// Validate immutable playback data once, before it reaches a mixer.
    pub fn new(
        resources: Resources,
        score: Score,
        tables: Tables,
        reverbs: [[f32; 5]; 2],
    ) -> Result<Self> {
        validate_playback(&resources, &score, &tables)?;
        for reverb in reverbs {
            crate::reverb::validate_parameters(reverb)?;
        }
        Ok(Self {
            resources,
            score,
            tables,
            reverbs,
        })
    }

    pub fn resources(&self) -> &Resources {
        &self.resources
    }
    pub fn score(&self) -> &Score {
        &self.score
    }
    pub fn tables(&self) -> &Tables {
        &self.tables
    }
    pub fn reverbs(&self) -> [[f32; 5]; 2] {
        self.reverbs
    }
}

pub(crate) fn validate_playback(
    resources: &Resources,
    score: &Score,
    tables: &Tables,
) -> Result<()> {
    tables.validate()?;
    resources.validate()?;
    score.validate(resources)?;
    let needs_delay = |command: &Command| {
        matches!(
            command,
            Command::VolumeCurve {
                interaural_delay: true,
                ..
            }
        )
    };
    ensure!(
        tables.mix.spatial.is_some() || !resources.programs.values().flatten().any(needs_delay),
        "instrument requires uncooked spatial audio tables"
    );
    Ok(())
}

type CachedSample = (std::sync::Weak<[u8]>, std::sync::Weak<Sample>);

/// Reuses decoding when programs share the same captured FLAC buffer.
#[derive(Default)]
pub struct SampleCache(BTreeMap<(usize, u8, u32, u32), CachedSample>);

impl SampleCache {
    pub fn prune(&mut self) {
        self.0
            .retain(|_, (bytes, sample)| bytes.strong_count() != 0 && sample.strong_count() != 0);
    }
}

pub(crate) fn relative_path(path: &str) -> Result<()> {
    ensure!(
        !path.is_empty()
            && !path.contains(['\\', ':', '#'])
            && Path::new(path)
                .components()
                .all(|part| matches!(part, Component::Normal(_))),
        "invalid music asset path"
    );
    Ok(())
}

/// Audio runs independently of the content library. A named take still has
/// to be safe when a standalone reader is supplied by a tool.
pub(crate) fn recording_path(path: &str) -> Result<()> {
    let Some((bank, member)) = path.split_once('#') else {
        return relative_path(path);
    };
    relative_path(bank)?;
    ensure!(
        !bank.contains('.')
            && (1..=128).contains(&member.len())
            && member
                .bytes()
                .all(|c| c.is_ascii_alphanumeric() || matches!(c, b'_' | b'-')),
        "invalid recording name {path}"
    );
    Ok(())
}

pub(crate) mod array {
    use super::{Graph, TypeId};
    use serde::{Deserialize, Deserializer, Serialize, Serializer, de::Error};
    pub struct Wire;
    impl<T: symphonia_script::schema::AssetSchema, const N: usize>
        symphonia_script::schema::Wire<[T; N]> for Wire
    {
        fn register(graph: &mut Graph) -> TypeId {
            graph.register::<[T; N]>()
        }
    }
    pub fn serialize<T: Serialize, S: Serializer, const N: usize>(
        value: &[T; N],
        serializer: S,
    ) -> Result<S::Ok, S::Error> {
        value.as_slice().serialize(serializer)
    }
    pub fn deserialize<'de, T: Deserialize<'de>, D: Deserializer<'de>, const N: usize>(
        deserializer: D,
    ) -> Result<[T; N], D::Error> {
        Vec::<T>::deserialize(deserializer)?
            .try_into()
            .map_err(|v: Vec<T>| {
                D::Error::custom(format!("expected {N} table entries, got {}", v.len()))
            })
    }
}

pub(crate) mod coefficients {
    use super::{Graph, TypeId};
    use serde::{Deserialize, Deserializer, Serialize, Serializer, de::Error};
    pub struct Wire;
    impl symphonia_script::schema::Wire<[[[i16; 4]; 128]; 4]> for Wire {
        fn register(graph: &mut Graph) -> TypeId {
            graph.register::<[i16; 2048]>()
        }
    }
    pub fn serialize<S: Serializer>(
        value: &[[[i16; 4]; 128]; 4],
        serializer: S,
    ) -> Result<S::Ok, S::Error> {
        value.as_flattened().as_flattened().serialize(serializer)
    }
    pub fn deserialize<'de, D: Deserializer<'de>>(
        deserializer: D,
    ) -> Result<[[[i16; 4]; 128]; 4], D::Error> {
        let values = Vec::<i16>::deserialize(deserializer)?;
        if values.len() != 2048 {
            return Err(D::Error::custom("expected 2048 interpolation coefficients"));
        }
        Ok(values
            .as_chunks::<4>()
            .0
            .as_chunks::<128>()
            .0
            .try_into()
            .expect("checked coefficient count"))
    }
}
