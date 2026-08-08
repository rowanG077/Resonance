//! Source glyph pages packed into the common editable bitmap font.
use crate::{pe, source::Source, ui_images};
use anyhow::{Context, Result, ensure};
use image::{RgbaImage, imageops};
use resonance_content::font::{BitmapFont, Glyph, Key, uses_proportional_advance};
use std::{collections::BTreeMap, path::Path};

pub(crate) const PATH: &str = "fonts/dialogue/font.jsonc";

pub(crate) fn cook(source: &Source, output: &Path) -> Result<BitmapFont> {
    let (font, pixels) = atlas(source)?;
    ui_images::write(output, &font.texture, &pixels)?;
    resonance_importer::output::resource(output, &Key::from_entry_path(PATH)?, &font)?;
    Ok(font)
}

/// The dialogue font, battle HUD and equipment marker share this 16-column sheet.
pub(crate) fn latin(source: &Source) -> Result<(RgbaImage, BTreeMap<char, u32>)> {
    let latin = ui_images::read(source, "PAL_FONTB0.TOTEXB_D")?;
    ensure!(
        latin.dimensions() == (768, 1728),
        "unsupported Latin font atlas"
    );
    let mut slots = western_slots(&source.executable)?;
    // Western slots 305 and 306 are blank. Use the Shift-JIS quote cells
    // for the artwork while retaining the Western widths for dialogue.
    slots.insert('‘', 37);
    slots.insert('’', 38);
    Ok((latin, slots))
}

fn western_slots(executable: &pe::Image) -> Result<BTreeMap<char, u32>> {
    let mut slots = BTreeMap::new();
    // This executable table stores Shift-JIS byte pairs, even on the LE port.
    let ascii = executable.slice(0x8ad8a8, 96 * 2)?.as_chunks::<2>().0;
    for (byte, &pair) in (32_u8..127).zip(ascii) {
        let code = u16::from_be_bytes(pair);
        ensure!(
            (0x8140..0x8440).contains(&code) && code & 255 >= 0x40,
            "invalid ASCII font mapping"
        );
        let index = u32::from((code >> 8) - 0x81) * 192 + u32::from((code & 255) - 0x40);
        slots.insert(char::from(byte), index);
    }
    // The Western atlas's extended row follows its ASCII/Shift-JIS section.
    for byte in 128_u8..=255 {
        let bytes = [byte];
        let (text, _, invalid) = encoding_rs::WINDOWS_1252.decode(&bytes);
        if !invalid && text.chars().all(|ch| !ch.is_control()) {
            slots.insert(text.chars().next().unwrap(), u32::from(byte) + 160);
        }
    }
    Ok(slots)
}

/// Steam measures and crops dialogue in the original 48-texel cells (0x57acd0).
/// Menu text continues to use the shared bitmap font's 24-unit advances.
pub(crate) fn glyph_widths(executable: &pe::Image) -> Result<BTreeMap<char, u16>> {
    let widths = executable.slice(0x8ad970, 416)?;
    let mut slots = western_slots(executable)?;
    // 0x57a810 handles the caret before consulting the ASCII table.
    slots.insert('^', 0x81a7 - 0x8140);
    slots
        .into_iter()
        .map(|(character, slot)| {
            let &width = widths
                .get(slot as usize)
                .context("missing Steam dialogue glyph width")?;
            ensure!(
                width <= 48,
                "invalid Steam dialogue width for {character:?}"
            );
            Ok((character, if width == 0 { 24 } else { u16::from(width) }))
        })
        .collect()
}

fn shift_jis(pair: &[u8; 2]) -> Option<char> {
    let (text, _, invalid) = encoding_rs::SHIFT_JIS.decode(pair);
    let mut chars = text.chars();
    let ch = chars.next()?;
    (!invalid && chars.next().is_none()).then_some(ch)
}

pub(crate) fn atlas(source: &Source) -> Result<(BitmapFont, RgbaImage)> {
    let executable = source.executable.as_ref();
    let (latin, slots) = latin(source)?;
    let mut pages = Vec::new();
    for page in 0..20 {
        let pixels = ui_images::read(source, &format!("FONTDATA_PIC{page:03}.TOTEXB_D"))?;
        ensure!(
            pixels.dimensions() == (384, 288),
            "unsupported dialogue font page"
        );
        pages.push(pixels);
    }
    let mut tiles = BTreeMap::new();
    // The first three pages cover Shift-JIS rows 81–83. Pages 3–19
    // resume at row 88 with the first-level kanji from 亜 through 腕.
    for code in (0x8140_u16..0x8440).chain(0x889f..=0x9872) {
        if code & 255 < 0x40 {
            continue;
        }
        if let Some(ch) = shift_jis(&code.to_be_bytes()) {
            let base = if code < 0x8440 { 0x81 } else { 0x85 };
            let page = &pages[usize::from((code >> 8) - base)];
            tiles
                .entry(ch)
                .or_insert((page, u32::from((code & 255) - 0x40)));
        }
    }
    // The final page has three more runs of kanji starting at cell 64.
    // Other entries in the executable table point to placeholder dots.
    let extra = executable.slice(0x8ad6c8, 95 * 2)?.as_chunks::<2>().0;
    for index in (0..30).chain(48..62).chain(80..95) {
        let ch = shift_jis(&extra[index]).context("invalid supplemental kanji mapping")?;
        tiles.entry(ch).or_insert((&pages[19], 64 + index as u32));
    }
    for (character, slot) in slots {
        tiles.insert(character, (&latin, slot));
    }
    const COLUMNS: u32 = 64;
    let width = COLUMNS * 26;
    let height = (tiles.len() as u32).div_ceil(COLUMNS) * 26;
    let mut atlas = RgbaImage::new(width * 2, height * 2);
    imageops::replace(
        &mut atlas,
        &RgbaImage::from_pixel(2, 2, image::Rgba([255; 4])),
        0,
        0,
    );
    let mut glyphs = BTreeMap::new();
    for (index, (character, (page, slot))) in tiles.into_iter().enumerate() {
        let x = index as u32 % COLUMNS * 26 + 1;
        let y = index as u32 / COLUMNS * 26 + 1;
        let cell = page.width() / 16;
        let pixels = imageops::crop_imm(page, slot % 16 * cell, slot / 16 * cell, cell, cell);
        let (left, top) = (i64::from(x * 2), i64::from(y * 2));
        if cell == 48 {
            imageops::replace(&mut atlas, &*pixels, left, top);
        } else {
            let scaled = imageops::resize(&*pixels, 48, 48, imageops::FilterType::Nearest);
            imageops::replace(&mut atlas, &scaled, left, top);
        }
        let advance = if character == ' ' {
            12
        } else if uses_proportional_advance(character) {
            advance(page, slot, cell)
        } else {
            24
        };
        glyphs.insert(
            character,
            Glyph {
                rect: [x, y, 24, 24],
                advance,
            },
        );
    }
    // The full-width mapping for bytes A1–DF starts at table entry one.
    let kana = executable.slice(0x8ad820, 66 * 2)?.as_chunks::<2>().0;
    for (half, pair) in ('\u{ff61}'..='\u{ff9f}').zip(&kana[1..]) {
        let full = shift_jis(pair).context("invalid kana font mapping")?;
        let glyph = glyphs.get(&full).context("missing kana glyph")?.clone();
        glyphs.insert(half, glyph);
    }
    let fallback = glyphs.get(&'□').context("missing fallback glyph")?.clone();
    glyphs.insert(char::REPLACEMENT_CHARACTER, fallback.clone());
    for code in 0x8440u16..=0xfcfc {
        if let Some(ch) = shift_jis(&code.to_be_bytes()) {
            glyphs.entry(ch).or_insert_with(|| fallback.clone());
        }
    }
    let font = BitmapFont {
        texture: "fonts/dialogue/atlas.ktx2".into(),
        width,
        height,
        line_height: 24,
        glyphs,
    };
    font.validate()?;
    Ok((font, atlas))
}

// Measure coverage on the 24-unit layout grid directly from the source alpha.
// At 2x density the original triangle footprint spans four native texels per axis.
fn advance(page: &RgbaImage, slot: u32, cell: u32) -> u32 {
    let left = slot % 16 * cell;
    let top = slot / 16 * cell;
    let covered = |x: u32, y: u32| {
        if cell == 24 {
            return page.get_pixel(left + x, top + y)[3] > 32;
        }
        let mut alpha = 0;
        let mut weight = 0;
        for (dy, wy) in [(-1, 1), (0, 3), (1, 3), (2, 1)] {
            for (dx, wx) in [(-1, 1), (0, 3), (1, 3), (2, 1)] {
                let px = (left + 2 * x).wrapping_add_signed(dx);
                let py = (top + 2 * y).wrapping_add_signed(dy);
                if let Some(pixel) = page.get_pixel_checked(px, py) {
                    alpha += u32::from(pixel[3]) * wx * wy;
                    weight += wx * wy;
                }
            }
        }
        2 * alpha >= 65 * weight
    };
    (0..24)
        .rev()
        .find(|&x| (0..24).any(|y| covered(x, y)))
        .map_or(12, |x| (x + 2).min(24))
}
