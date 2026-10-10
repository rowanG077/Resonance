//! Effects of the actual closed original skit program, never assumed host purity.
use super::{Error, expressions::Expressions};
use crate::{
    NativeCall, Op,
    message::{Expression, Message, Token},
    scenario,
    semantics::NativeRegistry,
};
use std::collections::{BTreeMap, BTreeSet};
type Writes = BTreeSet<u16>;

pub(super) struct Effects {
    pub shared: Option<Writes>,
    pub calls: BTreeMap<u32, Writes>,
    subroutines: BTreeMap<u32, Option<Writes>>,
    pub entries: BTreeMap<u32, BTreeMap<u16, u8>>,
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
        let registry = NativeRegistry::gqseaf();
        let blocks: BTreeMap<_, _> = blocks.iter().map(|block| (block.start_pc, block)).collect();
        // No inferred memory value can establish a child target or message index.
        // Only the existing value/argument evaluator and literal expression copies do.
        let mut arguments = BTreeMap::new();
        for block in blocks.values() {
            let mut state = Expressions::default();
            for &pc in &block.instruction_pcs {
                state.forget(None);
                let op = analysis.instructions[&pc].operation()?;
                if let Op::Native(opcode) = op {
                    if let Some(signature) = registry.get(opcode) {
                        if let Some(args) = state.arguments(signature.arguments.len()) {
                            arguments.insert(pc, args);
                        }
                    }
                }
                state.step(op, registry);
            }
        }
        let mut calls = BTreeMap::new();
        let mut spawns = BTreeMap::new();
        for &pc in analysis.instructions.keys() {
            let Op::Native(op) = analysis.instructions[&pc].operation()? else {
                continue;
            };
            if let Some(writes) = arguments
                .get(&pc)
                .and_then(|args| message_effect(op, args, messages))
            {
                calls.insert(pc, writes);
            }
            if op == NativeCall::SpawnEvent as u8 {
                spawns.insert(
                    pc,
                    arguments
                        .get(&pc)
                        .and_then(|args| args.first())
                        .copied()
                        .flatten()
                        .and_then(|key| u32::try_from(key).ok())
                        .map(|key| {
                            analysis
                                .records
                                .iter()
                                .find(|r| r.kind == 2 && r.key == key && r.active())
                                .map(|r| r.pc)
                        }),
                );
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
                    state.step_with_effects(op, registry, effect);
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
        let subroutines = analysis
            .instructions
            .keys()
            .filter_map(|&pc| {
                let Op::Call(target) = analysis.instructions[&pc].operation().ok()? else {
                    return None;
                };
                Some((pc, summarize(target)))
            })
            .collect();
        calls.extend(known);
        if shared.is_some() {
            for &pc in analysis.instructions.keys() {
                if analysis.instructions[&pc].operation()?
                    == Op::Native(NativeCall::YieldCommand as u8)
                {
                    calls.insert(pc, Writes::new());
                }
            }
        }
        let mut result = Self {
            shared,
            calls,
            subroutines,
            entries: BTreeMap::new(),
        };
        result.entries = result.memory_entries(analysis, &blocks, registry)?;
        Ok(result)
    }

    fn memory_entries(
        &self,
        analysis: &scenario::Analysis,
        blocks: &BTreeMap<u32, &scenario::BasicBlock>,
        registry: &NativeRegistry,
    ) -> Result<BTreeMap<u32, BTreeMap<u16, u8>>, Error> {
        let mut outgoing = BTreeMap::<u32, BTreeMap<u16, u8>>::new();
        let mut entries = BTreeMap::new();
        let mut pending = analysis.roots.clone();
        while let Some(pc) = pending.pop_first() {
            let Some(block) = blocks.get(&pc) else {
                continue;
            };
            let mut parents = blocks
                .values()
                .filter(|parent| parent.successors.contains(&pc))
                .filter_map(|parent| outgoing.get(&parent.start_pc));
            let mut memory = if analysis.roots.contains(&pc) {
                BTreeMap::new() // Every event can start independently with unknown memory.
            } else if let Some(first) = parents.next() {
                first.clone()
            } else {
                continue;
            };
            for parent in parents {
                memory.retain(|address, value| parent.get(address) == Some(value));
            }
            if entries.get(&pc) == Some(&memory) && outgoing.contains_key(&pc) {
                continue;
            }
            entries.insert(pc, memory.clone());
            // Stacks are deliberately not inferred across a control-flow edge.
            let mut state = Expressions::with_memory(memory);
            for &pc in &block.instruction_pcs {
                self.step(
                    &mut state,
                    analysis.instructions[&pc].operation()?,
                    pc,
                    registry,
                );
            }
            let memory = state.memory().clone();
            if outgoing.get(&pc) != Some(&memory) {
                outgoing.insert(pc, memory);
                pending.extend(&block.successors);
            }
        }
        Ok(entries)
    }

    pub fn step(&self, state: &mut Expressions, op: Op, pc: u32, registry: &NativeRegistry) {
        state.forget(self.shared.as_ref());
        match op {
            Op::Jump(_) | Op::BranchFalse(_) => {}
            // Both edges are conservative: even entering the helper retains
            // only bytes that its complete reachable execution cannot write.
            Op::Call(_) => state.forget(self.subroutines.get(&pc).and_then(Option::as_ref)),
            _ => state.step_with_effects(op, registry, self.calls.get(&pc)),
        }
    }
}
