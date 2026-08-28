//! Ending overlays, staff roll, background movie and FLAC soundtrack.
use crate::{
    audio_streams, movies, output, package::Package, pe, source::Source, text::Bank, ui_images,
};
use anyhow::{Context, Result, ensure};
use resonance_content::{
    credits::{
        self, Scroll, Style,
        document::{Alignment, Block, Definition, Recording},
    },
    font::UiTexture,
    music,
    resources::NativeBindings,
};
use resonance_importer::{authoring, field_overlays};
use std::{fs, path::Path};

// TOS.exe 0x553002 sets the glyph and newline size. A page break
// advances by the movie height (0x5533a1), including the top margin.
const LINE_HEIGHT: i32 = 21;
const PAGE_HEIGHT: i32 = 720;

fn gap(blocks: &mut Vec<Block>, height: &mut i32, pixels: i32) -> Result<()> {
    *height = height
        .checked_add(pixels)
        .context("credits height overflow")?;
    if pixels != 0 {
        if let Some(Block::Gap { gap }) = blocks.last_mut() {
            *gap = gap.checked_add(pixels).context("credits gap overflow")?;
        } else {
            blocks.push(Block::Gap { gap: pixels });
        }
    }
    Ok(())
}

/// A one-pixel tab retains native inline pixel gaps using the ordinary shared
/// text block format. Literal source tabs retain their 96-pixel advance.
fn compile(text: &str, pictures: &[UiTexture]) -> Result<(Vec<Block>, i32)> {
    let text = text.replace("\r\n", "\n");
    let (mut blocks, mut height) = (Vec::new(), 0i32);
    for raw in text.split_inclusive('\n') {
        let terminated = raw.ends_with('\n');
        let line = raw.strip_suffix('\n').unwrap_or(raw);
        let (mut literal, mut centered, mut picture, mut spacing) =
            (String::new(), false, None, None);
        let mut chars = line.chars().peekable();
        while let Some(character) = chars.next() {
            match character {
                '@' => match chars.next().context("truncated credits control")? {
                    'c' => {
                        ensure!(
                            literal.is_empty() && !centered,
                            "misplaced credits alignment"
                        );
                        centered = true;
                    }
                    's' => {
                        let digits = std::iter::from_fn(|| chars.next_if(char::is_ascii_digit))
                            .collect::<String>();
                        let pixels: usize =
                            digits.parse().context("invalid credits horizontal gap")?;
                        ensure!(pixels <= 4096, "credits horizontal gap exceeds limit");
                        literal.extend(std::iter::repeat_n('\t', pixels));
                    }
                    'f' => {
                        ensure!(
                            literal.is_empty() && chars.peek().is_none(),
                            "misplaced credits page gap"
                        );
                        spacing = Some(PAGE_HEIGHT);
                    }
                    '\\' => {
                        ensure!(literal.is_empty(), "inline credits vertical gap");
                        spacing = Some(
                            chars
                                .by_ref()
                                .collect::<String>()
                                .trim()
                                .parse()
                                .context("invalid credits vertical gap")?,
                        );
                    }
                    'p' => {
                        ensure!(literal.chars().all(|c| c == '\t'), "inline credits picture");
                        picture = Some(
                            chars
                                .by_ref()
                                .collect::<String>()
                                .parse::<usize>()
                                .context("invalid credits picture index")?,
                        );
                    }
                    other => anyhow::bail!("unsupported credits control {other:?}"),
                },
                '\t' => literal.extend(std::iter::repeat_n('\t', 96)),
                c => {
                    ensure!(!c.is_control(), "invalid credits character");
                    literal.push(c);
                }
            }
        }
        if let Some(pixels) = spacing {
            gap(&mut blocks, &mut height, pixels)?;
        } else if let Some(index) = picture {
            let image = pictures
                .get(index)
                .context("credits picture exceeds bank")?;
            let offset_x = if centered {
                (640. - image.width as f32) / 2.
            } else {
                literal.len() as f32
            };
            blocks.push(Block::Image {
                image: image.path.clone(),
                size: [image.width, image.height],
                offset_x,
            });
            gap(&mut blocks, &mut height, image.height.try_into()?)?;
        } else if literal.is_empty() {
            if terminated {
                gap(&mut blocks, &mut height, LINE_HEIGHT)?;
            }
        } else {
            blocks.push(Block::Text {
                lines: vec![literal],
                align: if centered {
                    Alignment::Center
                } else {
                    Alignment::Left
                },
                line_spacing: None,
            });
            height = height
                .checked_add(LINE_HEIGHT)
                .context("credits height overflow")?;
            if !terminated {
                gap(&mut blocks, &mut height, -LINE_HEIGHT)?;
            }
        }
    }
    Ok((blocks, height))
}

fn legacy_music(source: &Source, library: &Path, image: &pe::Image) -> Result<bool> {
    let row = image
        .slice(0x8ad188, 114 * 8)?
        .chunks_exact(8)
        .find(|row| pe::half(row, 0).ok() == Some(42156))
        .context("missing legacy ending music declaration")?;
    let name = image.text(pe::word(row, 4)?)?;
    ensure!(
        pe::half(row, 2)? == 4 && name.eq_ignore_ascii_case("tos_ending.adx"),
        "ending music declaration changed"
    );
    let raw = source.root.join(audio_streams::RAW).join(name);
    let bytes = if source.contains(name)? {
        Some(source.require(name)?)
    } else if raw.is_file() {
        Some(fs::read(raw)?)
    } else {
        None
    };
    let Some(bytes) = bytes else { return Ok(false) };
    let key = music::Key::new("audio/music/tos-ending")?;
    let path = resonance_content::field_audio::document::MUSIC;
    let existing: NativeBindings<music::Definition> = authoring::read_json(library, path)?;
    let mut mappings = existing
        .iter()
        .map(|(id, key)| (id, key.clone()))
        .collect::<std::collections::BTreeMap<_, _>>();
    ensure!(
        mappings
            .insert(42156, key.clone())
            .is_none_or(|previous| previous == key),
        "ending music already has a different owner"
    );
    audio_streams::music(library, &key, &bytes)?;
    output::json(&library.join(path), &NativeBindings::new(mappings)?)?;
    Ok(true)
}

pub(crate) fn cook(source: &Source, library: &Path) -> Result<()> {
    let image = source.executable.as_ref();
    for (address, expected) in [
        (0x552e00, &[0x68, 0x7c, 0x41, 0x87, 0][..]),
        (0x552c32, &[0x8b, 0x49, 4]),
        (0x553543, &[0x68, 0x10, 0x41, 0x87, 0]),
        (0x552e61, &[0xc7, 0x05, 0xc0, 0x85, 0xb1, 0]),
        (0x552e3e, &[0x68, 0x88, 0x41, 0x87, 0]),
    ] {
        ensure!(
            image.slice(address, expected.len())? == expected,
            "ending consumer changed at {address:#x}"
        );
    }
    // The party picture and FIN letters use the script's 1280 × 720 canvas.
    // Their texture dimensions are already in the units of the sprite anchors.
    let artwork = |id: u32| image.text(pe::word(image.slice(0x8adb10 + id * 4, 4)?, 0)?);
    for (id, member) in [(49, "kratos"), (50, "zelos")] {
        let path = format!("ui/ending/party-with-{member}");
        let texture = ui_images::cook(
            source,
            library,
            artwork(id)?,
            &format!("{path}.ktx2"),
            false,
        )?;
        crate::field_overlays::write_single(
            library,
            &format!("{path}.jsonc"),
            texture.path,
            [texture.width, texture.height],
            false,
        )?;
    }
    let bytes = source.require(artwork(51)?)?;
    let fin = Package::parse(&bytes)?;
    let names = ["f", "i", "n", "dot"];
    ensure!(fin.len() == names.len(), "ending FIN image bank changed");
    let mut letters = Vec::new();
    for (index, name) in names.into_iter().enumerate() {
        let texture = ui_images::cook(
            source,
            library,
            fin.reference(index)?.context("missing FIN image")?,
            &format!("ui/ending/fin-{name}.ktx2"),
            false,
        )?;
        letters.push(field_overlays::image(
            texture.path,
            [texture.width, texture.height],
        ));
    }
    output::json(&library.join("ui/ending/fin.jsonc"), &letters)?;
    let bytes = source.require(image.text(0x87417c)?)?;
    let text = Bank::parse(&bytes)?.plain(1, encoding_rs::SHIFT_JIS)?;
    let bytes = source.require(image.text(0x874110)?)?;
    let artwork = Package::parse(&bytes)?;
    let mut pictures = Vec::new();
    for index in 0..artwork.len() {
        pictures.push(ui_images::cook(
            source,
            library,
            artwork.reference(index)?.context("missing credits image")?,
            &format!("ui/credits/picture-{index:02}.ktx2"),
            false,
        )?);
    }
    let (blocks, height_pixels) = compile(&text, &pictures)?;
    let movie = image
        .text(0x874188)?
        .strip_prefix("/MOVIE/")
        .context("ending outside movie directory")?;
    crate::source::validate_name(movie)?;
    ensure!(movie == "TOS_PS2_ED_720P.USM", "unrecognized ending movie");
    let input = source
        .root
        .join(audio_streams::RAW)
        .join("MOVIE")
        .join(movie);
    let background = "ui/credits/background.m1v";
    let music = "ui/credits/credits.flac";
    movies::extract(&input, library, background, music)?;
    let final_hold_ticks = pe::word(image.slice(0x552e67, 4)?, 0)?
        .checked_mul(2)
        .context("ending hold overflow")?;
    let definition = Definition {
        style: Style {
            // Both centering branches use 0x380 (0x553376 and 0x553391).
            movie_column_x: Some(896),
            glyph_size: [LINE_HEIGHT as u16; 2],
            color: [255; 4],
            line_height: LINE_HEIGHT as u16,
            tab_width: 1,
        },
        scroll: Scroll {
            height_pixels,
            // 0x55372b advances height / 10800 - 0.02 pixels per 30 Hz
            // frame. Express that speed in the shared 60 Hz clock.
            speed_divisor_ticks: (2. * f64::from(height_pixels)
                / (f64::from(height_pixels) / 10_800. - 0.02))
                .round() as u32,
            stop_margin_pixels: 960,
        },
        blocks,
        music: Recording {
            path: music.into(),
            sample_rate: None,
        },
        background: Some(background.into()),
        final_hold_ticks,
    };
    output::json(&library.join(credits::document::PATH), &definition)?;
    // This declared legacy ADX is not in the installed sound bank. The USM's
    // recording above is owned by credits, not an invented alias for this ID.
    let legacy = legacy_music(source, library, image)?;
    eprintln!(
        "  Ending: two portraits, four FIN letters, {} credits pictures",
        pictures.len()
    );
    if !legacy {
        eprintln!(
            "  Legacy music 42156 (tos_ending.adx) has no installed recording; credits uses its authored USM soundtrack"
        );
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn staff_controls_keep_columns_pictures_page_gaps_and_text() -> Result<()> {
        let pictures = [UiTexture {
            path: "ui/logo.ktx2".into(),
            width: 100,
            height: 50,
        }];
        let (blocks, height) = compile(
            "@f\r\n@cFirst@s48Second\r\n@\\6\r\n@c@p0\r\nLast",
            &pictures,
        )?;
        assert_eq!(height, 797);
        assert!(
            matches!(&blocks[1], Block::Text { lines, align: Alignment::Center, .. } if lines[0] == format!("First{}Second", "\t".repeat(48)))
        );
        assert!(
            blocks
                .iter()
                .any(|block| matches!(block, Block::Image { offset_x, .. } if *offset_x == 270.))
        );
        assert!(compile("@x", &pictures).is_err());
        assert!(compile("@p1\n", &pictures).is_err());
        Ok(())
    }
}
