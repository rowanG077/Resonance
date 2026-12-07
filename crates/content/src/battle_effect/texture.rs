//! Effect images and palette selection shared by native import, mods and playback.
use crate::{font::UiTexture, texture::Sampler};
use anyhow::{Context, Result, ensure};

/// A palette page. Its authored UV space is independent of the stored pixels.
#[symphonia_script::asset(strict, PartialEq, Eq)]
pub struct EffectImage {
    #[serde(rename = "image")]
    #[asset_schema(as = "crate::media::links::Sprite")]
    pub path: String,
    pub size: [u32; 2],
    /// Shared sheet identity within the current capture. The member stays public.
    #[serde(skip)]
    pub source: Option<crate::media::StorageKey>,
    /// Prepared sheet coordinates belong to the selected media layer.
    #[serde(skip)]
    pub region: Option<[u32; 4]>,
}

impl From<UiTexture> for EffectImage {
    fn from(image: UiTexture) -> Self {
        Self {
            path: image.path,
            size: [image.width, image.height],
            source: None,
            region: None,
        }
    }
}

impl EffectImage {
    pub fn validate(&self) -> Result<()> {
        crate::media::validate_reference(&self.path)?;
        requirements!("invalid effect image size" =>
            self.size.iter().all(|n| (1..=4096).contains(n))
        );
        Ok(())
    }

    pub(super) fn prepare(&mut self, read: &mut impl crate::media::Reader) -> Result<()> {
        use crate::media::Selector;
        use resonance_formats::texture;
        let selected = read.resolve(&self.path)?;
        ensure!(
            selected.extension() == "ktx2"
                && matches!(selected.selector, Selector::Whole | Selector::Region(_)),
            "expected KTX2 sprite {}",
            self.path
        );
        let bytes = read
            .read(&self.path)
            .with_context(|| format!("effect image {}", self.path))?;
        let region = selected.region();
        if let Some(region) = region {
            texture::sheet_dimensions(&bytes)
                .and_then(|size| texture::validate_region(size, region))
                .with_context(|| format!("sprite {} on {}", self.path, selected.source))?;
        } else {
            texture::dimensions(&bytes).with_context(|| format!("effect image {}", self.path))?;
        }
        self.source = Some(selected.source);
        self.region = region;
        self.validate()
    }
}

/// Without explicit palette sets, set zero follows image order. Use an empty
/// choices array to reserve a set without binding any selector.
#[symphonia_script::asset(sparse, checked, strict, PartialEq)]
pub struct EffectTexture {
    #[required]
    pub images: Vec<EffectImage>,
    pub sampler: Sampler,
    pub palette_sets: Vec<Palette>,
}

#[symphonia_script::asset(PartialEq)]
#[serde(untagged)]
pub enum Palette {
    /// An unindexed texture uses the same page for every selector.
    Constant(usize),
    /// Missing entries and explicit nulls are unavailable choices.
    Choices(Vec<Option<usize>>),
}

impl Palette {
    /// Override a selector during atlas import, leaving all other bindings intact.
    pub fn bind(&mut self, selector: u8, image: usize) {
        let pages = match self {
            Self::Choices(pages) => pages,
            Self::Constant(page) => {
                let mut pages = vec![Some(*page); 256];
                pages[usize::from(selector)] = Some(image);
                *self = Self::Choices(pages);
                return;
            }
        };
        let index = usize::from(selector);
        if pages.len() <= index {
            pages.resize(index + 1, None);
        }
        pages[index] = Some(image);
    }

    /// Native tables may contain a long run of absent high selectors.
    pub fn choices(mut pages: Vec<Option<usize>>) -> Self {
        while pages.last() == Some(&None) {
            pages.pop();
        }
        Self::Choices(pages)
    }
}

impl EffectTexture {
    fn validate(&self) -> Result<()> {
        ensure!(!self.images.is_empty(), "empty effect texture");
        for image in &self.images {
            crate::media::validate_reference(&image.path)?;
        }
        self.sampler.validate()?;
        requirements!("too many effect palette sets" => self.palette_sets.len() <= 256);
        for set in &self.palette_sets {
            let present = match set {
                Palette::Constant(page) => *page < self.images.len(),
                Palette::Choices(pages) => {
                    ensure!(pages.len() <= 256, "too many effect palette choices");
                    pages.iter().flatten().all(|&page| page < self.images.len())
                }
            };
            ensure!(present, "effect palette image is missing");
        }
        Ok(())
    }

    pub fn palette_image(&self, set: u8, selector: u8) -> Result<usize> {
        let index = usize::from(selector);
        let page = match self.palette_sets.get(usize::from(set)) {
            Some(Palette::Constant(page)) => Some(*page),
            Some(Palette::Choices(pages)) => pages.get(index).copied().flatten(),
            None if set == 0 => (index < self.images.len()).then_some(index),
            None => None,
        }
        .context("effect palette selector is not prepared")?;
        ensure!(page < self.images.len(), "effect palette image is missing");
        Ok(page)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn editable_choices_keep_holes_constants_and_image_order_distinct() -> Result<()> {
        let images =
            json!([{"image":"red.ktx2","size":[32,32]}, {"image":"blue.ktx2","size":[32,32]}]);
        let default = json!({"images":images});
        let texture: EffectTexture = serde_json::from_value(default.clone())?;
        assert_eq!(texture.palette_image(0, 1)?, 1);
        assert!(texture.palette_image(0, 2).is_err());
        assert!(texture.palette_image(1, 0).is_err());
        assert_eq!(serde_json::to_value(texture)?, default);

        let overrides = json!({"images":images,"palette_sets":[[1,null,0],1,[]]});
        let texture: EffectTexture = serde_json::from_value(overrides.clone())?;
        assert_eq!(texture.palette_image(0, 0)?, 1);
        assert!(texture.palette_image(0, 1).is_err());
        assert_eq!(texture.palette_image(0, 2)?, 0);
        assert!(texture.palette_image(0, 3).is_err());
        assert_eq!(texture.palette_image(1, 255)?, 1);
        assert!(texture.palette_image(2, 0).is_err());
        assert_eq!(serde_json::to_value(texture)?, overrides);

        // A consumer cannot pin a rectangle that belongs to a different layer.
        let mut pinned = default;
        pinned["images"][0]["region"] = json!([0, 0, 16, 16]);
        crate::check::unreadable::<EffectTexture>(&pinned);

        for palettes in [
            json!([[2]]),
            json!([2]),
            json!([vec![0; 257]]),
            json!(vec![0; 257]),
        ] {
            crate::check::unreadable::<EffectTexture>(
                &json!({"images":images,"palette_sets":palettes}),
            );
        }
        Ok(())
    }
}
