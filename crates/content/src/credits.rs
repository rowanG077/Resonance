//! Prepared credits, independent of the source text control language.
use anyhow::Result;
use std::sync::Arc;

pub mod document;

#[derive(Debug, Clone)]
pub struct Manifest {
    pub roll: Arc<document::Definition>,
    pub pictures: Vec<crate::font::UiTexture>,
    pub music: crate::field_audio::Voice,
}

impl Manifest {
    pub fn load(files: &crate::prepared::Files) -> Result<Self> {
        let definition = files.document_arc::<document::Definition>(document::PATH)?;
        definition.prepare(|path| files.read(path))
    }

    pub fn captured(files: &crate::prepared::Files) -> bool {
        files.contains_key(document::PATH)
    }

    pub fn picture(&self, path: &str, size: [u32; 2]) -> Option<usize> {
        self.pictures
            .iter()
            .position(|p| p.path == path && [p.width, p.height] == size)
    }
}

#[symphonia_script::asset(omit_none)]
pub struct Style {
    /// Center the column at this X in background pixels and use the full movie height.
    pub movie_column_x: Option<u16>,
    pub glyph_size: [u16; 2],
    pub color: [u8; 4],
    pub line_height: u16,
    pub tab_width: u16,
}

#[symphonia_script::asset]
pub struct Scroll {
    pub height_pixels: i32,
    /// Speed is height_pixels / speed_divisor_ticks pixels per update.
    pub speed_divisor_ticks: u32,
    /// Scrolling stops once its offset reaches height_pixels - stop_margin_pixels.
    pub stop_margin_pixels: u16,
}
