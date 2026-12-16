//! Give identical Steam ribbon materials shared names for mod authors.
use crate::{authoring, output};
use anyhow::{Context, Result};
use resonance_content::battle_model::{
    TrailMaterial,
    document::{TrailDefinition, TrailStyle, trails::MATERIALS},
};
use serde::Deserialize;
use std::{collections::BTreeMap, path::Path};

#[derive(Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Sample {
    Equipment(u16, u8),
    Enemy(u16, u8),
}

pub struct Palette(BTreeMap<String, TrailMaterial>);

impl Palette {
    /// Each label names a sample from the current installation. The sample
    /// supplies the complete material, including the texture and palette.
    pub fn publish(
        library: &Path,
        mut read: impl FnMut(Sample) -> Result<TrailMaterial>,
    ) -> Result<Self> {
        let samples: BTreeMap<String, Sample> =
            serde_json::from_str(include_str!("battle-trail-sources.json"))?;
        let mut materials = BTreeMap::new();
        for (name, sample) in samples {
            let material = read(sample).with_context(|| format!("trail {name}"))?;
            materials.insert(name, material);
        }
        output::json(&library.join(MATERIALS), &materials)?;
        Ok(Self(materials))
    }

    pub fn read(library: &Path) -> Result<Self> {
        Ok(Self(authoring::read_json(library, MATERIALS)?))
    }

    /// Steam uses each attachment's own record (0x47D650, 0x456706).
    /// Share a name only on an exact match and keep unfamiliar styles inline.
    pub fn assign<'a>(&self, trails: impl Iterator<Item = &'a mut TrailDefinition>) {
        for trail in trails {
            if let TrailStyle::Inline(material) = &trail.material
                && let Some((name, _)) = self.0.iter().find(|(_, sample)| *sample == material)
            {
                trail.material = TrailStyle::Named(name.clone());
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn trail_names_require_matching_texture_and_color() -> Result<()> {
        let material: TrailMaterial = serde_json::from_value(serde_json::json!({
            "texture": {"source": "common"}, "color": [0.25, 0.25, 0.75],
            "rectangle": [448, 0, 64, 64]
        }))?;
        let palette = Palette(BTreeMap::from([("blue-tapered".into(), material)]));
        let solid = TrailMaterial {
            texture: None,
            uv: [0; 4],
            ..material
        };
        let mut trails = [material, solid].map(|material| TrailDefinition {
            joints: vec!["ki00".into(), "ki01".into()],
            material: TrailStyle::Inline(material),
        });
        palette.assign(trails.iter_mut());
        assert_eq!(trails[0].material, TrailStyle::Named("blue-tapered".into()));
        assert_eq!(trails[1].material, TrailStyle::Inline(solid));
        Ok(())
    }
}
