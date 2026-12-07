//! Conservative expression values; no initial event-memory values are assumed.
pub(super) mod replay;
use crate::{
    NativeCall, Op, Program, Width, scenario,
    semantics::{self, NativeProcedure},
};
use std::collections::{BTreeMap, BTreeSet};

/// Unknown operands cannot prove a resource identity. Assignment only reads
/// its right operand; division by zero never establishes a resource identity.
fn binary(op: u8, left: &Slot, right: &Slot) -> Option<Value> {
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

#[derive(Clone)]
struct Slot {
    source: Option<Box<replay::Argument>>,
    value: Option<Value>,
    reference: Reference,
}

impl Slot {
    // A value arriving from another block may carry an event-memory reference.
    const UNKNOWN: Self = Self {
        source: None,
        value: None,
        reference: Reference::Unknown,
    };

    fn immediate(value: Option<Value>) -> Self {
        Self {
            source: None,
            value,
            reference: Reference::Immediate,
        }
    }

    fn scalar(&self) -> Option<i32> {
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

    pub(super) fn into_memory(self) -> Memory {
        self.memory
    }

    fn load(&self, offset: u16, width: Width) -> Slot {
        Slot {
            source: None,
            reference: Reference::Memory(offset, width),
            value: self.read(offset, width),
        }
    }

    fn read(&self, offset: u16, width: Width) -> Option<Value> {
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

    fn invalidate(&mut self) {
        self.memory.clear();
        self.unknown_writes = true;
    }

    fn store(&mut self, reference: Reference, value: Option<Value>) {
        let (offset, width) = match reference {
            Reference::Immediate => return,
            Reference::Unknown => return self.invalidate(),
            Reference::Memory(offset, width) => (offset, width),
        };
        for byte in 0..width.bytes() {
            let Some(address) = offset.checked_add(byte as u16) else {
                return self.invalidate();
            };
            self.writes.insert(address);
            let part = match value {
                Some(Value::Scalar(value)) => {
                    Byte::Scalar(value.to_be_bytes()[4 - width.bytes() + byte])
                }
                Some(Value::Asset) => Byte::Asset(width, byte as u8),
                None => {
                    self.memory.remove(&address);
                    continue;
                }
            };
            self.memory.insert(address, part);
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

    fn args(&self, count: usize) -> Option<&[Slot]> {
        let start = self.arguments.len().checked_sub(count)?;
        Some(&self.arguments[start..])
    }

    pub(super) fn arguments(&self, count: usize) -> Option<Vec<Option<i32>>> {
        Some(self.args(count)?.iter().map(|slot| slot.scalar()).collect())
    }

    pub(super) fn named_argument(&self, count: usize, index: usize) -> bool {
        self.args(count)
            .and_then(|args| args.get(index))
            .is_some_and(|s| s.value == Some(Value::Asset))
    }

    fn calculate(&mut self, op: u8) -> Option<Slot> {
        let right = self.values.pop();
        if op == 0 {
            self.result = right;
            return None;
        }
        let spec = semantics::calculator(op);
        if let Some(spec) = spec
            && spec.inputs == 1
        {
            let mut slot = right?;
            let changed = slot
                .scalar()
                .and_then(|x| semantics::calculator_unary_value(op, x))
                .map(Value::Scalar);
            if spec.writes_reference {
                self.store(slot.reference, changed);
            }
            if spec.form != semantics::OperatorForm::Postfix {
                slot.value = changed;
            }
            return Some(slot);
        }
        let Some((mut left, right)) = self.values.pop().zip(right) else {
            return Some(Slot::UNKNOWN);
        };
        if op == 0x0f {
            return Some(match left.reference {
                Reference::Immediate => left,
                Reference::Unknown => Slot::UNKNOWN,
                Reference::Memory(offset, width) => right
                    .scalar()
                    .and_then(|index| width.indexed(offset, index))
                    .map_or(Slot::UNKNOWN, |address| self.load(address, width)),
            });
        }
        left.value = binary(op, &left, &right);
        if spec.is_some_and(|s| s.writes_reference) {
            self.store(left.reference, left.value);
        }
        Some(left)
    }

    fn native(
        &mut self,
        op: u8,
        effects: Option<&BTreeSet<u16>>,
        answer: Option<i32>,
    ) -> Option<Slot> {
        let Some(signature) = NativeProcedure::get(op) else {
            *self = Self::default();
            self.invalidate();
            return None;
        };
        let count = signature.arguments.len();
        if let Some(writes) = effects {
            self.forget(Some(writes));
            self.writes.extend(writes);
        } else if let Some(words) =
            signature.memory_effect(&self.arguments(count).unwrap_or_default())
        {
            for &word in words {
                for byte in (0..4).filter_map(|i| word.checked_add(i)) {
                    self.memory.remove(&byte);
                    self.writes.insert(byte);
                }
            }
        } else {
            self.invalidate();
        }
        // LoadPortrait returns the selected resource unchanged. Finite party
        // queries supply a scalar answer. Other results remain unknown.
        let returned = if op == NativeCall::LoadPortrait as u8 {
            self.arguments.last().and_then(|slot| slot.value)
        } else {
            answer.map(Value::Scalar)
        };
        self.arguments
            .truncate(self.arguments.len().saturating_sub(count));
        self.result = None;
        match signature.returns_value {
            Some(true) => {
                self.store(Reference::Memory(0x20, Width::S32), returned);
                Some(Slot::immediate(returned))
            }
            Some(false) => None,
            None => {
                self.values.clear();
                None
            }
        }
    }

    pub(super) fn step(&mut self, op: Op) {
        self.step_with_effects(op, None);
    }

    pub(super) fn step_with_effects(&mut self, op: Op, effects: Option<&BTreeSet<u16>>) {
        if let Some(value) = self.execute(op, effects) {
            self.values.push(value);
        }
    }

    // Return the pushed value separately so a replay pass can annotate that
    // exact slot, without inferring stack changes from the native signature.
    fn execute(&mut self, op: Op, effects: Option<&BTreeSet<u16>>) -> Option<Slot> {
        match op {
            Op::Asset(_) => Some(Slot::immediate(Some(Value::Asset))),
            Op::Push(value) => Some(Slot::immediate(Some(Value::Scalar(value)))),
            Op::Load(offset, width) => Some(self.load(offset, width)),
            Op::Argument => {
                self.arguments
                    .push(self.result.clone().unwrap_or(Slot::UNKNOWN));
                None
            }
            Op::Calculate(op) => self.calculate(op),
            Op::Native(op) => self.native(op, effects, None),
            // Authored operations do not expose scenario stack or memory facts.
            _ => {
                *self = Self::default();
                None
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

#[derive(Clone, Copy, PartialEq, Eq)]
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
    mut pc: u32,
    mut expressions: Expressions,
    query: Option<(u32, i32)>,
    call: NativeCall,
) -> Option<Run> {
    const LOOKUP_INSTRUCTIONS: usize = 512;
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
                pc = if expressions.result.as_ref()?.scalar()? == 0 {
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
                    && expressions.args(1)?[0].scalar() == Some(-1)
                {
                    let result = expressions.native(opcode, None, Some(member))?;
                    expressions.values.push(result);
                } else if opcode == call as u8 {
                    break Stop::Argument(pc, expressions.args(1)?[0].scalar()?);
                } else {
                    return None;
                }
            }
            Op::Calculate(opcode) => {
                if expressions.values.len() < usize::from(semantics::calculator(opcode)?.inputs) {
                    return None;
                }
                expressions.step(op);
            }
            _ => expressions.step(op),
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
    fn query(program: &Program, mut at: u32) -> Option<u32> {
        let (Op::Load(..), next) = program.instruction(at)? else {
            return None;
        };
        at = next;
        for expected in [Op::Push(-1), Op::Calculate(0), Op::Argument] {
            let (op, next) = program.instruction(at)?;
            if op != expected {
                return None;
            }
            at = next;
        }
        (program.instruction(at)?.0 == Op::Native(NativeCall::SelectPartyMember as u8))
            .then_some(at)
    }
    let flow = Flow::read(analysis);
    let mut output = BTreeMap::new();
    for &entry in analysis.instructions.keys() {
        let Some(query) = query(program, entry) else {
            continue;
        };
        let runs = (1..=9)
            .map(|member| {
                run(
                    program,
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
        if runs.iter().any(|r| r.stop != Stop::Return(return_pc)) {
            continue;
        }
        // Only actual calls to this pure helper may use its output. An extra
        // branch/event entry at the return continuation would bypass the lookup.
        for &caller in flow.incoming.get(&entry).into_iter().flatten() {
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
                .map(|r| run(program, next, r.expressions.clone(), None, call))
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
        fn indexed(state: &mut Expressions) {
            for op in [
                Op::Load(0x100, Width::S32),
                Op::Push(2),
                Op::Calculate(0x0f),
            ] {
                state.step(op);
            }
        }
        fn argument(state: &mut Expressions, value: i32) {
            for op in [Op::Push(value), Op::Calculate(0), Op::Argument] {
                state.step(op);
            }
        }
        fn portrait(state: &mut Expressions) -> Option<i32> {
            for index in 0..13 {
                if index == 1 {
                    indexed(state);
                    state.step(Op::Calculate(0));
                    state.step(Op::Argument);
                } else {
                    argument(state, 0);
                }
            }
            let resource = state.arguments(13).unwrap()[1];
            state.step(Op::Native(NativeCall::CreatePortrait as u8));
            resource
        }
        let mut state = Expressions::default();
        assert_eq!(state.read(0x108, Width::S32), None);
        indexed(&mut state);
        argument(&mut state, 0xd0000);
        for op in [
            Op::Native(NativeCall::LoadPortrait as u8),
            Op::Calculate(0x10),
            Op::Calculate(0),
        ] {
            state.step(op);
        }
        argument(&mut state, 1);
        argument(&mut state, 0xd0000);
        state.step(Op::Native(NativeCall::YieldCommand as u8));
        assert_eq!(portrait(&mut state), Some(0xd0000));
        // Completing a choice overwrites the result slot, invalidating overlapping values.
        state.store(Reference::Memory(0x23, Width::S32), Some(Value::Scalar(7)));
        for value in [0, 1, 2, 0, 0] {
            argument(&mut state, value);
        }
        state.step(Op::Native(NativeCall::ShowChoice as u8));
        assert_eq!(state.read(0x23, Width::S32), None);
        assert_eq!(portrait(&mut state), Some(0xd0000));
        for op in [
            Op::Asset(0),
            Op::Calculate(0),
            Op::Argument,
            Op::Native(NativeCall::LoadPortrait as u8),
            Op::Calculate(0),
        ] {
            state.step(op);
        }
        let result = |state: &Expressions| state.read(0x20, Width::S32);
        assert_eq!(result(&state), Some(Value::Asset));
        argument(&mut state, 0);
        state.step(Op::Native(NativeCall::SpawnEvent as u8));
        assert_eq!(result(&state), None);
        assert_eq!(portrait(&mut state), None);
        assert_eq!(portrait(&mut Expressions::default()), None);
    }
}
