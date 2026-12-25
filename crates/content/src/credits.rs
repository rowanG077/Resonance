//! Prepared credits, independent of the source text control language.
use anyhow::{Result, ensure};
use serde::{Deserialize, Serialize};

pub mod document;

#[derive(Debug, Clone, Serialize)]
pub struct Manifest {
    pub program: Credits,
    pub pictures: Vec<crate::font::UiTexture>,
    pub music: crate::field_audio::Voice,
    pub background: Option<String>,
    pub final_hold_ticks: u32,
}

impl Manifest {
    pub fn load(files: &crate::prepared::Files) -> Result<Self> {
        let definition = files.document_arc::<document::Definition>(document::PATH)?;
        definition.prepare(|path| files.read(path))
    }

    pub fn captured(files: &crate::prepared::Files) -> bool {
        files.contains_key(document::PATH)
    }

    pub fn validate(&self) -> Result<()> {
        let p = &self.program;
        ensure!(
            p.style.glyph_size.iter().all(|&v| v > 0) && p.style.line_height > 0,
            "invalid credits text size"
        );
        ensure!(
            p.scroll.height_pixels >= i32::from(p.scroll.stop_margin_pixels)
                && p.scroll.speed_divisor_ticks > 0,
            "invalid credits scroll"
        );
        self.music.validate()?;
        for picture in &self.pictures {
            picture.validate()?;
        }
        for op in &p.operations {
            if let Operation::Picture { index } = op {
                ensure!(
                    usize::from(*index) < self.pictures.len(),
                    "missing credits picture"
                );
            }
        }
        Ok(())
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, symphonia_script::AssetSchema)]
pub struct Credits {
    pub style: Style,
    pub scroll: Scroll,
    pub operations: Vec<Operation>,
}

#[derive(Debug, Clone, Serialize, Deserialize, symphonia_script::AssetSchema)]
pub struct Style {
    /// Center the column at this X in background pixels and use the full movie height.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub movie_column_x: Option<u16>,
    pub glyph_size: [u16; 2],
    pub color: [u8; 4],
    pub line_height: u16,
    pub tab_width: u16,
}

#[derive(Debug, Clone, Serialize, Deserialize, symphonia_script::AssetSchema)]
pub struct Scroll {
    pub height_pixels: i32,
    /// Speed is height_pixels / speed_divisor_ticks pixels per update.
    pub speed_divisor_ticks: u32,
    /// Scrolling stops once its offset reaches height_pixels - stop_margin_pixels.
    pub stop_margin_pixels: u16,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, symphonia_script::AssetSchema)]
#[serde(tag = "op", rename_all = "snake_case")]
pub enum Operation {
    Text {
        text: String,
    },
    /// Center the remaining line using the font’s glyph advances.
    CenterLine,
    Newline,
    Tab,
    /// Reset X and advance Y; the command's terminating newline is consumed.
    VerticalSpace {
        pixels: i32,
    },
    /// Draw at the current cursor without advancing it.
    Picture {
        index: u8,
    },
    /// Horizontal image placement in the prepared layout, measured in pixels.
    PositionX {
        pixels: f32,
    },
    /// Reserved controls without a layout operation.
    IgnoredControl {
        code: u8,
        #[serde(skip_serializing_if = "Option::is_none")]
        argument: Option<u8>,
    },
}
