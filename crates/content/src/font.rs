//! Cooked bitmap glyphs and advances; no executable lookup tables at runtime.
use anyhow::{Context, Result, ensure};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
mod dialogue;
mod document;
mod text;
pub use text::SystemText;

/// Latin text and halfwidth kana use the source font's narrow glyph metrics.
pub fn is_single_byte(character: char) -> bool {
    character.is_ascii() || ('\u{ff61}'..='\u{ff9f}').contains(&character)
}

/// A literal text run using the dialogue palette, shared by system notices and menus.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct TextSpan {
    pub text: String,
    pub color: u8,
}
impl TextSpan {
    pub fn validate(&self) -> Result<()> {
        ensure!(
            self.color <= 6
                && self.text.len() <= 8192
                && self
                    .text
                    .chars()
                    .all(|c| !c.is_control() || matches!(c, '\n' | '\u{c}')),
            "invalid system text span"
        );
        Ok(())
    }
}

#[derive(Debug, Clone, symphonia_script::AssetSchema)]
#[asset_schema(as = "document::Definition")]
pub struct BitmapFont {
    pub texture: String,
    pub width: u32,
    pub height: u32,
    pub line_height: u32,
    pub glyphs: BTreeMap<char, Glyph>,
}

pub type Key = crate::resources::Key<BitmapFont>;

impl Key {
    pub fn from_entry_path(path: &str) -> Result<Self> {
        Self::new(
            path.strip_suffix("/font.jsonc")
                .context("font reference must name its font.jsonc entry")?,
        )
    }
}

impl crate::resources::Resource for BitmapFont {
    const FAMILY: &'static str = "font";
    const ROOT: &'static str = "fonts";
    const ENTRY: &'static str = "font.jsonc";

    fn validate(&self) -> Result<()> {
        BitmapFont::validate(self)
    }
}
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
pub struct Glyph {
    pub rect: [u32; 4],
    pub advance: u32,
}

/// Subtitle positions and advances are cooked from the movie's authored text.
#[derive(Debug, Clone, Serialize, Deserialize, symphonia_script::AssetSchema)]
#[serde(transparent)]
pub struct MovieSubtitles {
    pub cues: Vec<SubtitleCue>,
}
#[derive(Debug, Clone, Serialize, Deserialize, symphonia_script::AssetSchema)]
pub struct SubtitleCue {
    pub frame: u32,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub lines: Vec<SubtitleLine>,
}
#[derive(Debug, Clone, Serialize, Deserialize, symphonia_script::AssetSchema)]
pub struct SubtitleLine {
    pub position: [f32; 2],
    pub text: String,
}
impl MovieSubtitles {
    pub fn validate(&self) -> Result<()> {
        ensure!(
            !self.cues.is_empty() && self.cues.len() <= 1024,
            "invalid movie subtitle track"
        );
        ensure!(
            self.cues.windows(2).all(|c| c[0].frame < c[1].frame),
            "unordered subtitle cues"
        );
        for cue in &self.cues {
            ensure!(
                cue.lines.len() <= 3
                    && cue.lines.iter().all(|l| {
                        l.position.iter().all(|v| v.is_finite()) && l.text.len() <= 1024
                    }),
                "invalid subtitle line"
            );
        }
        Ok(())
    }
}

#[derive(Debug, Clone, symphonia_script::AssetSchema)]
#[asset_schema(as = "dialogue::Definition")]
pub struct DialogueArt {
    pub font: String,
    pub textures: Vec<UiTexture>,
    pub cursor: UiTexture,
    pub selection: SelectionArt,
}
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, symphonia_script::AssetSchema)]
#[serde(from = "ImageDefinition", into = "ImageDefinition")]
pub struct UiTexture {
    pub path: String,
    pub width: u32,
    pub height: u32,
}
/// Authored coordinate space, independent of the image's stored resolution.
#[derive(Serialize, Deserialize, symphonia_script::AssetSchema)]
#[serde(deny_unknown_fields)]
struct ImageDefinition {
    image: String,
    size: [u32; 2],
}
impl From<UiTexture> for ImageDefinition {
    fn from(image: UiTexture) -> Self {
        Self {
            image: image.path,
            size: [image.width, image.height],
        }
    }
}
impl From<ImageDefinition> for UiTexture {
    fn from(image: ImageDefinition) -> Self {
        Self {
            path: image.image,
            width: image.size[0],
            height: image.size[1],
        }
    }
}
impl UiTexture {
    pub fn validate(&self) -> Result<()> {
        crate::validate_asset_path(&self.path)?;
        ensure!(
            (1..=4096).contains(&self.width) && (1..=4096).contains(&self.height),
            "invalid UI texture size"
        );
        Ok(())
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SelectionArt {
    pub mode: u8,
    pub color: [u8; 4],
    pub row_offsets: [i8; 9],
    pub bob_amplitude: f32,
    pub bob_step: f32,
}
impl DialogueArt {
    pub fn validate(&self) -> Result<()> {
        ensure!(
            self.textures.len() == 9,
            "dialogue artwork requires its nine drawing roles"
        );
        crate::validate_asset_path(&self.font)?;
        ensure!(
            self.selection.mode <= 2
                && self
                    .selection
                    .row_offsets
                    .iter()
                    .all(|v| (0..=32).contains(v))
                && self.selection.bob_amplitude.is_finite()
                && (0. ..=16.).contains(&self.selection.bob_amplitude)
                && self.selection.bob_step.is_finite()
                && (0. ..=1.).contains(&self.selection.bob_step),
            "invalid selection artwork"
        );
        for texture in self.textures.iter().chain([&self.cursor]) {
            texture.validate()?;
        }
        Ok(())
    }
}
impl BitmapFont {
    /// Validate a single line. A space may be supplied by the renderer's advance.
    pub fn validate_text(&self, text: &str) -> Result<()> {
        ensure!(
            !text.is_empty() && !text.chars().any(char::is_control),
            "invalid single-line text"
        );
        for character in text.chars().filter(|&ch| ch != ' ') {
            ensure!(
                self.glyphs.contains_key(&character),
                "glyph {character:?} was not prepared"
            );
        }
        Ok(())
    }

    pub fn validate(&self) -> Result<()> {
        crate::validate_asset_path(&self.texture)?;
        ensure!(
            (1..=4096).contains(&self.width)
                && (1..=4096).contains(&self.height)
                && (1..=64).contains(&self.line_height),
            "invalid font dimensions"
        );
        ensure!(
            !self.glyphs.is_empty() && self.glyphs.len() <= 16384,
            "invalid font glyph count"
        );
        for glyph in self.glyphs.values() {
            let [x, y, w, h] = glyph.rect;
            ensure!(
                w > 0
                    && h > 0
                    && x.checked_add(w).is_some_and(|e| e <= self.width)
                    && y.checked_add(h).is_some_and(|e| e <= self.height)
                    && glyph.advance <= 64,
                "invalid font glyph rectangle"
            );
        }
        Ok(())
    }
}
