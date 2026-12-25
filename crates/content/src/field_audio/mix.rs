//! Shared mixer settings. Places own selections and optional local acoustics;
//! the library owns its music and voice volume curves.
use super::reverb::{Buses, Parameters};
use crate::{library::Snapshot, preparation::JSON_LIMIT};
use anyhow::{Context, Result, ensure};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

pub const PATH: &str = "audio/mix.jsonc";

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, symphonia_script::AssetSchema)]
#[serde(deny_unknown_fields)]
struct Document {
    reverbs: BTreeMap<String, Parameters>,
    field_reverbs: Buses<String>,
    battle_reverbs: Buses<String>,
    voice_gains: Vec<f32>,
    music_gains: Vec<f32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    battle_voice_gains: Option<Vec<f32>>,
}

/// The admitted mix retains every named preset and both sets of bus selections.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, symphonia_script::AssetSchema)]
#[serde(try_from = "Document")]
pub struct Mix(Document);

impl TryFrom<Document> for Mix {
    type Error = anyhow::Error;
    fn try_from(document: Document) -> Result<Self> {
        let mix = Self(document);
        mix.validate()?;
        Ok(mix)
    }
}

/// Prepared settings for one context; never serialized into each field.
#[derive(Debug, Clone)]
pub struct Environment {
    pub voice_gains: [f32; 128],
    pub reverbs: [[f32; 5]; 2],
}

impl Mix {
    pub fn read(snapshot: &mut Snapshot) -> Result<Self> {
        snapshot.json(PATH, JSON_LIMIT)
    }

    pub fn from_native(
        voice_gains: Vec<f32>,
        music_gains: Vec<f32>,
        battle_voice_gains: Option<Vec<f32>>,
        field: [[f32; 5]; 2],
        battle: [[f32; 5]; 2],
    ) -> Result<Self> {
        let mut reverbs = BTreeMap::new();
        let mut preset = |name: &str, parameters: [f32; 5]| {
            reverbs.insert(name.to_owned(), parameters.into());
            name.to_owned()
        };
        Document {
            field_reverbs: Buses {
                auxiliary_a: preset("field", field[0]),
                auxiliary_b: preset("field-effects", field[1]),
            },
            battle_reverbs: Buses {
                auxiliary_a: preset("battle", battle[0]),
                auxiliary_b: preset("battle-effects", battle[1]),
            },
            reverbs,
            voice_gains,
            music_gains,
            battle_voice_gains,
        }
        .try_into()
    }

    pub fn validate(&self) -> Result<()> {
        super::validate_gains(&self.0.voice_gains).context("dialogue")?;
        super::validate_gains(&self.0.music_gains).context("music")?;
        if let Some(gains) = &self.0.battle_voice_gains {
            super::validate_gains(gains).context("battle voices")?;
        }
        for (name, preset) in &self.0.reverbs {
            ensure!(!name.is_empty(), "empty reverb name");
            preset
                .validate()
                .with_context(|| format!("reverb {name}"))?;
        }
        for buses in [&self.0.field_reverbs, &self.0.battle_reverbs] {
            for name in [&buses.auxiliary_a, &buses.auxiliary_b] {
                ensure!(self.0.reverbs.contains_key(name), "unknown reverb {name}");
            }
        }
        Ok(())
    }

    fn resolve(&self, buses: &Buses<String>) -> [[f32; 5]; 2] {
        [&buses.auxiliary_a, &buses.auxiliary_b].map(|name| self.0.reverbs[name].into())
    }

    pub fn field_reverbs(&self) -> [[f32; 5]; 2] {
        self.resolve(&self.0.field_reverbs)
    }

    pub fn battle_reverbs(&self) -> [[f32; 5]; 2] {
        self.resolve(&self.0.battle_reverbs)
    }

    pub fn music_gains(snapshot: &mut Snapshot) -> Result<[f32; 128]> {
        let mix = snapshot.document::<Self>(PATH)?;
        super::validate_gains(&mix.0.music_gains).context("music")
    }

    pub fn environment(self, reverbs: [[f32; 5]; 2]) -> Result<Environment> {
        validate_reverbs(reverbs)?;
        Ok(Environment {
            voice_gains: super::validate_gains(&self.0.voice_gains)?,
            reverbs,
        })
    }

    pub(crate) fn battle_environment(mut self, reverbs: [[f32; 5]; 2]) -> Result<Environment> {
        if let Some(gains) = self.0.battle_voice_gains.take() {
            self.0.voice_gains = gains;
        }
        self.environment(reverbs)
    }
}

fn validate_reverbs(reverbs: [[f32; 5]; 2]) -> Result<()> {
    for parameters in reverbs {
        super::reverb::Parameters::from(parameters).validate()?;
    }
    Ok(())
}

#[cfg(test)]
mod tests;

pub fn register(registry: &mut crate::resources::Registry) -> Result<()> {
    registry
        .document("audio_mix", PATH, "assets::AudioMix")?
        .validate(Mix::validate);
    Ok(())
}
