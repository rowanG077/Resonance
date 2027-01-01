//! Replace instructions while retaining source branches, events and message data.
use super::{Binary, Script, ScriptContext, actor_coordinates, audio, input, input::RecorderHelp};
use crate::prelude::*;
use std::borrow::Cow;
use symphonia_script::scenario::calls::{self, Argument, SOUNDS};
use symphonia_script::{Op, Program};

type Words = Cow<'static, [u16]>;
type Replacements = Vec<(std::ops::Range<u32>, Words)>;

/// One set of nonoverlapping edits in the original program's word addresses.
pub(super) struct Edits<'a> {
    pub script: &'a Binary,
    changes: Replacements,
}

impl Edits<'_> {
    pub fn insert(&mut self, pc: u32, words: Words) -> Result<()> {
        let end = self
            .script
            .analysis()
            .instruction(pc)
            .context("missing instruction for replacement")?
            .end_pc();
        self.changes.push((pc..end, words));
        Ok(())
    }

    fn correct(&mut self, id: u16) -> Result<()> {
        let analysis = self.script.analysis();
        crate::corrections::scenarios::correct(id, |count, before, after| {
            let defs = &super::definitions()?.definitions;
            let old = defs.assemble_fragment("original field code", before)?;
            let new = defs.assemble_fragment("corrected field code", after)?;
            (!old.is_empty()).require("empty field correction pattern")?;
            let first = self.changes.len();
            for i in analysis
                .instructions()
                .filter(|i| analysis.data[i.offset..].starts_with(&old))
            {
                let words = map_rows(new.as_chunks::<2>().0, |&b| u16::from_be_bytes(b));
                self.changes
                    .push((i.pc..i.pc + old.len() as u32 / 2, words.into()));
            }
            let found = self.changes.len() - first;
            (found == count).require_with(|| {
                format!("field {id} expected {count} sites of {before}, found {found}")
            })
        })
    }
}

pub(super) const RESULT: u16 = 0x20;

pub(super) fn expression_end(program: &Program, argument: &Argument, owner: &str) -> Result<u32> {
    let pc = argument
        .end
        .with_context(|| format!("{owner} has no expression end"))?;
    (program.instruction(pc) == Some((Op::Calculate(0), argument.pc)))
        .require_with(|| format!("{owner} expression is not adjacent to its argument"))?;
    Ok(pc)
}

pub(super) fn literal(value: i32) -> Vec<u16> {
    if (-128..=127).contains(&value) {
        vec![u16::from(value as u8)]
    } else if (0..=65535).contains(&value) {
        vec![0x0300, value as u16]
    } else {
        vec![0x0200, value as u16, (value >> 16) as u16]
    }
}

impl Script {
    /// Resolve operands once in native PC space. Each transform edits only its own
    /// call or argument producers. Relocate executable and message offsets together.
    pub(super) fn prepare(bytes: &[u8], context: ScriptContext) -> Result<(Binary, RecorderHelp)> {
        let script = Binary::decode_utf8(bytes)?;
        let field = context != ScriptContext::Battle;
        let mut selected = SOUNDS.to_vec();
        if field {
            selected.extend(actor_coordinates::NATIVE);
            selected.extend(input::NATIVE);
        }
        let calls = calls::replayable_calls(
            script.analysis(),
            field.then_some(input::SOURCE_VARIABLE_BYTES),
            &selected,
        )?;
        let mut edits = Edits {
            script: &script,
            changes: Vec::new(),
        };
        for call in &calls {
            if SOUNDS.contains(&call.native) {
                audio::patch(call, &mut edits)?;
            } else if actor_coordinates::NATIVE.contains(&call.native) {
                actor_coordinates::patch(call, &mut edits)?;
            }
        }
        let recorder = if field {
            input::patch(context, &calls, &mut edits)?
        } else {
            RecorderHelp::default()
        };
        if let ScriptContext::FieldScene(id) = context {
            edits.correct(id)?;
        }
        let edits = edits.changes;
        let script = if edits.is_empty() {
            script
        } else {
            Self::apply(script, edits, &recorder)?
        };
        Ok((script, recorder))
    }

    fn apply(
        script: Binary,
        mut replacements: Replacements,
        recorder: &RecorderHelp,
    ) -> Result<Binary> {
        // Relocate retained jumps as well as live ones. We no longer
        // need the input analysis once the rewritten script is decoded.
        let mut analysis = script.into_analysis();
        analysis.recover_retained();
        let bytes = &analysis.data;
        let header = analysis.header;
        let end = analysis.code_end();
        // An expression can serve more than one caller. Keep identical edits once.
        replacements.sort_unstable_by_key(|(range, _)| range.start);
        replacements.dedup();
        let mut result = bytes[..header.code_base()].to_vec();
        let mut previous = 0;
        let mut relocations = BTreeMap::new();
        // Copy unchanged stretches as slices. Each replacement retains its entry
        // PC. Targets inside the removed instructions cannot be relocated.
        for (range, code) in replacements {
            (previous <= range.start).require("overlapping script edits")?;
            let last = analysis
                .block(range.start)
                .take_while(|i| i.pc < range.end)
                .last()
                .context("missing edited instruction")?;
            (last.falls_through() && last.end_pc() == range.end)
                .require("script edit crosses a jump, entry point or data")?;
            result.extend_from_slice(&bytes[header.offset(previous)..header.offset(range.start)]);
            let at = (result.len() - header.code_base()) / 2;
            relocations.insert(range.start, (at, range.end, at + code.len()));
            result.extend(code.iter().flat_map(|w| w.to_be_bytes()));
            previous = range.end;
        }
        result.extend_from_slice(&bytes[header.offset(previous)..end]);
        (result.len() - header.code_base() <= 0x20000)
            .require("normalized script exceeds PC range")?;
        let address = |pc: u32| -> Result<u16> {
            let next = match relocations.range(..=pc).next_back() {
                None => pc as usize,
                Some((&start, &(at, _, _))) if start == pc => at,
                Some((_, &(_, until, after))) => {
                    after
                        + pc.checked_sub(until)
                            .context("target inside script replacement")?
                            as usize
                }
            };
            u16::try_from(next).context("normalized script exceeds PC range")
        };
        for instruction in analysis.instructions() {
            if let Some(target) = instruction.target() {
                let at = header.code_base() + 2 * (usize::from(address(instruction.pc)?) + 1);
                result[at..at + 2].copy_from_slice(&address(target)?.to_be_bytes());
            }
        }
        result[2..4].copy_from_slice(&address(u32::from(header.default_pc))?.to_be_bytes());
        for record in analysis.records.iter().filter(|record| record.active()) {
            let pc = u32::from(address(record.pc)?);
            result[record.offset + 8..record.offset + 12].copy_from_slice(&pc.to_be_bytes());
        }
        if header.auxiliary_words != 0 {
            let start = result.len();
            let offset =
                u16::try_from(start / 2).context("normalized script exceeds auxiliary range")?;
            result[4..6].copy_from_slice(&offset.to_be_bytes());
            result.extend_from_slice(&bytes[end..]);
            recorder.localize(&mut result, start, Language::English)?;
        }
        Binary::decode_utf8(&result).context("normalized script")
    }
}
