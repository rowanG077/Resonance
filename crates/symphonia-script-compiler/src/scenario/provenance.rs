//! Proven origins of 32-bit scenario words. Global snapshots meet at control-flow
//! joins. Literal copies are attributed only inside one straight-line region.
use std::collections::{BTreeMap, BTreeSet};
use symphonia_script::{Op, Width, scenario, semantics};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Origin {
    Global(i32),
    BattleOutcome,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Fact {
    Snapshot(Origin),
    Literal { pc: u32, number: i32 },
}
#[derive(Clone, Copy, Default)]
struct Value {
    reference: Option<(u16, Width)>,
    fact: Option<Fact>,
    copied: bool,
}

impl Value {
    fn immediate(self) -> Option<i32> {
        match (self.reference, self.fact) {
            (None, Some(Fact::Literal { number, .. })) => Some(number),
            _ => None,
        }
    }
}

#[derive(Default)]
struct State {
    values: Vec<Value>,
    arguments: Vec<Value>,
    expression: Value,
    memory: BTreeMap<u16, Fact>,
}

pub(super) struct CopyUse {
    pub constant_pc: u32,
    pub value: i32,
    pub use_pc: u32,
    pub address: i32,
    pub native: &'static str,
    pub parameter: &'static str,
    pub domain: &'static str,
}

struct Snapshots<'a> {
    globals: &'a BTreeMap<i32, &'static str>,
    roles: &'a BTreeMap<u32, &'static str>,
}

impl State {
    fn store(&mut self, reference: Option<(u16, Width)>, fact: Option<Fact>) {
        let Some((address, width)) = reference else {
            self.memory.clear();
            return;
        };
        let start = usize::from(address);
        self.memory.retain(|&at, _| {
            usize::from(at) + 4 <= start || usize::from(at) >= start + width.bytes()
        });
        if width == Width::S32
            && let Some(fact) = fact
        {
            self.memory.insert(address, fact);
        }
    }

    fn step(
        &mut self,
        i: &scenario::Instruction,
        snapshots: Option<&Snapshots>,
        copies: &mut Vec<CopyUse>,
    ) -> Option<Origin> {
        let literal = |number| Fact::Literal { pc: i.pc, number };
        let value = match i.operation().ok() {
            Some(Op::Push(number)) => Value {
                fact: snapshots.is_none().then(|| literal(number)),
                ..Value::default()
            },
            Some(Op::Load(address, width)) => {
                let mut value = Value {
                    reference: Some((address, width)),
                    ..Value::default()
                };
                if width == Width::S32 {
                    let global = i32::from(address);
                    match snapshots {
                        Some(s) if s.roles.contains_key(&i.pc) => {}
                        Some(s) if s.globals.contains_key(&global) => {
                            value.fact = Some(Fact::Snapshot(Origin::Global(global)))
                        }
                        _ => {
                            value.fact = self.memory.get(&address).copied();
                            value.copied = value.fact.is_some();
                        }
                    }
                }
                self.values.push(value);
                if value.copied
                    && let Some(Fact::Snapshot(origin)) = value.fact
                {
                    return Some(origin);
                }
                return None;
            }
            Some(Op::Calculate(op)) => {
                let spec = semantics::calculator(op).unwrap();
                // Missing stack operands at a block entry are unknown for a
                // snapshot. A literal copy requires every operand to be proven.
                if snapshots.is_none() && self.values.len() < usize::from(spec.inputs) {
                    *self = Self::default();
                    return None;
                }
                let right = self.values.pop().unwrap_or_default();
                if op == 0 {
                    self.expression = right;
                    return None;
                }
                let mut result = if spec.inputs == 1 {
                    right
                } else {
                    self.values.pop().unwrap_or_default()
                };
                if op == 0x10 {
                    result.fact = right.fact;
                    result.copied = right.copied;
                } else {
                    result.fact = result
                        .immediate()
                        .and_then(|a| {
                            if spec.inputs == 1 {
                                super::constant::unary(op, a)
                            } else {
                                super::constant::binary(op, a, right.immediate()?)
                            }
                        })
                        .map(literal);
                }
                if spec.writes_reference {
                    self.store(result.reference, result.fact);
                }
                if op == 0x0f {
                    result.reference = None;
                }
                result
            }
            Some(Op::Argument) => {
                if snapshots.is_none() {
                    self.arguments.push(self.expression);
                }
                return None;
            }
            Some(Op::Native(op)) if snapshots.is_some() => {
                *self = Self::default();
                // Battle waits return the outcome and update the shared result slot.
                if semantics::NativeProcedure::get(op)?.result_type != Some("battle::BattleOutcome")
                {
                    return None;
                }
                let fact = Fact::Snapshot(Origin::BattleOutcome);
                self.memory.insert(0x24, fact);
                Value {
                    fact: Some(fact),
                    ..Value::default()
                }
            }
            Some(Op::Native(op)) => {
                if self.copy_call(i.pc, op, copies).is_none() {
                    *self = Self::default();
                }
                return None;
            }
            Some(Op::Jump(_) | Op::BranchFalse(_) | Op::Return | Op::End) => return None,
            _ => {
                *self = Self::default();
                return None;
            }
        };
        self.values.push(value);
        None
    }

    fn copy_call(&mut self, use_pc: u32, op: u8, copies: &mut Vec<CopyUse>) -> Option<()> {
        let native = semantics::NativeProcedure::get(op)?;
        let start = self.arguments.len().checked_sub(native.arguments.len())?;
        for (index, v) in self.arguments.drain(start..).enumerate() {
            if v.copied
                && let Some(Fact::Literal { pc, number }) = v.fact
                && let Some((address, Width::S32)) = v.reference
                && let Some(&domain @ ("items::ItemId" | "story::StoryFlag")) =
                    native.argument_types.get(index)
            {
                copies.push(CopyUse {
                    constant_pc: pc,
                    value: number,
                    use_pc,
                    address: i32::from(address),
                    native: native.name,
                    parameter: native.arguments[index],
                    domain,
                });
            }
        }
        self.memory.clear();
        self.expression = Value::default();
        if native.yields || native.control_flow {
            return None;
        }
        if native.returns_value? {
            self.values.push(Value::default());
        }
        Some(())
    }
}

pub(super) fn analyze(
    analysis: &scenario::Analysis,
    labels: &BTreeMap<usize, String>,
    tasks: &BTreeSet<usize>,
    globals: &BTreeMap<i32, &'static str>,
    roles: &BTreeMap<u32, &'static str>,
) -> (BTreeMap<u32, Origin>, Vec<CopyUse>) {
    // Byte-for-byte rendering includes disabled code and holes. Start a fresh
    // block there even though the runtime cannot enter it.
    let mut next = None;
    let starts = analysis.instructions.values().filter_map(|i| {
        let start = next != Some(i.pc) || labels.contains_key(&i.offset);
        next = (i.encoding.control == scenario::Control::Fallthrough).then(|| i.end_pc());
        start.then_some(i.pc)
    });
    let blocks = analysis.basic_blocks_with_starts(starts);
    let incoming: BTreeSet<_> = blocks
        .iter()
        .flat_map(|b| b.successors.iter().copied())
        .collect();
    let roots = blocks
        .iter()
        .map(|b| b.start_pc)
        .filter(|pc| !incoming.contains(pc) || tasks.contains(&analysis.instructions[pc].offset))
        .collect();
    let blocks: BTreeMap<_, _> = blocks.iter().map(|b| (b.start_pc, b)).collect();
    let snapshots = Some(&Snapshots { globals, roles });
    let mut copies = Vec::new();
    let mut entries = scenario::BasicBlock::memory_entries(&blocks, &roots, |block, memory| {
        let mut state = State {
            memory,
            ..State::default()
        };
        for pc in &block.instruction_pcs {
            state.step(&analysis.instructions[pc], snapshots, &mut copies);
        }
        state.memory
    });

    // Attribute uses only after the intersection of all paths stabilizes.
    // Literal stacks and copies never cross a branch, join or task entry.
    let mut origins = BTreeMap::new();
    for (pc, block) in blocks {
        let mut state = State {
            memory: entries.remove(&pc).unwrap_or_default(),
            ..State::default()
        };
        let mut literals = State::default();
        for &pc in &block.instruction_pcs {
            let instruction = &analysis.instructions[&pc];
            if let Some(origin) = state.step(instruction, snapshots, &mut copies) {
                origins.insert(pc, origin);
            }
            literals.step(instruction, None, &mut copies);
        }
    }
    // A literal copied to unrelated parameter domains must remain numeric.
    let mut domains = BTreeMap::new();
    for usage in &copies {
        let domain = domains
            .entry(usage.constant_pc)
            .or_insert(Some(usage.domain));
        if *domain != Some(usage.domain) {
            *domain = None;
        }
    }
    copies.retain(|usage| domains[&usage.constant_pc].is_some());
    (origins, copies)
}
