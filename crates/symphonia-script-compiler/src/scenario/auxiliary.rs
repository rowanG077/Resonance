//! Readable auxiliary text and the byte-offset tables that reference it.
use super::{Context, Definitions, MessageIdentityUse};
use crate::{
    Diagnostic,
    format::quote_bytes,
    syntax::{self, Cursor},
};
use std::{
    collections::{BTreeMap, BTreeSet},
    fmt::Write,
};
use symphonia_script::{message, scenario::Analysis};

pub(super) type Data = BTreeMap<usize, (usize, String)>;

#[derive(Default)]
pub(super) struct Plan {
    pub table: String,
    pub end: usize,
    pub count: usize,
    pub imports: BTreeSet<String>,
    pub identities: Vec<MessageIdentityUse>,
    pub controls: usize,
    pub promoted_controls: usize,
}

pub(super) fn line_name(index: usize) -> String {
    format!("line_{index:04}")
}

fn append_text(parts: &mut Vec<String>, text: &[u8], encoding: message::TextEncoding) {
    // Break long exchanges at page boundaries, keeping each page editable.
    if text.len() > 100 {
        parts.extend(
            text.split_inclusive(|&byte| byte == 0x0c)
                .map(|chunk| quote_bytes(chunk, encoding)),
        );
    } else if !text.is_empty() {
        parts.push(quote_bytes(text, encoding));
    }
}

pub(super) fn prepare(
    bytes: &[u8],
    auxiliary: usize,
    analysis: &Analysis,
    labels: &BTreeMap<usize, String>,
    data: &Data,
    source: (&Definitions, Context),
) -> Result<Plan, Diagnostic> {
    let Some(region) = bytes.get(auxiliary..) else {
        return Ok(Plan::default());
    };
    render(region, auxiliary, analysis.text_encoding, source, |end| {
        // Never consume an instruction, branch target or another declared structure.
        labels.contains_key(&auxiliary)
            && !analysis.overlaps_code(auxiliary..end)
            && labels.range(auxiliary + 1..end).next().is_none()
            && !data
                .iter()
                .any(|(&start, (size, _))| start < end && start + size > auxiliary)
    })
}

/// Render an alternate UTF-8 table for a previously lifted scenario. Check the
/// complete table independently so the caller only needs to lift the code once.
pub fn decompile_utf8_messages(
    region: &[u8],
    definitions: &Definitions,
    context: Context,
) -> Result<(String, BTreeSet<String>), Diagnostic> {
    let plan = render(
        region,
        0,
        message::TextEncoding::Utf8,
        (definitions, context),
        |_| true,
    )?;
    if plan.count == 0 || region[plan.end..].iter().any(|&b| b != 0) {
        return Err(super::error(
            "expected a message table followed by zero padding",
        ));
    }
    let mut table = plan.table;
    if plan.end < region.len() {
        writeln!(
            table,
            "data {{\n    zeros({});\n}}",
            region.len() - plan.end
        )
        .unwrap();
    }
    let tokens = syntax::lex("messages", &table)?;
    let restored =
        super::encode::assemble_messages(Cursor::new(&tokens), definitions, Some(&plan.imports))?;
    if restored != region {
        return Err(super::error("decompiled messages differ from input"));
    }
    Ok((table, plan.imports))
}

fn render(
    region: &[u8],
    auxiliary: usize,
    encoding: message::TextEncoding,
    source: (&Definitions, Context),
    allowed: impl FnOnce(usize) -> bool,
) -> Result<Plan, Diagnostic> {
    let (definitions, context) = source;
    let mut plan = Plan::default();
    let Ok(Some(table)) = message::offset_table(region) else {
        return Ok(plan);
    };
    let ranges = message::source_ranges_with_encoding(region, &table, encoding);
    // Keep trailing alignment and unrelated data outside the final message.
    // Only search after its control expressions, which may contain NULs.
    let last = *table.offsets.last().unwrap();
    let tail = ranges
        .controls
        .last()
        .map_or(last, |r| last.max(r.bytes.end));
    let end = region[tail..]
        .iter()
        .position(|&b| b == 0)
        .map_or(region.len(), |i| tail + i + 1);
    let absolute_end = auxiliary + end;
    if !allowed(absolute_end) {
        return Ok(plan);
    }
    let mut controls = BTreeMap::new();
    let mut cache = BTreeMap::new();
    for range in ranges.controls {
        plan.controls += 1;
        let start = auxiliary + range.bytes.start;
        definitions.require("scenario::MessageControl")?;
        let raw = &region[range.bytes.start + 1..range.bytes.end];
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
        controls.insert(
            range.bytes.start,
            (
                range.bytes.end,
                format!("message_control({control}, {})", expression.text),
            ),
        );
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
    plan.count = table.offsets.len();
    plan.end = absolute_end;
    writeln!(plan.table, "messages{} {{", table.entry_bytes * 8).unwrap();
    for (index, &start) in table.offsets.iter().enumerate() {
        let stop = table.offsets.get(index + 1).copied().unwrap_or(end);
        if index == 0 || table.offsets[index - 1] != start {
            plan.table.push_str("    ");
        }
        write!(plan.table, "{} = ", line_name(index)).unwrap();
        if start == stop {
            continue; // An alias shares the next entry's body.
        }
        let mut cursor = start;
        let mut parts = Vec::new();
        for (&at, (next, control)) in controls.range(start..stop) {
            append_text(&mut parts, &region[cursor..at], encoding);
            parts.push(control.clone());
            cursor = *next;
        }
        append_text(&mut parts, &region[cursor..stop], encoding);
        let column = plan.table.rsplit('\n').next().unwrap().len();
        write_message_parts(&mut plan.table, column, parts.iter().map(String::as_str));
        plan.table.push_str(";\n");
    }
    plan.table.push_str("}\n");
    Ok(plan)
}

/// Append the literals and controls of a single message after its slot label.
/// The decompiler and installers that edit messages use the same line wrapping.
pub fn write_message_parts<'a>(
    out: &mut String,
    mut column: usize,
    parts: impl IntoIterator<Item = &'a str>,
) {
    for (i, part) in parts.into_iter().enumerate() {
        if i != 0 {
            if column + 3 + part.len() > 128 {
                out.push_str("\n        + ");
                column = 10;
            } else {
                out.push_str(" + ");
                column += 3;
            }
        }
        out.push_str(part);
        column += part.len();
    }
}
