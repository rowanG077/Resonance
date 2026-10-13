//! Recognize complete, straight-line clears of reviewed reusable flag banks.
//! Slots describe storage, without assigning a quest meaning to each bit.
use super::Definitions;
use std::collections::BTreeMap;
use symphonia_script::{scenario::Analysis, semantics::NativeRegistry};

#[derive(Clone, Copy)]
pub(super) struct Slot {
    pub base: i32,
    pub index: i32,
}

pub(super) fn analyze(
    analysis: &Analysis,
    labels: &BTreeMap<usize, String>,
    registry: &NativeRegistry,
    definitions: &Definitions,
) -> BTreeMap<u32, Slot> {
    let mut result = BTreeMap::new();
    let Some(clear) = registry.get_by_name("clear_event_bit") else {
        return result;
    };
    for first in analysis.instructions.values() {
        let base = first.operand;
        // World entry documents these three 50-bit reusable banks. A declared
        // family such as Darkness's five Shadows does not establish this shape.
        if !matches!(base, 150 | 1700 | 1800)
            || definitions.name("story::StoryFlagBase", base).is_none()
        {
            continue;
        }
        let mut line = super::straight_line(analysis, labels, first.pc);
        let slots = (0..50)
            .map(|index| {
                let push = line.next()?;
                let calc = line.next()?;
                let arg = line.next()?;
                let call = line.next()?;
                (matches!(push.encoding.mnemonic, "push.s16" | "push.u16" | "push.s32")
                    && push.operand == base + index
                    && calc.encoding.mnemonic == "calc"
                    && calc.operand == 0
                    && arg.encoding.mnemonic == "arg"
                    && call.encoding.mnemonic == "proc"
                    && call.operand == i32::from(clear.opcode))
                .then_some((call.pc, Slot { base, index }))
            })
            .collect::<Option<Vec<_>>>();
        if let Some(slots) = slots {
            result.extend(slots);
        }
    }
    result
}
