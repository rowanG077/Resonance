//! Proven origins of 32-bit scenario words. Global snapshots meet at control-flow
//! joins. Literal copies are attributed only inside one straight-line region.
use crate::{Op, Width, scenario, semantics};
use std::collections::BTreeMap;
use symphonia_constants::{BattleOutcome, ItemId, StoryFlag};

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
                    result.fact = spec
                        .fold(result.immediate(), right.immediate())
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
                if semantics::NativeProcedure::get(op)?.result_type
                    != Some(BattleOutcome::SCRIPT_DOMAIN)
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
        for (v, operand) in self.arguments.drain(start..).zip(native.arguments) {
            if v.copied
                && let Some(Fact::Literal { pc, number }) = v.fact
                && let Some((address, Width::S32)) = v.reference
                && let Some(domain @ (ItemId::SCRIPT_DOMAIN | StoryFlag::SCRIPT_DOMAIN)) =
                    operand.ty
            {
                copies.push(CopyUse {
                    constant_pc: pc,
                    value: number,
                    use_pc,
                    address: i32::from(address),
                    native: native.name,
                    parameter: operand.name,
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
    globals: &BTreeMap<i32, &'static str>,
    roles: &BTreeMap<u32, &'static str>,
) -> (BTreeMap<u32, Origin>, Vec<CopyUse>) {
    let snapshots = Some(&Snapshots { globals, roles });
    let mut copies = Vec::new();
    let mut entries = analysis.memory_entries(|block, memory| {
        let mut state = State {
            memory,
            ..State::default()
        };
        for i in block {
            state.step(i, snapshots, &mut copies);
        }
        state.memory
    });

    // Attribute uses only after the intersection of all paths stabilizes.
    // Literal stacks and copies never cross a branch, join or task entry.
    let mut origins = BTreeMap::new();
    for pc in analysis.labels() {
        let mut state = State {
            memory: entries.remove(&pc).unwrap_or_default(),
            ..State::default()
        };
        let mut literals = State::default();
        for instruction in analysis.block(pc) {
            if let Some(origin) = state.step(instruction, snapshots, &mut copies) {
                origins.insert(instruction.pc, origin);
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
