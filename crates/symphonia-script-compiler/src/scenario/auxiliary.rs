//! Readable auxiliary text and the byte-offset tables that reference it.
use super::{Context, Definitions, MessageIdentityUse};
use crate::Diagnostic;
use std::collections::{BTreeMap, BTreeSet};
use symphonia_script::{message, scenario::Analysis};

pub(super) type Data = BTreeMap<usize, (usize, String)>;

#[derive(Default)]
pub(super) struct Plan {
    pub imports: BTreeSet<String>,
    pub identities: Vec<MessageIdentityUse>,
    pub controls: usize,
    pub promoted_controls: usize,
}

pub(super) fn prepare(
    bytes: &[u8],
    auxiliary: usize,
    analysis: &Analysis,
    labels: &mut BTreeMap<usize, String>,
    data: &mut Data,
    source: (&Definitions, Context),
) -> Result<Plan, Diagnostic> {
    let (definitions, context) = source;
    let mut plan = Plan::default();
    let Some(region) = bytes.get(auxiliary..) else {
        return Ok(plan);
    };
    let Ok(Some(table)) = message::offset_table(region) else {
        return Ok(plan);
    };
    let table_end = auxiliary + table.entry_bytes * table.offsets.len();
    // Don't reinterpret executable bytes or another declared structure as a table.
    if analysis.overlaps_code(auxiliary..table_end)
        || labels.range(auxiliary + 1..table_end).next().is_some()
        || data
            .iter()
            .any(|(&start, (size, _))| start < table_end && start + size > auxiliary)
        || table
            .offsets
            .iter()
            .any(|&target| analysis.overlaps_code(auxiliary + target..auxiliary + target + 1))
    {
        return Ok(plan);
    }
    let Some(base) = labels.get(&auxiliary).cloned() else {
        return Ok(plan);
    };
    for (index, &target) in table.offsets.iter().enumerate() {
        let label = labels
            .entry(auxiliary + target)
            .or_insert_with(|| format!("aux_{index:04X}"));
        data.insert(
            auxiliary + index * table.entry_bytes,
            (
                table.entry_bytes,
                format!("relative{}({label}, {base});", table.entry_bytes * 8),
            ),
        );
    }
    let boundaries: BTreeSet<_> = labels
        .keys()
        .chain(data.keys())
        .copied()
        .chain(analysis.instructions.values().map(|i| i.offset))
        .collect();
    let ranges = message::source_ranges(region, &table);
    for range in ranges.text {
        let mut start = auxiliary + range.start;
        let end = auxiliary + range.end;
        // Keep literal formatting controls visible as bytes, between text runs.
        let cuts: BTreeSet<_> = boundaries
            .range(start + 1..end)
            .copied()
            .chain((start..end).filter(|&at| {
                bytes[at].is_ascii_control() && !matches!(bytes[at], b'\n' | b'\r' | b'\t')
            }))
            .chain([end])
            .collect();
        for stop in cuts {
            if start < stop && !analysis.overlaps_code(start..stop) {
                let raw = &bytes[start..stop];
                let (decoded, _, errors) = encoding_rs::SHIFT_JIS.decode(raw);
                let (encoded, _, unrepresentable) = encoding_rs::SHIFT_JIS.encode(&decoded);
                if !errors && !unrepresentable && encoded.as_ref() == raw {
                    data.entry(start).or_insert_with(|| {
                        (
                            stop - start,
                            format!("sjis({});", crate::format::quote(&decoded)),
                        )
                    });
                }
            }
            start = if stop < end
                && bytes[stop].is_ascii_control()
                && !matches!(bytes[stop], b'\n' | b'\r' | b'\t')
            {
                stop + 1
            } else {
                stop
            };
        }
    }
    let mut cache = BTreeMap::new();
    for range in ranges.controls {
        plan.controls += 1;
        let start = auxiliary + range.bytes.start;
        let end = auxiliary + range.bytes.end;
        if analysis.overlaps_code(start..end) || boundaries.range(start + 1..end).next().is_some() {
            continue;
        }
        definitions.require("scenario::MessageControl")?;
        let raw = &bytes[start + 1..end];
        let expression = match cache.entry((range.opcode, raw)) {
            std::collections::btree_map::Entry::Occupied(entry) => entry.into_mut(),
            std::collections::btree_map::Entry::Vacant(entry) => entry.insert(
                super::decode::message_expression(raw, range.opcode, definitions, context)?,
            ),
        };
        let Some(expression) = expression else {
            continue;
        };
        plan.promoted_controls += 1;
        plan.imports.extend(expression.imports.iter().cloned());
        let control = if let Some(name) =
            definitions.name("scenario::MessageControl", i32::from(range.opcode))
        {
            plan.imports.insert("scenario".into());
            name.to_owned()
        } else {
            range.opcode.to_string()
        };
        data.entry(start).or_insert_with(|| {
            (
                end - start,
                format!("message_control({control}, {});", expression.text),
            )
        });
        plan.identities
            .extend(expression.identities.iter().map(|id| MessageIdentityUse {
                byte_offset: start + 1 + id.pc as usize * 2,
                control: range.opcode,
                native: id.native.clone(),
                parameter: id.parameter.clone(),
                domain: id.domain.clone(),
                value: id.value,
                symbolic: id.symbolic,
                partial_mask: id.partial_mask,
            }));
    }
    Ok(plan)
}
