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
    // Latin-1 letters exclude the multiplication and division symbols.
    character.is_ascii()
        || matches!(
            character,
            'À'..='Ö' | 'Ø'..='ö' | 'ø'..='ÿ' | 'Œ' | 'œ' | 'Š' | 'š' | 'Ÿ' | 'Ž' | 'ž' | 'ƒ'
        )
        || is_halfwidth_kana(character)
}

fn is_halfwidth_kana(character: char) -> bool {
    ('\u{ff61}'..='\u{ff9f}').contains(&character)
}

/// The Western atlas measures Latin-1 and the two borrowed quote cells.
/// Dialogue scales glyph images separately according to their source encoding.
pub fn uses_proportional_advance(character: char) -> bool {
    character <= '\u{ff}' || is_single_byte(character) || matches!(character, '‘' | '’')
}

/// Halfwidth kana and math symbols still break between characters.
pub fn wraps_by_word(character: char) -> bool {
    uses_proportional_advance(character)
        && !is_halfwidth_kana(character)
        && !matches!(character, '×' | '÷')
}

/// A text run in the enclosing notice or menu palette, or an inline input glyph.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(untagged)]
pub enum TextSpan {
    Text { text: String, color: u8 },
    Button { sprite: u8 },
}
impl TextSpan {
    pub fn validate_system(&self) -> Result<()> {
        ensure!(
            match self {
                Self::Text { text, color } =>
                    *color <= 6
                        && text.len() <= 8192
                        && text
                            .chars()
                            .all(|c| !c.is_control() || matches!(c, '\n' | '\u{c}')),
                Self::Button { sprite } =>
                    usize::from(*sprite) < crate::menu_data::BUTTONS.len()
                        && !crate::input_prompts::PANEL_GLYPHS.contains(&usize::from(*sprite)),
            },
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

#[derive(Clone, Copy)]
pub enum Spacing {
    /// Fixed half-cell spaces used by the menu artwork.
    Menu,
    /// Authored advances for every glyph, including spaces.
    Font,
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
    /// When present, position and glyph dimensions use a 1280 × 720 canvas
    /// with proportional crops from the dialogue font.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub widescreen_glyph_size: Option<[u16; 2]>,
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
                        l.position.iter().all(|v| v.is_finite())
                            && l.widescreen_glyph_size
                                .is_none_or(|size| !size.contains(&0))
                            && l.text.len() <= 1024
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
    pub layout: DialogueLayout,
    /// Optional proportional crops in the source font's 48-pixel cells.
    pub glyph_widths: BTreeMap<char, u16>,
    pub textures: Vec<UiTexture>,
    pub cursor: UiTexture,
    pub selection: SelectionArt,
}

/// Window artwork units relative to the UI, including speaker-name advances.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize, symphonia_script::AssetSchema)]
#[serde(deny_unknown_fields)]
pub struct DialogueLayout {
    /// Use the 1280×720 dialogue canvas for anchors and safe margins.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub widescreen: bool,
    pub scale: [f32; 2],
    pub speaker_width: f32,
    pub head_clearance: f32,
}

impl Default for DialogueLayout {
    fn default() -> Self {
        Self {
            widescreen: false,
            scale: [1.; 2],
            speaker_width: 1.,
            head_clearance: 12.,
        }
    }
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
    #[asset_schema(as = "crate::media::links::ImageFile")]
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
            self.layout
                .scale
                .into_iter()
                .chain([self.layout.speaker_width])
                .all(|v| v.is_finite() && v > 0.)
                && self.layout.head_clearance.is_finite()
                && self.layout.head_clearance >= 0.,
            "invalid dialogue layout"
        );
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
    /// Measure the longest line in menu coordinates, rounding each advance
    /// exactly as the renderer does before drawing the next glyph.
    pub fn menu_width(&self, text: &str, width: f32) -> Result<f32> {
        self.text_width(text, width, Spacing::Menu)
    }

    pub fn text_width(&self, text: &str, width: f32, spacing: Spacing) -> Result<f32> {
        text.split('\n').try_fold(0_f32, |widest, line| {
            let measured = line
                .chars()
                .map(|c| self.advance(c, width, spacing))
                .sum::<Result<f32>>()?;
            Ok(widest.max(measured))
        })
    }

    pub fn advance(&self, character: char, width: f32, spacing: Spacing) -> Result<f32> {
        if character == ' ' && matches!(spacing, Spacing::Menu) {
            return Ok((width / 2.).trunc());
        }
        let glyph = self
            .glyphs
            .get(&character)
            .with_context(|| format!("uncooked menu glyph {character:?}"))?;
        Ok(if uses_proportional_advance(character) {
            (glyph.advance as f32 * width / 24.).trunc()
        } else {
            width
        })
    }

    /// A shared atlas can map many unsupported characters to one missing glyph.
    pub fn covers(&self, character: char) -> bool {
        character == ' '
            || self.glyphs.get(&character).is_some_and(|glyph| {
                self.glyphs
                    .get(&char::REPLACEMENT_CHARACTER)
                    .is_none_or(|missing| glyph.rect != missing.rect)
            })
    }

    /// Player-entered names can outlive the language or mod that supplied their
    /// keyboard. Use the same display text for measurement and drawing, keeping
    /// the original characters in the editor and save. Authored text stays strict.
    pub fn player_text<'a>(&self, text: &'a str) -> std::borrow::Cow<'a, str> {
        if text.chars().all(|c| self.covers(c)) {
            return text.into();
        }
        // Keep one cell per original character even if the only available
        // fallback is the menu's built-in blank advance.
        let fallback = [char::REPLACEMENT_CHARACTER, '?']
            .into_iter()
            .find(|c| self.glyphs.contains_key(c))
            .unwrap_or(' ');
        text.chars()
            .map(|c| if self.covers(c) { c } else { fallback })
            .collect::<String>()
            .into()
    }

    /// Validate a single line. A space may be supplied by the renderer's advance.
    pub fn validate_text(&self, text: &str) -> Result<()> {
        ensure!(
            !text.is_empty() && !text.chars().any(char::is_control),
            "invalid single-line text"
        );
        self.validate_message(text, Spacing::Menu)
    }

    /// Menu spacing supplies its own blank advance. Dialogue needs a space glyph.
    pub fn validate_message(&self, text: &str, spacing: Spacing) -> Result<()> {
        for character in text.chars().filter(|&ch| ch != '\n') {
            ensure!(
                (character == ' ' && matches!(spacing, Spacing::Menu))
                    || (!character.is_control() && self.glyphs.contains_key(&character)),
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
            ensure!(
                crate::contains_rect([self.width, self.height], glyph.rect) && glyph.advance <= 64,
                "invalid font glyph rectangle"
            );
        }
        Ok(())
    }
}
