//! Editable title artwork, background selection and menu audio references.
use crate::{BootAssets, library::Snapshot, preparation};
use anyhow::{Result, ensure};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

pub const PATH: &str = "ui/title/title.jsonc";
pub const BOOT: &str = "ui/boot/sequence.jsonc";
pub mod boot;
pub const VERSION: u32 = 1;

#[derive(Debug, Clone, Serialize, Deserialize, symphonia_script::AssetSchema)]
#[serde(deny_unknown_fields)]
pub struct Definition {
    pub day_field: crate::field::document::Key,
    pub night_field: crate::field::document::Key,
    pub artwork: Vec<Artwork>,
    pub music: crate::music::Key,
    pub cues: String,
    /// Play this selector at startup and alternate it with zero on replays.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub alternate_opening: Option<u32>,
}

/// One centered title image, positioned from the top of the 640 × 480 canvas.
/// Choices bind to menu behavior, independently of image order or source banks.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, symphonia_script::AssetSchema)]
#[serde(deny_unknown_fields)]
pub struct Artwork {
    #[serde(flatten)]
    pub image: crate::font::UiTexture,
    pub top: f32,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub choice: Option<Choice>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub selected_image: Option<crate::font::UiTexture>,
}

#[derive(
    Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, symphonia_script::AssetSchema,
)]
#[serde(rename_all = "snake_case")]
pub enum Choice {
    NewGame,
    Continue,
    Customize,
}

impl Choice {
    pub fn row(self) -> usize {
        match self {
            Self::NewGame => 0,
            Self::Continue => 1,
            Self::Customize => 2,
        }
    }
}

impl Artwork {
    pub fn images(&self) -> impl Iterator<Item = &str> {
        std::iter::once(self.image.path.as_str()).chain(
            self.selected_image
                .as_ref()
                .map(|image| image.path.as_str()),
        )
    }
}

impl Definition {
    pub fn validate(&self) -> Result<()> {
        crate::library::validate_path(&self.cues)?;
        if let Some(id) = self.alternate_opening {
            ensure!(
                id > 0 && i32::try_from(id).is_ok(),
                "invalid alternate opening selector {id}"
            );
        }
        for artwork in &self.artwork {
            ensure!(artwork.top.is_finite(), "invalid title image position");
            ensure!(
                artwork.selected_image.is_none() || artwork.choice.is_some(),
                "a selected title image needs a menu choice"
            );
            artwork.image.validate()?;
            if let Some(image) = &artwork.selected_image {
                image.validate()?;
            }
            for path in artwork.images() {
                crate::library::validate_path(path)?;
            }
        }
        Ok(())
    }

    pub(crate) fn validate_links(&self, _: &str, library: &crate::library::Library) -> Result<()> {
        if let Some(alternate) = self.alternate_opening {
            let bindings = library
                .document::<crate::resources::NativeBindings<crate::movie::Definition>>(
                    crate::movie::BINDINGS,
                )?;
            bindings.target(0)?;
            bindings.target(alternate)?;
        }
        Ok(())
    }
}

/// Cue names are the menu controller's interface; these are direct paths to
/// editable programs, not another ID catalogue or a dependency inventory.
#[derive(Debug, Clone, Serialize, Deserialize, symphonia_script::AssetSchema)]
#[serde(deny_unknown_fields)]
pub struct Cues<Entry = crate::sound::Key> {
    pub version: u32,
    /// Override the common field/menu acoustics from audio/mix.json.
    #[serde(
        default,
        skip_serializing_if = "Option::is_none",
        with = "crate::field_audio::reverb::optional"
    )]
    pub reverbs: Option<[[f32; 5]; 2]>,
    pub cues: BTreeMap<String, Entry>,
}

pub fn capture(
    snapshot: &mut Snapshot,
    boot: bool,
    cancelled: &impl Fn() -> bool,
) -> Result<(Definition, Option<BootAssets>)> {
    ensure!(!cancelled(), "title preparation cancelled");
    let definition = snapshot.document::<Definition>(PATH)?.clone();
    for path in definition.artwork.iter().flat_map(Artwork::images) {
        ensure!(!cancelled(), "title preparation cancelled");
        snapshot.read(path, preparation::ASSET_LIMIT)?;
    }
    let boot = if boot {
        let boot = snapshot.document::<BootAssets>(BOOT)?.clone();
        for logo in &boot.0 {
            ensure!(!cancelled(), "title preparation cancelled");
            snapshot.read(&logo.image, preparation::ASSET_LIMIT)?;
        }
        Some(boot)
    } else {
        None
    };
    ensure!(!cancelled(), "title preparation cancelled");
    Ok((definition, boot))
}

#[cfg(test)]
mod tests;
