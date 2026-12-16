//! Conservative expression values; no initial event-memory values are assumed.
use crate::{
    NativeCall, Op, Program, Width, scenario,
    semantics::{self, NativeRegistry},
};
use std::collections::{BTreeMap, BTreeSet};

/// Unknown operands cannot prove a resource identity. Assignment only reads
/// its right operand; division by zero never establishes a resource identity.
fn binary(op: u8, left: Slot, right: Slot) -> Option<Value> {
    if op == 0x10 {
        return right.value;
    }
    let right = right.scalar()?;
    if matches!(op, 0x14 | 0x15 | 0x34 | 0x35) && right == 0 {
        return None;
    }
    semantics::calculator_binary_value(op, left.scalar()?, right).map(Value::Scalar)
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Value {
    Scalar(i32),
    Asset,
}

// Named cells survive a control-flow merge only if all their bytes agree on
// the same cell boundaries. The program's asset table covers every named key.
#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum Byte {
    Scalar(u8),
    Asset(Width, u8),
}
pub(super) type Memory = BTreeMap<u16, Byte>;

#[derive(Clone, Copy)]
enum Reference {
    Immediate,
    Memory(u16, Width),
    Unknown,
}

#[derive(Clone, Copy)]
struct Slot {
    value: Option<Value>,
    reference: Reference,
}

impl Slot {
    // A value arriving from another block may carry an event-memory reference.
    const UNKNOWN: Self = Self {
        value: None,
        reference: Reference::Unknown,
    };

    fn scalar(self) -> Option<i32> {
        match self.value? {
            Value::Scalar(value) => Some(value),
            Value::Asset => None,
        }
    }
}

#[derive(Clone, Default)]
pub(super) struct Expressions {
    values: Vec<Slot>,
    arguments: Vec<Slot>,
    result: Option<Slot>,
    // Block-local writes only; missing initial bytes and unproved edges stay unknown.
    memory: Memory,
    writes: BTreeSet<u16>,
    unknown_writes: bool,
}

impl Expressions {
    pub(super) fn with_memory(memory: Memory) -> Self {
        Self {
            memory,
            ..Self::default()
        }
    }

    pub(super) fn memory(&self) -> &Memory {
        &self.memory
    }

    fn load(&self, reference: Reference) -> Option<Value> {
        let Reference::Memory(offset, width) = reference else {
            return None;
        };
        let byte = |i: usize| self.memory.get(&offset.checked_add(i as u16)?).copied();
        let mut value = match byte(0)? {
            Byte::Scalar(part) => u32::from(part),
            Byte::Asset(size, 0) if size == width => {
                return (1..width.bytes())
                    .all(|i| byte(i) == Some(Byte::Asset(width, i as u8)))
                    .then_some(Value::Asset);
            }
            _ => return None,
        };
        for i in 1..width.bytes() {
            let Byte::Scalar(part) = byte(i)? else {
                return None;
            };
            value = (value << 8) | u32::from(part);
        }
        Some(Value::Scalar(match width {
            Width::S8 => i32::from(value as i8),
            Width::S16 => i32::from(value as i16),
            Width::S32 => value as i32,
        }))
    }

    fn store(&mut self, slot: Slot) {
        let memory = &mut self.memory;
        match slot.reference {
            Reference::Immediate => {}
            Reference::Unknown => {
                memory.clear();
                self.unknown_writes = true;
            }
            Reference::Memory(offset, width) => {
                for byte in 0..width.bytes() {
                    let Some(address) = offset.checked_add(byte as u16) else {
                        memory.clear();
                        self.unknown_writes = true;
                        return;
                    };
                    self.writes.insert(address);
                    let part = match slot.value {
                        Some(Value::Scalar(value)) => {
                            Byte::Scalar(value.to_be_bytes()[4 - width.bytes() + byte])
                        }
                        Some(Value::Asset) => Byte::Asset(width, byte as u8),
                        None => {
                            memory.remove(&address);
                            continue;
                        }
                    };
                    memory.insert(address, part);
                }
            }
        }
    }

    pub(super) fn writes(&self) -> Option<&BTreeSet<u16>> {
        (!self.unknown_writes).then_some(&self.writes)
    }

    pub(super) fn forget(&mut self, writes: Option<&BTreeSet<u16>>) {
        match writes {
            Some(writes) => self.memory.retain(|address, _| !writes.contains(address)),
            None => self.memory.clear(),
        }
    }

    pub(super) fn arguments(&self, count: usize) -> Option<Vec<Option<i32>>> {
        let start = self.arguments.len().checked_sub(count)?;
        Some(
            self.arguments[start..]
                .iter()
                .map(|slot| slot.scalar())
                .collect(),
        )
    }

    pub(super) fn named_argument(&self, count: usize, index: usize) -> bool {
        self.arguments
            .len()
            .checked_sub(count)
            .and_then(|start| self.arguments.get(start + index))
            .is_some_and(|slot| slot.value == Some(Value::Asset))
    }

    pub(super) fn step(&mut self, op: Op, registry: &NativeRegistry) {
        self.step_with_effects(op, registry, None);
    }

    pub(super) fn step_with_effects(
        &mut self,
        op: Op,
        registry: &NativeRegistry,
        effects: Option<&BTreeSet<u16>>,
    ) {
        match op {
            Op::Asset(_) => self.values.push(Slot {
                value: Some(Value::Asset),
                reference: Reference::Immediate,
            }),
            Op::Push(value) => self.values.push(Slot {
                value: Some(Value::Scalar(value)),
                reference: Reference::Immediate,
            }),
            Op::Load(offset, width) => {
                let reference = Reference::Memory(offset, width);
                self.values.push(Slot {
                    value: self.load(reference),
                    reference,
                });
            }
            Op::Argument => self.arguments.push(self.result.unwrap_or(Slot::UNKNOWN)),
            Op::Calculate(0) => self.result = self.values.pop(),
            Op::Calculate(op @ 1..=8) => {
                if let Some(mut slot) = self.values.pop() {
                    let changed = slot.scalar().map(|value| {
                        Value::Scalar(match op {
                            1 | 3 => value.wrapping_add(1),
                            2 | 4 => value.wrapping_sub(1),
                            5 => value.wrapping_neg(),
                            6 => value,
                            7 => !value,
                            8 => i32::from(value == 0),
                            _ => unreachable!(),
                        })
                    });
                    if op <= 4 {
                        self.store(Slot {
                            value: changed,
                            ..slot
                        });
                    }
                    if op > 2 {
                        slot.value = changed;
                    }
                    self.values.push(slot);
                }
            }
            Op::Calculate(op) => {
                let right = self.values.pop();
                let left = self.values.pop();
                let (Some(mut left), Some(right)) = (left, right) else {
                    self.values.push(Slot::UNKNOWN);
                    return;
                };
                left.value = if op == 0x0f {
                    match left.reference {
                        Reference::Immediate => left.value,
                        Reference::Unknown => None,
                        Reference::Memory(offset, width) => {
                            left.reference = right
                                .scalar()
                                .and_then(|index| {
                                    u16::try_from(
                                        i64::from(offset) + i64::from(index) * width.bytes() as i64,
                                    )
                                    .ok()
                                })
                                .map_or(Reference::Unknown, |offset| {
                                    Reference::Memory(offset, width)
                                });
                            self.load(left.reference)
                        }
                    }
                } else {
                    binary(op, left, right)
                };
                if (0x10..=0x1a).contains(&op) {
                    self.store(left);
                }
                self.values.push(left);
            }
            Op::Native(op) => {
                let Some(signature) = registry.get(op) else {
                    *self = Self::default();
                    self.unknown_writes = true;
                    return;
                };
                let arguments = self
                    .arguments(signature.arguments.len())
                    .unwrap_or_default();
                let declared = signature.memory_effect(&arguments).map(|words| {
                    words
                        .iter()
                        .flat_map(|offset| (0..4).filter_map(|byte| offset.checked_add(byte)))
                        .collect::<BTreeSet<_>>()
                });
                if let Some(writes) = effects.or(declared.as_ref()) {
                    self.forget(Some(writes));
                    self.writes.extend(writes);
                } else {
                    self.memory.clear();
                    self.unknown_writes = true;
                }
                // The portrait loader returns the selected resource unchanged.
                // Preserve this identity through the actual argument/value stacks.
                let returned = if op == NativeCall::LoadPortrait as u8 {
                    self.arguments.last().and_then(|slot| slot.value)
                } else {
                    None
                };
                self.arguments.truncate(
                    self.arguments
                        .len()
                        .saturating_sub(signature.arguments.len()),
                );
                match signature.returns_value {
                    Some(true) => {
                        self.store(Slot {
                            value: returned,
                            reference: Reference::Memory(0x20, Width::S32),
                        });
                        self.values.push(Slot {
                            value: returned,
                            reference: Reference::Immediate,
                        });
                    }
                    Some(false) => {}
                    None => self.values.clear(),
                }
                self.result = None;
            }
            // This analysis only observes decoded scenario programs. Authored
            // operations do not expose scenario stack or memory facts.
            _ => {
                *self = Self::default();
            }
        }
    }
}

struct Flow {
    incoming: BTreeMap<u32, BTreeSet<u32>>,
    entries: BTreeSet<u32>,
}

impl Flow {
    fn read(analysis: &scenario::Analysis) -> Self {
        let mut incoming = BTreeMap::<_, BTreeSet<_>>::new();
        for (&pc, instruction) in analysis.instructions.iter() {
            for target in instruction.successors() {
                incoming.entry(target).or_default().insert(pc);
            }
        }
        Self {
            incoming,
            entries: analysis.roots.clone(),
        }
    }

    fn covers(&self, entry: u32, runs: &[Run]) -> bool {
        let visited: BTreeSet<_> = runs
            .iter()
            .flat_map(|r| r.visited.iter().copied())
            .collect();
        visited.iter().all(|pc| {
            *pc == entry
                || (!self.entries.contains(pc)
                    && self
                        .incoming
                        .get(pc)
                        .is_none_or(|sources| sources.is_subset(&visited)))
        })
    }
}

#[derive(Clone, Copy)]
enum Stop {
    Argument(u32, i32),
    Return(u32),
}

struct Run {
    stop: Stop,
    visited: BTreeSet<u32>,
    expressions: Expressions,
}

/// Execute only a finite, pure lookup continuation. Unknown branches, native
/// effects and cyclic paths cannot establish a resource declaration.
fn run(
    program: &Program,
    registry: &NativeRegistry,
    mut pc: u32,
    mut expressions: Expressions,
    query: Option<(u32, i32)>,
    call: NativeCall,
) -> Option<Run> {
    const LOOKUP_INSTRUCTIONS: usize = 512;
    // SelectPartyMember also copies its return value to this event-memory word.
    const PARTY_QUERY_RESULT: u16 = 0x20;
    let mut visited = BTreeSet::new();
    let stop = loop {
        if !visited.insert(pc) || visited.len() > LOOKUP_INSTRUCTIONS {
            return None;
        }
        let (op, next) = program.instruction(pc)?;
        match op {
            Op::Jump(target) => {
                pc = target;
                continue;
            }
            Op::BranchFalse(target) => {
                pc = if expressions.result?.scalar()? == 0 {
                    target
                } else {
                    next
                };
                continue;
            }
            Op::Call(_) | Op::End => return None,
            Op::Return => {
                if !expressions.values.is_empty() || !expressions.arguments.is_empty() {
                    return None;
                }
                break Stop::Return(pc);
            }
            Op::Native(opcode) => {
                if let Some((query_pc, member)) = query
                    && query_pc == pc
                    && opcode == NativeCall::SelectPartyMember as u8
                    && expressions.arguments(1)? == [Some(-1)]
                {
                    expressions.step(op, registry);
                    expressions.values.last_mut()?.value = Some(Value::Scalar(member));
                    expressions.store(Slot {
                        reference: Reference::Memory(PARTY_QUERY_RESULT, Width::S32),
                        value: Some(Value::Scalar(member)),
                    });
                } else if opcode == call as u8 {
                    break Stop::Argument(pc, expressions.arguments(1)?[0]?);
                } else {
                    return None;
                }
            }
            Op::Calculate(opcode) => {
                if expressions.values.len() < usize::from(semantics::calculator(opcode)?.inputs) {
                    return None;
                }
                expressions.step(op, registry);
            }
            _ => expressions.step(op, registry),
        }
        pc = next;
    };
    Some(Run {
        stop,
        visited,
        expressions,
    })
}

fn argument_values(runs: &[Run]) -> Option<BTreeMap<u32, BTreeSet<i32>>> {
    let mut values = BTreeMap::<_, BTreeSet<_>>::new();
    for run in runs {
        let Stop::Argument(pc, value) = run.stop else {
            return None;
        };
        values.entry(pc).or_default().insert(value);
    }
    Some(values)
}

/// A playable party query has nine possible results. This is the valid party
/// contract, not an assumption about arbitrary or corrupt event memory. Every
/// result must traverse a complete lookup to a call or the same balanced return.
/// No map name, resource ID, local address or lookup output is prescribed.
pub fn finite_arguments(
    program: &Program,
    analysis: &scenario::Analysis,
    call: NativeCall,
) -> BTreeMap<u32, BTreeSet<i32>> {
    let registry = NativeRegistry::gqseaf();
    let flow = Flow::read(analysis);
    let mut output = BTreeMap::new();
    for &entry in analysis.instructions.keys() {
        if !matches!(program.instruction(entry), Some((Op::Load(..), _))) {
            continue;
        }
        let mut at = entry;
        let mut setup = [(0, Op::End); 5];
        for instruction in &mut setup {
            let Some((op, next)) = program.instruction(at) else {
                break;
            };
            *instruction = (at, op);
            at = next;
        }
        let [
            (_, Op::Load(..)),
            (_, Op::Push(-1)),
            (_, Op::Calculate(0)),
            (_, Op::Argument),
            (query, Op::Native(op)),
        ] = setup
        else {
            continue;
        };
        if op != NativeCall::SelectPartyMember as u8 {
            continue;
        }
        let runs = (1..=9)
            .map(|member| {
                run(
                    program,
                    registry,
                    entry,
                    Expressions::default(),
                    Some((query, member)),
                    call,
                )
            })
            .collect::<Option<Vec<_>>>();
        let Some(runs) = runs else {
            continue;
        };
        if !flow.covers(entry, &runs) {
            continue;
        }
        if let Some(values) = argument_values(&runs) {
            output.extend(values);
            continue;
        }
        let Stop::Return(return_pc) = runs[0].stop else {
            continue;
        };
        if !runs
            .iter()
            .all(|r| matches!(r.stop, Stop::Return(pc) if pc == return_pc))
        {
            continue;
        }
        // Only actual calls to this pure helper may use its output. An extra
        // branch/event entry at the return continuation would bypass the lookup.
        for &caller in analysis.instructions.keys() {
            let (op, next) = program.instruction(caller).unwrap();
            if op != Op::Call(entry)
                || flow.entries.contains(&next)
                || flow
                    .incoming
                    .get(&next)
                    .is_none_or(|sources| sources.len() != 1 || !sources.contains(&caller))
            {
                continue;
            }
            let callers = runs
                .iter()
                .map(|r| run(program, registry, next, r.expressions.clone(), None, call))
                .collect::<Option<Vec<_>>>();
            if let Some(callers) = callers
                && flow.covers(next, &callers)
                && let Some(values) = argument_values(&callers)
            {
                output.extend(values);
            }
        }
    }
    output
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn portrait_identity_survives_indexed_store_but_not_unproved_native_writes() {
        fn argument(state: &mut Expressions, registry: &NativeRegistry, value: i32) {
            for op in [Op::Push(value), Op::Calculate(0), Op::Argument] {
                state.step(op, registry);
            }
        }
        fn portrait(state: &mut Expressions, registry: &NativeRegistry) -> Option<i32> {
            for index in 0..13 {
                if index == 1 {
                    for op in [
                        Op::Load(0x100, Width::S32),
                        Op::Push(2),
                        Op::Calculate(0x0f),
                        Op::Calculate(0),
                        Op::Argument,
                    ] {
                        state.step(op, registry);
                    }
                } else {
                    argument(state, registry, 0);
                }
            }
            let resource = state.arguments(13).unwrap()[1];
            state.step(Op::Native(NativeCall::CreatePortrait as u8), registry);
            resource
        }
        let registry = NativeRegistry::gqseaf();
        let mut state = Expressions::default();
        assert_eq!(state.load(Reference::Memory(0x108, Width::S32)), None);
        for op in [
            Op::Load(0x100, Width::S32),
            Op::Push(2),
            Op::Calculate(0x0f),
        ] {
            state.step(op, registry);
        }
        argument(&mut state, registry, 0xd0000);
        for op in [
            Op::Native(NativeCall::LoadPortrait as u8),
            Op::Calculate(0x10),
            Op::Calculate(0),
        ] {
            state.step(op, registry);
        }
        argument(&mut state, registry, 1);
        argument(&mut state, registry, 0xd0000);
        state.step(Op::Native(NativeCall::YieldCommand as u8), registry);
        assert_eq!(portrait(&mut state, registry), Some(0xd0000));
        // Completing a choice overwrites the result slot, invalidating overlapping values.
        state.store(Slot {
            value: Some(Value::Scalar(7)),
            reference: Reference::Memory(0x23, Width::S32),
        });
        for value in [0, 1, 2, 0, 0] {
            argument(&mut state, registry, value);
        }
        state.step(Op::Native(NativeCall::ShowChoice as u8), registry);
        assert_eq!(state.load(Reference::Memory(0x23, Width::S32)), None);
        assert_eq!(portrait(&mut state, registry), Some(0xd0000));
        for op in [
            Op::Asset(0),
            Op::Calculate(0),
            Op::Argument,
            Op::Native(NativeCall::LoadPortrait as u8),
            Op::Calculate(0),
        ] {
            state.step(op, registry);
        }
        let result = Reference::Memory(0x20, Width::S32);
        assert_eq!(state.load(result), Some(Value::Asset));
        argument(&mut state, registry, 0);
        state.step(Op::Native(NativeCall::SpawnEvent as u8), registry);
        assert_eq!(state.load(result), None);
        assert_eq!(portrait(&mut state, registry), None);
        assert_eq!(portrait(&mut Expressions::default(), registry), None);
    }
}
