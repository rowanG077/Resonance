//! Dialogue drawing roles and authored story subtitles in the shared UI format.
use crate::{output, package::Package, pe, source::Source, ui_images};
use anyhow::{Context, Result};
use resonance_content::font::{
    BitmapFont, DialogueArt, MovieSubtitles, SelectionArt, SubtitleCue, SubtitleLine,
};
use std::path::Path;

pub(crate) fn cook(source: &Source, output: &Path) -> Result<()> {
    let bytes = source.require("SYSTEM.PAC")?;
    let package = Package::parse(&bytes)?;
    let names = [
        "ui/dialogue/symbols",
        "ui/dialogue/window-shading",
        "ui/windows/cracked-stone",
        "ui/windows/rough-stone",
        "ui/windows/fine-grain",
        "ui/windows/speckled",
        "ui/windows/small-stones",
        "ui/dialogue/lined-fill",
        "ui/windows/white-fill",
    ];
    let mut textures = Vec::new();
    for (index, name) in names.iter().enumerate() {
        textures.push(ui_images::cook(
            source,
            output,
            package
                .reference(index)?
                .context("missing dialogue image")?,
            &format!("{name}.ktx2"),
            false,
        )?);
    }
    let art = DialogueArt {
        layout: resonance_content::font::DialogueLayout {
            widescreen: true,
            scale: [0.8, 0.8],
            speaker_width: 0.64,
            head_clearance: 2.,
        },
        font: crate::dialogue_font::PATH.into(),
        glyph_widths: crate::dialogue_font::glyph_widths(&source.executable)?,
        textures,
        cursor: ui_images::cook(
            source,
            output,
            "MENUSTYLE2TEX_PIC013.TOTEXB_D",
            "ui/cursors/gold-blade.ktx2",
            true,
        )?,
        selection: SelectionArt {
            mode: 2,
            color: [255; 4],
            row_offsets: [0; 9],
            bob_amplitude: 2.,
            bob_step: 0.1,
        },
    };
    art.validate()?;
    output::json(&output.join(DialogueArt::PATH), &art)
}

pub(crate) fn subtitles(source: &Source, font: &BitmapFont, id: u32) -> Result<MovieSubtitles> {
    let menu = source.menu()?;
    // TOS.exe 0x554335 selects a cue table by movie. The ending uses
    // indices into a per-language frame table (0x55436c) and draws its
    // three lines at y = 603, 630 and 657 on the 720-line canvas.
    let table = menu.word(0x8b4f80 + 4 * id)?;
    let widths = crate::dialogue_font::glyph_widths(&source.executable)?;
    let (text, timing, top, spacing, height) = match id {
        1 => (menu.directory(0x8b4800)?, None, 360., 29., 30),
        8 => (
            menu.directory(0x8b4918)?,
            Some(menu.directory(0x8b4cb4)?),
            603.,
            27.,
            33,
        ),
        _ => anyhow::bail!("no subtitle track for movie {id}"),
    };
    let mut cues = Vec::new();
    for index in 0.. {
        let row = menu.image.slice(table + index * 16, 16)?;
        let frame = pe::word(row, 0)?;
        if frame == u32::MAX {
            break;
        }
        let frame = match timing {
            Some(frames) => menu.word(frames + 4 * frame)?,
            None => frame,
        };
        let mut lines = Vec::new();
        for line in 0..3 {
            let reference = pe::word(row, 4 + line * 4)?;
            let text = menu.caption(text, reference)?;
            if text.is_empty() {
                continue;
            }
            font.validate_text(&text)?;
            // The native centering pass (0x57abeb..0x57acb1) subtracts
            // one pixel per glyph. Actual drawing uses the full advance.
            let width: i32 = text
                .chars()
                .map(|c| i32::from(widths.get(&c).copied().unwrap_or(48)) * 30 / 48 - 1)
                .sum();
            lines.push(SubtitleLine {
                position: [640. - (width / 2) as f32, top + line as f32 * spacing],
                widescreen_glyph_size: Some([30, height]),
                text,
            });
        }
        cues.push(SubtitleCue { frame, lines });
    }
    let track = MovieSubtitles { cues };
    track.validate()?;
    Ok(track)
}
