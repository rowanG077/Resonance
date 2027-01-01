//! Native skit declarations and localized scenarios into independent conversations.
use crate::prelude::*;
use crate::script;
use crate::skit_assets;
use resonance_content::skit::{SkitTrigger, document};
use symphonia_script::scenario;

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
    menu.caption(menu.directory(0x8af05c)?, word(row, 20)?)
}

/// Preserve the final portrait and sound selections when translating titles.
pub(crate) fn titles(job: Import<'_>) -> Result<()> {
    let menu = job.source.menu()?;
    let bindings: NativeBindings<document::Definition> = job.inputs().load(document::BINDINGS)?;
    for (id, key) in bindings.iter() {
        let &(first, rows, _, _, _) = TABLES
            .iter()
            .find(|&&(first, _, count, _, _)| {
                (u32::from(first)..u32::from(first) + count as u32).contains(&id)
            })
            .context("skit outside declaration tables")?;
        let row = menu.image.slice(rows + (id - u32::from(first)) * 24, 24)?;
        let mut definition: document::Definition = job.inputs().entry(key)?;
        definition.title = title(&menu, row)?;
        job.output.publish(key, &definition)?;
    }
    Ok(())
}

pub(crate) fn cook(job: Import<'_>, banks: &mut AudioBindings) -> Result<()> {
    let source = job.source;
    let menu = source.menu()?;
    let image = menu.image;
    let preview_order = preview_order(image)?;
    let denied = skip_disabled(image)?;
    let mut packages = BTreeMap::new();
    for (first, rows, count, filenames, slots) in TABLES {
        for index in 0..count {
            let row = image.slice(rows + index as u32 * 24, 24)?;
            native!(le row; id: u16 @ 0 =>
                id == first + index as u16 && half(row, 2)? == 0 && row[17..20] == [0; 3],
                    "invalid skit declaration {id}");
            let range = [word(row, 4)? as i32, word(row, 8)? as i32];
            let enabled = range != [-1; 2];
            (half(row, 12)? & !0x3fe == 0 && matches!(row[16], 0 | 255))
                .require_with(|| format!("invalid skit selector {id}"))?;
            let required = enabled || preview_order.contains(&id);
            if index >= slots {
                (!required).require_with(|| format!("required skit {id} has no filename"))?;
                continue;
            }
            native!(pe image; filename: pointer @ filenames + index as u32 * 4 =>
                extension(filename, "skp"),
                    "invalid skit filename {filename}");
            if !source.contains(filename)? {
                (!required)
                    .require_with(|| format!("required skit {id} is missing: {filename}"))?;
                continue;
            }
            let trigger = match first {
                1 | 250 if enabled => Some(SkitTrigger::Entry),
                600 if enabled => Some(SkitTrigger::Exploration),
                _ => None,
            };
            declare!(packages, id => (filename, row, range, trigger), "duplicate skit ID {id}");
        }
    }

    // Viewed predicates can refer to later conversations, so bind every playable
    // package before resolving notification selectors.
    let bindings = skit_assets::bindings(packages.keys().copied())?;
    let notifications = conditions::Notifications::read(job.output, bindings.clone())?;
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
                        half(row, 14)? as i16,
                        half(row, 12)?,
                        condition,
                    )
                    .with_context(|| format!("skit {id} notification"))?,
            )
        } else {
            None
        };
        let (path, script) = script::cook(
            job,
            key.as_str(),
            symphonia_script::compiler::scenario::Context::Skit,
            |source| read(source, filename, id),
        )
        .with_context(|| format!("skit {id}: {filename}"))?;
        effects.extend(script.skit_effects(id)?);
        job.output.publish(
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
                speed: 1.,
            },
        )?;
    }
    // Skits play effects on demand, but out-of-bank selectors still need named bindings.
    crate::audio_effects::bind_unused(job, &mut banks.sounds, &effects)?;
    job.output.save(document::BINDINGS, &bindings)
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
        native!(header = scenario::parse_header(&canonical)? =>
            script::code_digest(&canonical[..header.auxiliary_offset()])
                == "059d0566ce1f6bafc31383806d7e43c7736e34a6df5a1dbbe6b79876d79dbd77",
            "changed skit 615 control flow");
        let at = header.code_base() + 0x111 * 2 + 2;
        program[at..at + 2].copy_from_slice(&0x124u16.to_le_bytes());
    }
    Ok((program, encoding))
}

fn member(bytes: &[u8]) -> Result<&[u8]> {
    (word(bytes, 0)? == 2 && word(bytes, 4)? == 64)
        .require("unsupported skit package directory")?;
    native!(le bytes; end: offset @ 8 =>
        end >= 64 && end.is_multiple_of(64), "invalid skit member boundary");
    native!(tail = lookup!(bytes[end..] => "skit member exceeds package")? =>
        tail.len() == 64 && tail[..8] == [1, 0, 0, 0, 0, 0, 0, 0]
            && tail[8..].iter().all(|byte| *byte == 0xfe),
        "invalid skit resource directory");
    lookup!(bytes[64..end] => "truncated skit program")
}

fn preview_order(image: &PeImage) -> Result<Vec<u16>> {
    let mut order = Vec::new();
    let mut seen = BTreeSet::new();
    for row in image.rows::<2>(0x8b4478, 860)? {
        let id = half(row, 0)?;
        if id == u16::MAX {
            return Ok(order);
        }
        ((1..=860).contains(&id) && seen.insert(id))
            .require_with(|| format!("invalid skit replay ID {id}"))?;
        order.push(id);
    }
    bail!("unterminated skit preview order")
}

fn skip_disabled(image: &PeImage) -> Result<BTreeSet<u16>> {
    let bytes = image.slice(0x55a02b, 84)?;
    read_table((0..72).step_by(8), |at| {
        (bytes[at..at + 2] == [0x81, 0xff]).require("changed skit skip comparison")?;
        let branch = if at == 64 {
            [0x75, 4]
        } else {
            [0x74, (64 - at) as u8]
        };
        (bytes[at + 6..at + 8] == branch).require("changed skit skip branch")?;
        Ok(u16::try_from(word(bytes, at + 2)?)?)
    })
}
