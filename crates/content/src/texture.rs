//! Sampling metadata shared by physical textures and prepared artwork.
use anyhow::{Result, ensure};

#[symphonia_script::asset(sparse, Copy, Default, PartialEq)]
pub struct TextureLod {
    pub bias: f32,
    pub min: u8,
    pub max: u8,
    pub edge: bool,
}

#[symphonia_script::asset(sparse, Default, PartialEq)]
pub struct Sampler {
    pub wrap: [crate::TextureWrap; 2],
    pub min_filter: Filter,
    pub mag_filter: Filter,
    pub lod: TextureLod,
}

#[symphonia_script::asset(snake_case, Copy, Default, PartialEq, Eq)]
pub enum Filter {
    Nearest,
    #[default]
    Linear,
    NearestMipmapNearest,
    LinearMipmapNearest,
    NearestMipmapLinear,
    LinearMipmapLinear,
}

impl Sampler {
    pub fn validate(&self) -> Result<()> {
        ensure!(
            matches!(self.mag_filter, Filter::Nearest | Filter::Linear)
                && self.lod.bias.is_finite()
                && self.lod.min <= self.lod.max,
            "invalid texture sampler"
        );
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sampler_defaults_and_exceptions_preserve_filtering_and_lod() -> Result<()> {
        let default: Sampler = serde_json::from_str("{}")?;
        assert_eq!(default.wrap, [crate::TextureWrap::Repeat; 2]);
        assert_eq!(default.min_filter, Filter::Linear);
        assert_eq!(default.mag_filter, Filter::Linear);
        assert_eq!(default.lod, TextureLod::default());
        assert_eq!(serde_json::to_value(&default)?, serde_json::json!({}));
        let value = serde_json::json!({"wrap":["mirror","clamp"],
            "min_filter":"linear_mipmap_linear","mag_filter":"nearest",
            "lod":{"bias":-0.5,"min":1,"max":5,"edge":true}});
        let selected: Sampler = serde_json::from_value(value.clone())?;
        selected.validate()?;
        assert_eq!(serde_json::to_value(&selected)?, value);
        let mut invalid = selected;
        invalid.lod.max = 0;
        assert!(invalid.validate().is_err());
        Ok(())
    }

    // Installed palette and draw coverage lives in physical_scene::tests,
    // alongside the grouped material reader. Historical JSON pointers no longer
    // describe the editable files.
}
