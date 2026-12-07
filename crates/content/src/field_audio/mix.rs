//! Shared mixer settings. Places own selections and optional local acoustics;
//! the library owns its music and voice volume curves.
use super::reverb::{Buses, Parameters};
use crate::{library::Snapshot, preparation::JSON_LIMIT};
use anyhow::{Context, Result, ensure};
use std::collections::BTreeMap;

pub const PATH: &str = "audio/mix.jsonc";

/// The admitted mix retains every named preset and both sets of bus selections.
#[symphonia_script::asset(checked, omit_none, strict, PartialEq)]
pub struct Mix {
    reverbs: BTreeMap<String, Parameters>,
    field_reverbs: Buses<String>,
    battle_reverbs: Buses<String>,
    voice_gains: Vec<f32>,
    music_gains: Vec<f32>,
    battle_voice_gains: Option<Vec<f32>>,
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
        let mut buses = |room: &str, values: [[f32; 5]; 2]| {
            let names = [room.to_owned(), format!("{room}-effects")];
            reverbs.extend(names.clone().into_iter().zip(values.map(Parameters::from)));
            Buses::from(names)
        };
        let mix = Self {
            field_reverbs: buses("field", field),
            battle_reverbs: buses("battle", battle),
            reverbs,
            voice_gains,
            music_gains,
            battle_voice_gains,
        };
        mix.validate()?;
        Ok(mix)
    }

    pub fn validate(&self) -> Result<()> {
        super::validate_gains(&self.voice_gains).context("dialogue")?;
        super::validate_gains(&self.music_gains).context("music")?;
        if let Some(gains) = &self.battle_voice_gains {
            super::validate_gains(gains).context("battle voices")?;
        }
        for (name, preset) in &self.reverbs {
            ensure!(!name.is_empty(), "empty reverb name");
            preset
                .validate()
                .with_context(|| format!("reverb {name}"))?;
        }
        for buses in [&self.field_reverbs, &self.battle_reverbs] {
            for name in [&buses.auxiliary_a, &buses.auxiliary_b] {
                ensure!(self.reverbs.contains_key(name), "unknown reverb {name}");
            }
        }
        Ok(())
    }

    fn resolve(&self, buses: &Buses<String>) -> [[f32; 5]; 2] {
        [&buses.auxiliary_a, &buses.auxiliary_b].map(|name| self.reverbs[name].into())
    }

    pub fn field_reverbs(&self) -> [[f32; 5]; 2] {
        self.resolve(&self.field_reverbs)
    }

    pub fn battle_reverbs(&self) -> [[f32; 5]; 2] {
        self.resolve(&self.battle_reverbs)
    }

    pub fn music_gains(snapshot: &mut Snapshot) -> Result<[f32; 128]> {
        let mix = snapshot.document::<Self>(PATH)?;
        super::validate_gains(&mix.music_gains).context("music")
    }

    /// Local acoustics replace both auxiliary buses. Battle voices may use
    /// a separate attenuation curve, falling back to ordinary dialogue.
    pub fn environment(&self, reverbs: [[f32; 5]; 2], battle: bool) -> Result<Environment> {
        for parameters in reverbs {
            Parameters::from(parameters).validate()?;
        }
        let gains = match (&self.battle_voice_gains, battle) {
            (Some(curve), true) => curve,
            _ => &self.voice_gains,
        };
        Ok(Environment {
            voice_gains: super::validate_gains(gains)?,
            reverbs,
        })
    }
}

#[cfg(test)]
mod tests;

pub fn register(registry: &mut crate::resources::Registry) -> Result<()> {
    registry
        .document("audio_mix", PATH, "assets::AudioMix")?
        .validate(Mix::validate);
    Ok(())
}
