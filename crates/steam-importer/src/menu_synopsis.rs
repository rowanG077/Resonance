//! Authored journal entries wrapped to the 640 × 480 reading panel.
use crate::{Language, output, pe, source::Source, text::Menu};
use anyhow::{Context, Result, ensure};
use resonance_content::{
    font::{BitmapFont, wraps_by_word},
    library::Mappings,
    menu_data::{
        SYNOPSIS_COUNT, SYNOPSIS_MONTHS, SYNOPSIS_PATH, SynopsisData, SynopsisEntry, SynopsisLine,
        SynopsisLocation, SynopsisSpan, document::unique_name,
    },
    overworld::World,
};
use std::{collections::BTreeMap, path::Path};

pub(crate) fn cook(source: &Source, output: &Path, font: &BitmapFont) -> Result<()> {
    let source = source.menu()?;
    output::json(&output.join(SYNOPSIS_PATH), &read(&source, font)?)
}

fn read(source: &Menu<'_>, font: &BitmapFont) -> Result<SynopsisData> {
    // 0x538e6e reads the shared-width rows; 0x53995a resolves their text indices
    // through the selected language directory. Zero alternate indices are absent.
    let text = source.directory(0x8b5cdc)?;
    // Two events with the same English text can have distinct translations.
    // Keep every saved event separate and derive its key from English once.
    let english = source.word(0x8b5cdc + Language::English.slot() * 4)?;
    let mut entries = BTreeMap::new();
    let mappings = source
        .image
        .slice(0x8b5d00, SYNOPSIS_COUNT * 24)?
        .chunks_exact(24)
        .enumerate()
        .map(|(event, row)| -> Result<_> {
            ensure!(
                pe::half(row, 0)? == 0,
                "unsupported Steam synopsis record flags"
            );
            let id = pe::half(row, 2)?;
            let location = if id < 0x152 {
                let (world, table) = if id < 0x100 {
                    (World::Sylvarant, 0x8b7700)
                } else {
                    (World::TetheAlla, 0x8b7ed0)
                };
                let local = u32::from(id & 255);
                let point = if local == 0 {
                    None
                } else {
                    let address = table + local * 20;
                    let point = [
                        source.word(address)? as i32,
                        source.word(address + 4)? as i32,
                    ];
                    ensure!(!point.contains(&-1), "missing synopsis map location");
                    // The common synopsis map is 256 x 192, smaller than the
                    // ordinary world-map menu's 384 x 288 drawing canvas.
                    Some([(point[0] / 300).try_into()?, (point[1] / 300).try_into()?])
                };
                Some(SynopsisLocation { world, point })
            } else {
                None
            };
            let body = |offset| -> Result<Option<Vec<SynopsisLine>>> {
                let index = pe::word(row, offset)?;
                (index != 0)
                    .then(|| wrap(&source.caption(text, index)?, font))
                    .transpose()
            };
            let base = body(12)?.unwrap_or_default();
            let mut updates = BTreeMap::new();
            for (state, offset) in [(2, 16), (3, 20)] {
                if let Some(lines) = body(offset)? {
                    // Even a verbatim English update may change in translation.
                    updates.insert(state, lines);
                }
            }
            let title = pe::word(row, 8)?;
            let key = unique_name(&source.caption(english, title)?, &entries);
            let entry = SynopsisEntry {
                heading: source.caption(text, pe::word(row, 4)?)?,
                title: source.caption(text, title)?,
                location,
                text: base,
                updates,
            };
            entries.insert(key.clone(), entry);
            Ok((event as u32, key))
        })
        .collect::<Result<_>>()?;
    let months = source.directory(0x8b5cac)?;
    let document = SynopsisData {
        mappings: Mappings::new(mappings)?,
        entries,
        months: SYNOPSIS_MONTHS
            .into_iter()
            .enumerate()
            .map(|(index, key)| Ok((key.to_owned(), source.caption(months, index as u32)?)))
            .collect::<Result<_>>()?,
    };
    document.validate()?;
    Ok(document)
}

fn wrap(text: &str, font: &BitmapFont) -> Result<Vec<SynopsisLine>> {
    let mut chars = Vec::new();
    for ch in text.chars() {
        let width = if ch.is_control() {
            0
        } else {
            font.glyphs
                .get(&ch)
                .with_context(|| format!("missing synopsis glyph {ch:?}"))?
                .advance
        };
        chars.push((ch, width));
    }
    let mut lines = Vec::new();
    let mut at = 0;
    while at < chars.len() {
        let start = at;
        let mut x = 24;
        let mut color = 9;
        let mut spans: Vec<SynopsisSpan> = Vec::new();
        while let Some(&(ch, width)) = chars.get(at) {
            if ch.is_control() {
                at += 1;
                if ch == '\n' {
                    break;
                }
                if ch == '\u{c}' {
                    let &(code, _) = chars.get(at).context("missing journal color")?;
                    ensure!(
                        u32::from(code) <= 10,
                        "invalid journal color {}",
                        u32::from(code)
                    );
                    color = code as u8;
                    at += 1;
                }
                continue;
            }
            let overflows = if wraps_by_word(ch) {
                let word = chars[at..]
                    .iter()
                    .take_while(|&&(c, _)| (c == '\u{a0}' || !c.is_whitespace()) && !c.is_control())
                    .map(|&(_, width)| width)
                    .sum::<u32>();
                x + word > 604 && !matches!(ch, '.' | ',')
            } else {
                x + 24 > 604 && !matches!(ch, '、' | '。')
            };
            if overflows {
                break;
            }
            if spans.last().is_none_or(|span| span.color != color) {
                spans.push(SynopsisSpan {
                    text: String::new(),
                    color,
                });
            }
            spans.last_mut().unwrap().text.push(ch);
            x += if ch == ' ' { 12 } else { width };
            at += 1;
        }
        ensure!(at > start, "journal word exceeds the reading panel");
        lines.push(SynopsisLine(spans));
    }
    if lines.is_empty() {
        lines.push(SynopsisLine(Vec::new()));
    }
    Ok(lines)
}
