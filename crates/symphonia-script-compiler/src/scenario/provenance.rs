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
impl Fact {
    fn number(self) -> Option<i32> {
        match self {
            Self::Literal { number, .. } => Some(number),
            Self::Snapshot(_) => None,
        }
    }
}

#[derive(Clone, Copy, Default)]
struct Value {
    reference: Option<(u16, Width)>,
    fact: Option<Fact>,
    copied: bool,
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
    pub native: String,
    pub parameter: String,
    pub domain: String,
}

#[derive(Clone, Copy)]
enum Tracking<'a> {
    Snapshots {
        globals: &'a BTreeSet<i32>,
        roles: &'a BTreeMap<u32, &'static str>,
    },
    Copies(&'a semantics::NativeRegistry),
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
        track: Tracking,
        copies: &mut Vec<CopyUse>,
    ) -> Option<Origin> {
        match i.operation().ok() {
            Some(Op::Push(number)) => self.values.push(Value {
                fact: matches!(track, Tracking::Copies(_))
                    .then_some(Fact::Literal { pc: i.pc, number }),
                ..Value::default()
            }),
            Some(Op::Load(address, width)) => {
                let mut fact = self.memory.get(&address).copied();
                let mut copied = fact.is_some();
                if let Tracking::Snapshots { globals, roles } = track {
                    if roles.contains_key(&i.pc) {
                        fact = None;
                    } else if globals.contains(&i32::from(address)) {
                        fact = Some(Fact::Snapshot(Origin::Global(i32::from(address))));
                        copied = false;
                    }
                }
                if width != Width::S32 {
                    fact = None;
                }
                self.values.push(Value {
                    reference: Some((address, width)),
                    fact,
                    copied,
                });
                if copied && let Some(Fact::Snapshot(origin)) = fact {
                    return Some(origin);
                }
            }
            Some(Op::Calculate(op)) => {
                let spec = semantics::calculator(op).unwrap();
                // Missing stack operands at a block entry are unknown for a
                // snapshot. A literal copy requires every operand to be proven.
                if matches!(track, Tracking::Copies(_))
                    && self.values.len() < usize::from(spec.inputs)
                {
                    *self = Self::default();
                    return None;
                }
                let mut right = self.values.pop().unwrap_or_default();
                if op == 0 {
                    self.expression = right;
                } else if spec.inputs == 1 {
                    right.fact = right
                        .fact
                        .and_then(Fact::number)
                        .filter(|_| right.reference.is_none())
                        .and_then(|n| super::constant::unary(op, n))
                        .map(|number| Fact::Literal { pc: i.pc, number });
                    if spec.writes_reference {
                        self.store(right.reference, right.fact);
                    }
                    self.values.push(right);
                } else if spec.inputs == 2 {
                    let mut left = self.values.pop().unwrap_or_default();
                    if op == 0x10 {
                        left.fact = right.fact;
                        left.copied = right.copied;
                    } else {
                        left.fact = left
                            .fact
                            .and_then(Fact::number)
                            .zip(right.fact.and_then(Fact::number))
                            .filter(|_| left.reference.is_none() && right.reference.is_none())
                            .and_then(|(a, b)| super::constant::binary(op, a, b))
                            .map(|number| Fact::Literal { pc: i.pc, number });
                    }
                    if spec.writes_reference {
                        self.store(left.reference, left.fact);
                    }
                    if op == 0x0f {
                        left.reference = None;
                    }
                    self.values.push(left);
                } else {
                    *self = Self::default();
                }
            }
            Some(Op::Argument) => {
                if matches!(track, Tracking::Copies(_)) {
                    self.arguments.push(self.expression);
                }
            }
            Some(Op::Native(op)) => match track {
                Tracking::Snapshots { .. } => {
                    *self = Self::default();
                    // Battle waits return the outcome and update the shared result slot.
                    if matches!(op, 0x0f | 0x37 | 0xcd) {
                        let fact = Fact::Snapshot(Origin::BattleOutcome);
                        self.memory.insert(0x24, fact);
                        self.values.push(Value {
                            fact: Some(fact),
                            ..Value::default()
                        });
                    }
                }
                Tracking::Copies(registry) => {
                    let Some(native) = registry.get(op) else {
                        *self = Self::default();
                        return None;
                    };
                    let Some(start) = self.arguments.len().checked_sub(native.arguments.len())
                    else {
                        *self = Self::default();
                        return None;
                    };
                    for (index, v) in self.arguments.drain(start..).enumerate() {
                        if let (
                            true,
                            Some(Fact::Literal { pc, number }),
                            Some((address, Width::S32)),
                        ) = (v.copied, v.fact, v.reference)
                            && let Some(domain) = native.argument_types.get(index)
                            && matches!(domain.as_str(), "items::ItemId" | "story::StoryFlag")
                        {
                            copies.push(CopyUse {
                                constant_pc: pc,
                                value: number,
                                use_pc: i.pc,
                                address: i32::from(address),
                                native: native.name.clone(),
                                parameter: native.arguments[index].clone(),
                                domain: domain.clone(),
                            });
                        }
                    }
                    self.memory.clear();
                    self.expression = Value::default();
                    if native.returns_value.is_none() || native.yields || native.control_flow {
                        *self = Self::default();
                    } else if native.returns_value == Some(true) {
                        self.values.push(Value::default());
                    }
                }
            },
            Some(Op::Jump(_) | Op::BranchFalse(_) | Op::Return | Op::End) => {}
            _ => *self = Self::default(),
        }
        None
    }
}

pub(super) fn analyze(
    analysis: &scenario::Analysis,
    labels: &BTreeMap<usize, String>,
    tasks: &BTreeSet<usize>,
    globals: &BTreeSet<i32>,
    roles: &BTreeMap<u32, &'static str>,
    registry: &semantics::NativeRegistry,
) -> (BTreeMap<u32, Origin>, Vec<CopyUse>) {
    // Byte-for-byte rendering includes disabled code and holes. Start a fresh
    // block there even though the runtime cannot enter it.
    let mut next = None;
    let starts = analysis.instructions.values().filter_map(|i| {
        let start = next != Some(i.pc) || labels.contains_key(&i.offset);
        next = (i.encoding.control == scenario::Control::Fallthrough).then(|| i.end_pc());
        start.then_some(i.pc)
    });
    let blocks: BTreeMap<_, _> = analysis
        .basic_blocks_with_starts(starts)
        .into_iter()
        .map(|b| (b.start_pc, b))
        .collect();
    let incoming: BTreeSet<_> = blocks
        .values()
        .flat_map(|b| b.successors.iter().copied())
        .collect();
    let roots: BTreeSet<_> = blocks
        .keys()
        .copied()
        .filter(|pc| !incoming.contains(pc) || tasks.contains(&analysis.instructions[pc].offset))
        .collect();
    let snapshots = Tracking::Snapshots { globals, roles };
    let mut entries = BTreeMap::<u32, BTreeMap<u16, Fact>>::new();
    for &root in &roots {
        entries.insert(root, BTreeMap::new());
    }
    let mut copies = Vec::new();
    let mut pending = roots.clone();
    while let Some(pc) = pending.pop_first() {
        let block = &blocks[&pc];
        let mut state = State {
            memory: entries[&pc].clone(),
            ..State::default()
        };
        for pc in &block.instruction_pcs {
            state.step(&analysis.instructions[pc], snapshots, &mut copies);
        }
        for &next in &block.successors {
            if roots.contains(&next) || !blocks.contains_key(&next) {
                continue;
            }
            if let Some(old) = entries.get_mut(&next) {
                let before = old.len();
                old.retain(|address, fact| state.memory.get(address) == Some(fact));
                if before == old.len() {
                    continue;
                }
            } else {
                entries.insert(next, state.memory.clone());
            }
            pending.insert(next);
        }
    }

    // Attribute uses only after the intersection of all paths stabilizes.
    // Literal stacks and copies never cross a branch, join or task entry.
    let mut origins = BTreeMap::new();
    for (pc, block) in blocks {
        let mut state = State {
            memory: entries.remove(&pc).unwrap_or_default(),
            ..State::default()
        };
        let mut literals = State::default();
        for pc in block.instruction_pcs {
            let instruction = &analysis.instructions[&pc];
            if let Some(origin) = state.step(instruction, snapshots, &mut copies) {
                origins.insert(pc, origin);
            }
            literals.step(instruction, Tracking::Copies(registry), &mut copies);
        }
    }
    let mut domains = BTreeMap::<u32, BTreeSet<&str>>::new();
    for usage in &copies {
        domains
            .entry(usage.constant_pc)
            .or_default()
            .insert(&usage.domain);
    }
    let unambiguous: BTreeSet<_> = domains
        .into_iter()
        .filter_map(|(pc, domains)| (domains.len() == 1).then_some(pc))
        .collect();
    copies.retain(|usage| unambiguous.contains(&usage.constant_pc));
    (origins, copies)
}
