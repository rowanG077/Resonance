//! Native skit declarations and localized scenarios into independent conversations.
use crate::{pe, script, source::Source, text::Menu};
use anyhow::{Context, Result, ensure};
use resonance_content::skit::{SkitTrigger, document};
use resonance_importer::{
    authoring::read_json,
    output,
    skit_assets::{self, PortraitRequests},
};
use std::{
    collections::{BTreeMap, BTreeSet},
    path::Path,
};
use symphonia_script::{NativeCall, scenario};

mod conditions;
mod selector;

// Definitions and filename arrays have separate extents. Never let an unused
// definition read into its neighbor's physical filename directory.
const TABLES: [(u16, u32, usize, u32, usize); 5] = [
    (1, 0x8af098, 120, 0x8b3cc0, 120),
    (250, 0x8afbd8, 35, 0x8b3ea0, 40),
    (350, 0x8aff20, 20, 0x8b3cbc, 1),
    (600, 0x8b0100, 260, 0x8b3f40, 237),
    (450, 0x8b1960, 94, 0x8b4300, 94),
];

fn title(menu: &Menu<'_>, row: &[u8]) -> Result<String> {
    menu.caption(menu.directory(0x8af05c)?, pe::word(row, 20)?)
}

/// Preserve the final portrait and sound selections when translating titles.
pub(crate) fn titles(source: &Source, library: &Path, stage: &Path) -> Result<()> {
    let menu = source.menu()?;
    let bindings: resonance_content::resources::NativeBindings<document::Definition> =
        read_json(library, document::BINDINGS)?;
    for (id, key) in bindings.iter() {
        let &(first, rows, _, _, _) = TABLES
            .iter()
            .find(|&&(first, _, count, _, _)| {
                (u32::from(first)..u32::from(first) + count as u32).contains(&id)
            })
            .context("skit outside declaration tables")?;
        let row = menu.image.slice(rows + (id - u32::from(first)) * 24, 24)?;
        let mut definition: document::Definition = read_json(library, &key.entry_path())?;
        definition.title = title(&menu, row)?;
        output::resource(stage, key, &definition)?;
    }
    Ok(())
}

pub(crate) fn cook(source: &Source, library: &Path) -> Result<BTreeMap<u32, PortraitRequests>> {
    let menu = source.menu()?;
    let image = menu.image;
    let preview_order = preview_order(image)?;
    let denied = skip_disabled(image)?;
    let mut packages = BTreeMap::new();
    for (first, rows, count, filenames, slots) in TABLES {
        for index in 0..count {
            let row = image.slice(rows + index as u32 * 24, 24)?;
            let id = pe::half(row, 0)?;
            ensure!(
                id == first + index as u16 && pe::half(row, 2)? == 0 && row[17..20] == [0; 3],
                "invalid skit declaration {id}"
            );
            let range = [pe::word(row, 4)? as i32, pe::word(row, 8)? as i32];
            let enabled = range != [-1; 2];
            ensure!(
                pe::half(row, 12)? & !0x3fe == 0 && matches!(row[16], 0 | 255),
                "invalid skit selector {id}"
            );
            let required = enabled || preview_order.contains(&id);
            if index >= slots {
                ensure!(!required, "required skit {id} has no filename");
                continue;
            }
            let filename =
                image.text(pe::word(image.slice(filenames + index as u32 * 4, 4)?, 0)?)?;
            ensure!(
                filename.to_ascii_lowercase().ends_with(".skp"),
                "invalid skit filename {filename}"
            );
            if !source.contains(filename)? {
                ensure!(!required, "required skit {id} is missing: {filename}");
                continue;
            }
            let trigger = match first {
                1 | 250 if enabled => Some(SkitTrigger::Entry),
                600 if enabled => Some(SkitTrigger::Exploration),
                _ => None,
            };
            ensure!(
                packages
                    .insert(id, (filename, row, range, trigger))
                    .is_none(),
                "duplicate skit ID {id}"
            );
        }
    }

    // Viewed predicates can refer to later conversations, so bind every playable
    // package before resolving notification selectors.
    let bindings = skit_assets::bindings(packages.keys().copied())?;
    let notifications = conditions::Notifications::read(library, bindings.clone())?;
    let mut portraits = BTreeMap::new();
    let mut effects = BTreeSet::new();
    for (id, (filename, row, range, trigger)) in packages {
        let key = bindings.target(u32::from(id))?;
        let title = title(&menu, row)?;
        let notification = if let Some(trigger) = trigger {
            let condition = if row[16] == 0 {
                document::Condition::None
            } else {
                notifications
                    .condition(image, id)
                    .with_context(|| format!("skit {id} notification checks"))?
            };
            Some(
                notifications
                    .availability(
                        trigger,
                        range,
                        pe::half(row, 14)? as i16,
                        pe::half(row, 12)?,
                        condition,
                    )
                    .with_context(|| format!("skit {id} notification"))?,
            )
        } else {
            None
        };
        let (path, script) = script::cook(
            source,
            library,
            key.as_str(),
            symphonia_script_compiler::scenario::Context::Skit,
            |source| read(source, filename, id),
        )
        .with_context(|| format!("skit {id}: {filename}"))?;
        for voice in script.arguments(NativeCall::PlayVoice, 0)? {
            ensure!(voice.is_some(), "dynamic skit voice {id}");
        }
        script.effects(&mut effects)?;
        skit_assets::collect_portrait_requests(
            &mut portraits,
            &script.analysis,
            script.messages(),
        )?;
        output::resource(
            library,
            key,
            &document::Definition {
                title,
                script: path,
                allow_skip: !denied.contains(&id),
                order: i32::from(id),
                replay_order: preview_order
                    .iter()
                    .position(|&v| v == id)
                    .map(|v| v as i32),
                notification,
                media: document::Media::default(),
            },
        )?;
    }
    // Skits play effects on demand, but out-of-bank selectors still need named bindings.
    crate::audio_effects::bind_unused(source, library, effects)?;
    output::json(&library.join(document::BINDINGS), &bindings)?;
    Ok(portraits)
}

fn read(source: &Source, filename: &str, id: u16) -> Result<(Vec<u8>, script::TextEncoding)> {
    let (bytes, encoding) = source
        .read_encoded(filename)?
        .context("missing skit package")?;
    let mut program = member(&bytes)?.to_vec();
    if id == 615 {
        // FC_W015 contains an unfinished outer loop whose impossible
        // false exit targets FFFF. Its preceding assignment makes the
        // first condition true; the body has no edge back to this loop.
        // Preserve every PC and the executed body, and admit only the
        // observed code (the digest excludes localized message text).
        let canonical = script::normalize(&program, encoding)?;
        let header = scenario::parse_header(&canonical)?;
        ensure!(
            script::code_digest(&canonical[..header.auxiliary_offset()])
                == "059d0566ce1f6bafc31383806d7e43c7736e34a6df5a1dbbe6b79876d79dbd77",
            "changed skit 615 control flow"
        );
        let at = header.code_base() + 0x111 * 2 + 2;
        program[at..at + 2].copy_from_slice(&0x124u16.to_le_bytes());
    }
    Ok((program, encoding))
}

fn member(bytes: &[u8]) -> Result<&[u8]> {
    ensure!(
        pe::word(bytes, 0)? == 2 && pe::word(bytes, 4)? == 64,
        "unsupported skit package directory"
    );
    let end = pe::word(bytes, 8)? as usize;
    ensure!(
        end >= 64 && end.is_multiple_of(64),
        "invalid skit member boundary"
    );
    let tail = bytes.get(end..).context("skit member exceeds package")?;
    ensure!(
        tail.len() == 64
            && tail[..8] == [1, 0, 0, 0, 0, 0, 0, 0]
            && tail[8..].iter().all(|byte| *byte == 0xfe),
        "invalid skit resource directory"
    );
    bytes.get(64..end).context("truncated skit program")
}

fn preview_order(image: &pe::Image) -> Result<Vec<u16>> {
    let mut order = Vec::new();
    let mut seen = BTreeSet::new();
    for row in image.slice(0x8b4478, 860 * 2)?.as_chunks::<2>().0 {
        let id = pe::half(row, 0)?;
        if id == u16::MAX {
            return Ok(order);
        }
        ensure!(
            (1..=860).contains(&id) && seen.insert(id),
            "invalid skit replay ID {id}"
        );
        order.push(id);
    }
    anyhow::bail!("unterminated skit preview order")
}

fn skip_disabled(image: &pe::Image) -> Result<BTreeSet<u16>> {
    let bytes = image.slice(0x55a02b, 84)?;
    let mut ids = BTreeSet::new();
    for at in (0..72).step_by(8) {
        ensure!(
            bytes[at..at + 2] == [0x81, 0xff],
            "changed skit skip comparison"
        );
        let branch = if at == 64 {
            [0x75, 4]
        } else {
            [0x74, (64 - at) as u8]
        };
        ensure!(bytes[at + 6..at + 8] == branch, "changed skit skip branch");
        ids.insert(u16::try_from(pe::word(bytes, at + 2)?)?);
    }
    Ok(ids)
}
