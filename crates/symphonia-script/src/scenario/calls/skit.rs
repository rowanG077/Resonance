//! Effects of the actual closed original skit program, never assumed host purity.
use super::{
    Error,
    expressions::{Expressions, Memory},
};
use crate::{
    NativeCall, Op,
    message::{Expression, Message, Token},
    scenario,
    semantics::NativeProcedure,
};
use std::collections::{BTreeMap, BTreeSet};
type Writes = BTreeSet<u16>;

pub(super) struct Effects {
    pub shared: Option<Writes>,
    pub calls: BTreeMap<u32, Writes>,
    subroutines: BTreeMap<u32, Option<Writes>>,
    pub entries: BTreeMap<u32, Memory>,
}
fn pure(expression: &Expression) -> bool {
    match expression {
        Expression::Constant(_) | Expression::State { .. } => true,
        Expression::Calculate {
            operator,
            arguments,
        } => {
            crate::semantics::calculator(*operator).is_some_and(|spec| !spec.writes_reference)
                && arguments.iter().all(pure)
        }
        // Even a read-only host query writes the VM return cache.
        Expression::Call { .. } => false,
    }
}
fn message_effect(op: u8, args: &[Option<i32>], messages: &[Message]) -> Option<Writes> {
    let positions: &[usize] = match op {
        op if op == NativeCall::ConfigureDialogue as u8 => &[6, 7],
        op if op == NativeCall::SetSkitSubtitle as u8 => &[2],
        _ => return None,
    };
    positions
        .iter()
        .all(|&position| {
            args.get(position)
                .copied()
                .flatten()
                .and_then(|id| usize::try_from(id).ok())
                .and_then(|id| messages.get(id))
                .is_some_and(|message| {
                    message.tokens.iter().all(|token| match token {
                        Token::Control { expression, .. } => pure(expression),
                        _ => true,
                    })
                })
        })
        .then(Writes::new)
}

impl Effects {
    pub fn read(
        analysis: &scenario::Analysis,
        messages: &[Message],
        blocks: &[scenario::BasicBlock],
    ) -> Result<Self, Error> {
        let blocks: BTreeMap<_, _> = blocks.iter().map(|block| (block.start_pc, block)).collect();
        // No inferred memory value can establish a child target or message index.
        // Only the existing value/argument evaluator and literal expression copies do.
        let mut calls = BTreeMap::new();
        let mut spawns = BTreeMap::new();
        let mut yields = Vec::new();
        let mut helpers = Vec::new();
        let mut state = Expressions::default();
        let mut end = 0;
        for (&pc, instruction) in analysis.instructions.iter() {
            if let Some(block) = blocks.get(&pc) {
                state = Expressions::default();
                end = block.end_pc;
            }
            // Retained instructions outside the executable blocks still count
            // as potential effects, with no established argument stack.
            state.forget(None);
            let op = instruction.operation()?;
            if let Op::Call(target) = op {
                helpers.push((pc, target));
            }
            if let Op::Native(opcode) = op {
                let args = NativeProcedure::get(opcode)
                    .filter(|_| pc < end)
                    .and_then(|signature| state.arguments(signature.arguments.len()));
                if let Some(writes) = args
                    .as_deref()
                    .and_then(|args| message_effect(opcode, args, messages))
                {
                    calls.insert(pc, writes);
                }
                if opcode == NativeCall::YieldCommand as u8 {
                    yields.push(pc);
                }
                if opcode == NativeCall::SpawnEvent as u8 {
                    let key = args
                        .as_ref()
                        .and_then(|v| v.first())
                        .copied()
                        .flatten()
                        .and_then(|k| u32::try_from(k).ok());
                    spawns.insert(
                        pc,
                        key.map(|key| {
                            analysis
                                .records
                                .iter()
                                .find(|r| r.kind == 2 && r.key == key)
                                .map(|r| r.pc)
                        }),
                    );
                }
            }
            if pc < end {
                state.step(op);
            }
        }
        let summarize = |entry: u32| -> Option<Writes> {
            let mut pending = vec![entry];
            let mut visited = BTreeSet::new();
            let mut writes = Writes::new();
            while let Some(entry) = pending.pop() {
                if !visited.insert(entry) {
                    continue;
                }
                let block = blocks.get(&entry)?;
                pending.extend(&block.successors);
                let mut state = Expressions::default();
                for &pc in &block.instruction_pcs {
                    // Address proofs cannot depend on values another task may change.
                    state.forget(None);
                    let op = analysis.instructions[&pc].operation().ok()?;
                    let empty = Writes::new();
                    let effect = match op {
                        Op::Jump(_) | Op::Call(_) | Op::BranchFalse(_) | Op::Return | Op::End => {
                            continue;
                        }
                        Op::Native(op) if op == NativeCall::SpawnEvent as u8 => {
                            if let Some(target) = spawns.get(&pc).copied().flatten()? {
                                pending.push(target);
                            }
                            Some(&empty)
                        }
                        // The actual wait callback has no direct memory writes;
                        // all possible concurrent child writes are summarized here.
                        Op::Native(op) if op == NativeCall::YieldCommand as u8 => Some(&empty),
                        _ => calls.get(&pc),
                    };
                    state.step_with_effects(op, effect);
                }
                writes.extend(state.writes()?);
            }
            Some(writes)
        };
        let mut shared = Some(Writes::new());
        let mut known = BTreeMap::new();
        for (&pc, target) in &spawns {
            let writes = match target {
                Some(Some(entry)) => summarize(*entry),
                Some(None) => Some(Writes::new()), // Actual native missing-event result: zero handle.
                None => None,
            };
            match writes {
                Some(writes) => {
                    if let Some(shared) = &mut shared {
                        shared.extend(&writes);
                    }
                    known.insert(pc, writes);
                }
                None => shared = None,
            }
        }
        let subroutines = helpers
            .into_iter()
            .map(|(pc, target)| (pc, summarize(target)))
            .collect();
        calls.extend(known);
        if shared.is_some() {
            calls.extend(yields.into_iter().map(|pc| (pc, Writes::new())))
        }
        let mut result = Self {
            shared,
            calls,
            subroutines,
            entries: BTreeMap::new(),
        };
        result.entries =
            scenario::BasicBlock::memory_entries(&blocks, &analysis.roots, |block, memory| {
                let mut state = Expressions::with_memory(memory);
                for &pc in &block.instruction_pcs {
                    result.step(&mut state, analysis.instructions[&pc].executable(), pc);
                }
                state.into_memory()
            });
        Ok(result)
    }

    pub fn step(&self, state: &mut Expressions, op: Op, pc: u32) {
        state.forget(self.shared.as_ref());
        match op {
            Op::Jump(_) | Op::BranchFalse(_) => {}
            // Both edges are conservative: even entering the helper retains
            // only bytes that its complete reachable execution cannot write.
            Op::Call(_) => state.forget(self.subroutines.get(&pc).and_then(Option::as_ref)),
            _ => state.step_with_effects(op, self.calls.get(&pc)),
        }
    }
}
