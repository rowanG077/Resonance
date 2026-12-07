//! Credits text, pictures and an ordinary recording. Runtime timing is derived
//! from the captured FLAC, preserving an explicit playback-rate override only.
use super::{Manifest, Scroll, Style};
use crate::{field_audio::Voice, font::UiTexture, library::Snapshot, preparation};
use anyhow::{Context, Result, ensure};
use std::sync::Arc;

pub const PATH: &str = "ui/credits/credits.jsonc";

#[symphonia_script::asset(omit_none, strict)]
pub struct Recording {
    #[asset_schema(as = "crate::media::links::AudioFile")]
    pub path: String,
    pub sample_rate: Option<u32>,
}

#[symphonia_script::asset(sparse(background), strict)]
pub struct Definition {
    pub style: Style,
    pub scroll: Scroll,
    pub blocks: Vec<Block>,
    pub music: Recording,
    /// Optional MPEG-1 background. Only the separate music drives the roll.
    #[asset_schema(as = "Option<crate::media::links::VideoFile>")]
    pub background: Option<String>,
    pub final_hold_ticks: u32,
}

/// Text advances one normal line after its last line. Images do not advance;
/// an explicit gap positions the following block. All distances are pixels.
#[symphonia_script::asset(sparse(align, offset_x), omit_none, PartialEq)]
#[serde(untagged, deny_unknown_fields)]
pub enum Block {
    Text {
        lines: Vec<String>,
        align: Alignment,
        line_spacing: Option<u16>,
    },
    Gap {
        gap: i32,
    },
    Image {
        #[asset_schema(as = "crate::media::links::ImageFile")]
        image: String,
        size: [u32; 2],
        offset_x: f32,
    },
}

#[symphonia_script::asset(snake_case, Copy, Default, PartialEq, Eq)]
pub enum Alignment {
    #[default]
    Center,
    Left,
}

impl Definition {
    pub fn lines(&self) -> impl Iterator<Item = &str> {
        self.blocks
            .iter()
            .flat_map(|block| match block {
                Block::Text { lines, .. } => lines.as_slice(),
                _ => &[],
            })
            .map(String::as_str)
    }

    pub(super) fn prepare(
        self: Arc<Self>,
        mut read: impl FnMut(&str) -> Result<Arc<[u8]>>,
    ) -> Result<Manifest> {
        if let Some(path) = &self.background {
            crate::library::validate_path(path)?;
        }
        crate::library::validate_path(&self.music.path)?;
        let bytes =
            read(&self.music.path).with_context(|| format!("{PATH} music {}", self.music.path))?;
        let music = Voice::from_wave(&self.music.path, self.music.sample_rate, &bytes)
            .with_context(|| format!("{PATH} music {}", self.music.path))?;
        let mut manifest = Manifest {
            roll: self,
            music,
            pictures: Vec::new(),
        };
        let roll = &manifest.roll;
        for block in &roll.blocks {
            match block {
                Block::Gap { .. } => {}
                Block::Image {
                    image,
                    size,
                    offset_x,
                } => {
                    ensure!(offset_x.is_finite(), "invalid credits image offset");
                    crate::library::validate_path(image)?;
                    if manifest.picture(image, *size).is_none() {
                        let bytes = read(image).with_context(|| format!("{PATH} image {image}"))?;
                        resonance_formats::texture::dimensions(&bytes)
                            .with_context(|| format!("{PATH} image {image}"))?;
                        requirements!("too many credits images" =>
                            manifest.pictures.len() <= u8::MAX as usize
                        );
                        let [width, height] = *size;
                        manifest.pictures.push(UiTexture {
                            path: image.clone(),
                            width,
                            height,
                        });
                    }
                }
                Block::Text {
                    lines,
                    line_spacing,
                    ..
                } => {
                    requirements! {
                        "empty credits text block" => !lines.is_empty();
                        "invalid credits line spacing" =>
                            line_spacing.unwrap_or(roll.style.line_height) > 0;
                        "credits lines must be separate array entries" =>
                            lines.iter().all(|s| !s.contains(['\r', '\n']));
                    }
                }
            }
        }
        let style = &roll.style;
        let scroll = &roll.scroll;
        requirements! {
            "{PATH}: invalid credits text size" =>
                !style.glyph_size.contains(&0), style.line_height > 0;
            "{PATH}: invalid credits scroll" =>
                scroll.height_pixels >= i32::from(scroll.stop_margin_pixels),
                scroll.speed_divisor_ticks > 0;
        }
        manifest.music.validate().context(PATH)?;
        for picture in &manifest.pictures {
            picture.validate().context(PATH)?;
        }
        Ok(manifest)
    }
}

pub fn capture(snapshot: &mut Snapshot, cancelled: &impl Fn() -> bool) -> Result<()> {
    ensure!(!cancelled(), "credits preparation cancelled");
    let definition = snapshot.document_arc::<Definition>(PATH)?;
    let manifest = definition.prepare(|path| {
        ensure!(!cancelled(), "credits preparation cancelled");
        snapshot.read(path, preparation::ASSET_LIMIT)
    })?;
    if let Some(path) = &manifest.roll.background {
        snapshot
            .pin_stream(path)
            .with_context(|| format!("{PATH} background {path}"))?;
    }
    let dialogue =
        snapshot.document_arc::<crate::font::DialogueArt>(crate::font::DialogueArt::PATH)?;
    let font = preparation::font(snapshot, &dialogue.font)?;
    for c in manifest
        .roll
        .lines()
        .flat_map(str::chars)
        .filter(|&c| c != '\t')
    {
        ensure!(
            font.glyphs.contains_key(&c),
            "credits text needs missing glyph {c:?} in {}",
            dialogue.font
        );
    }
    ensure!(!cancelled(), "credits preparation cancelled");
    Ok(())
}
