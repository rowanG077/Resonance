//! Cooked effect recipes. Binary controller layouts belong to the importer.
use anyhow::{Result, bail};
use serde::{Deserialize, Serialize};

use super::{
    ModelBinding, ParticleTemplate,
    visual::{ModelVisual, ParticleVisual},
};

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, symphonia_script::AssetSchema)]
#[serde(tag = "kind", rename_all = "snake_case")]
#[allow(clippy::large_enum_variant)]
#[derive(symphonia_script::TryMap)]
pub enum Declaration<Child = u16> {
    Particle {
        template: ParticleTemplate<Child>,
        visual: ParticleVisual,
    },
    ModelParticle {
        template: ParticleTemplate<Child>,
        binding: ModelBinding,
        visual: ModelVisual,
    },
    CameraShake {
        duration: u32,
        amplitude: u32,
    },
    StageTint {
        color: [u8; 3],
        duration: u16,
    },
    Notice {
        text: String,
    },
    /// Unsupported recipes remain loadable until a program requests them.
    Unsupported {
        reason: String,
    },
}

impl<Child> Declaration<Child> {
    pub fn template(&self) -> Result<&ParticleTemplate<Child>> {
        match self {
            Self::Particle { template, .. } | Self::ModelParticle { template, .. } => Ok(template),
            Self::Unsupported { reason } => bail!("{reason}"),
            Self::CameraShake { .. } => bail!("camera shake has no particle"),
            Self::StageTint { .. } => bail!("stage tint has no particle"),
            Self::Notice { .. } => bail!("notice has no particle"),
        }
    }

    pub fn template_mut(&mut self) -> Result<&mut ParticleTemplate<Child>> {
        match self {
            Self::Particle { template, .. } | Self::ModelParticle { template, .. } => Ok(template),
            Self::Unsupported { reason } => bail!("{reason}"),
            Self::CameraShake { .. } => bail!("camera shake has no particle"),
            Self::StageTint { .. } => bail!("stage tint has no particle"),
            Self::Notice { .. } => bail!("notice has no particle"),
        }
    }

    pub fn particle(&self) -> Result<ParticleTemplate<Child>>
    where
        Child: Clone,
    {
        let template = self.template()?;
        template.validate()?;
        Ok(template.clone())
    }

    pub fn particle_visual(&self) -> Result<&ParticleVisual> {
        match self {
            Self::Particle { visual, .. } => Ok(visual),
            Self::Unsupported { reason } => bail!("{reason}"),
            _ => bail!("effect has no sprite geometry"),
        }
    }

    pub fn model_visual(&self) -> Result<&ModelVisual> {
        match self {
            Self::ModelParticle { visual, .. } => Ok(visual),
            Self::Unsupported { reason } => bail!("{reason}"),
            _ => bail!("effect has no model"),
        }
    }
}
