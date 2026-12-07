//! Authored journal entries wrapped to the 640 × 480 reading panel.
use crate::prelude::*;
use resonance_content::{
    font::{BitmapFont, wraps_by_word},
    library::Mappings,
    menu_data::{
        MenuSpan, MenuText, SYNOPSIS_COUNT, SYNOPSIS_MONTHS, SYNOPSIS_PATH, SynopsisData,
        SynopsisEntry, SynopsisLine, SynopsisLocation, document::unique_name,
    },
    overworld::World,
};

pub(crate) fn cook(source: &Source, output: &Path, font: &BitmapFont) -> Result<()> {
    let source = source.menu()?;
    output.save(SYNOPSIS_PATH, &read(&source, font)?)
}

fn read(source: &Menu<'_>, font: &BitmapFont) -> Result<SynopsisData> {
    // Each fixed-width row contains text indices for the selected
    // language directory. A zero alternate index means no alternate text.
    let text = source.directory(0x8b5cdc)?;
    // Two events with the same English text can have distinct translations.
    // Keep every saved event separate and derive its key from English once.
    let english = source.word(0x8b5cdc + Language::English.slot() * 4)?;
    let mut entries = BTreeMap::new();
    let mappings = read_table(
        source
            .image
            .rows::<24>(0x8b5d00, SYNOPSIS_COUNT)?
            .iter()
            .enumerate(),
        |(event, row)| -> Result<_> {
            requirements!("unsupported Steam synopsis record flags" => half(row, 0)? == 0);
            let id = half(row, 2)?;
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
                let index = word(row, offset)?;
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
            let title = word(row, 8)?;
            let key = unique_name(&source.caption(english, title)?, &entries);
            let entry = SynopsisEntry {
                heading: source.caption(text, word(row, 4)?)?,
                title: source.caption(text, title)?,
                location,
                text: base,
                updates,
            };
            entries.insert(key.clone(), entry);
            Ok((event as u32, key))
        },
    )?;
    let months = source.directory(0x8b5cac)?;
    let document = SynopsisData {
        mappings: Mappings::new(mappings)?,
        entries,
        months: read_table(SYNOPSIS_MONTHS.into_iter().enumerate(), |(index, key)| {
            Ok((key.to_owned(), source.caption(months, index as u32)?))
        })?,
    };
    document.validate()?;
    Ok(document)
}

fn wrap(text: &str, font: &BitmapFont) -> Result<Vec<SynopsisLine>> {
    let chars = read_rows(text.chars(), |ch| {
        let width = if ch.is_control() {
            0
        } else {
            lookup!(font.glyphs[&ch] => "missing synopsis glyph {ch:?}")?.advance
        };
        Ok((ch, width))
    })?;
    let mut lines = Vec::new();
    let mut at = 0;
    while at < chars.len() {
        let start = at;
        let mut x = 24;
        let mut color = 9;
        let mut spans = Vec::new();
        while let Some(&(ch, width)) = chars.get(at) {
            if ch.is_control() {
                at += 1;
                if ch == '\n' {
                    break;
                }
                if ch == '\u{c}' {
                    let &(code, _) = lookup!(chars[at] => "missing journal color")?;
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
            match spans.last_mut() {
                Some(MenuSpan::Text { text, color: last }) if *last == color => text.push(ch),
                _ => spans.push(MenuSpan::Text {
                    text: ch.to_string(),
                    color,
                }),
            }
            x += if ch == ' ' { 12 } else { width };
            at += 1;
        }
        ensure!(at > start, "journal word exceeds the reading panel");
        lines.push(SynopsisLine::try_from(MenuText { lines: vec![spans] })?);
    }
    if lines.is_empty() {
        lines.push(SynopsisLine::try_from(MenuText::default())?);
    }
    Ok(lines)
}
