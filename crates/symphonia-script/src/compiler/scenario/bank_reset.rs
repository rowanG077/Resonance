//! Recognize complete, straight-line clears of reviewed reusable flag banks.
//! Slots describe storage, without assigning a quest meaning to each bit.
use super::Definitions;
use crate::{
    NativeCall,
    scenario::{Analysis, Encoding},
};
use std::collections::BTreeMap;
use symphonia_constants::StoryFlagBase;

#[derive(Clone, Copy)]
pub(super) struct Slot {
    pub base: i32,
    pub index: i32,
}

pub(super) fn analyze(
    analysis: &Analysis,
    labels: &super::Labels,
    definitions: &Definitions,
) -> BTreeMap<u32, Slot> {
    let mut result = BTreeMap::new();
    for first in analysis.instructions() {
        let base = first.operand;
        // World entry documents these three 50-bit reusable banks. A declared
        // family such as Darkness's five Shadows does not establish this shape.
        if !matches!(base, 150 | 1700 | 1800)
            || definitions
                .name(StoryFlagBase::SCRIPT_DOMAIN, base)
                .is_none()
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
                (matches!(
                    push.encoding,
                    Encoding::Push16 | Encoding::PushU16 | Encoding::Push32
                ) && push.operand == base + index
                    && calc.encoding == Encoding::Calc
                    && calc.operand == 0
                    && arg.encoding == Encoding::Argument
                    && call.encoding == Encoding::Native
                    && call.operand == i32::from(NativeCall::ClearEventBit as u8))
                .then_some((call.pc, Slot { base, index }))
            })
            .collect::<Option<Vec<_>>>();
        if let Some(slots) = slots {
            result.extend(slots);
        }
    }
    result
}
