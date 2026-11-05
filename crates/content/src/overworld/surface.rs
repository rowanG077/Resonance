//! Gameplay meanings shared by editable collision meshes and encounter rules.
use anyhow::{Context, Result};

asset_choices! {
    mapped name -> &'static str;
    #[derive(PartialOrd, Ord)]
    #[serde(rename_all = "snake_case")]
    pub enum TerrainSurface {
        Barrier => "barrier",
        Grassland => "grassland",
        Road => "road",
        Wasteland => "wasteland",
        Snowfield => "snowfield",
        Desert => "desert",
        Forest => "forest",
        DeepForest => "deep_forest",
        Beach => "beach",
        Water => "water",
        Bridge => "bridge",
        Pier => "pier",
    }
}
impl TerrainSurface {
    pub fn index(self) -> usize {
        self as usize
    }
    /// Generic collision geometry carries an internal index; files carry names.
    pub fn from_index(index: u32) -> Result<Self> {
        Self::ALL
            .get(index as usize)
            .copied()
            .context("invalid world surface")
    }
    pub fn walkable(self) -> bool {
        !matches!(self, Self::Barrier | Self::Water)
    }
}
