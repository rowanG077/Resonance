//! Attach replayable source words to the same stack slots used for selector
//! discovery. A known value need not be safe to repeat and vice versa.
use super::super::Error;
use super::{Expressions, NativeCall, Op, Program, Slot, Width, scenario, semantics};

pub struct Call {
    pub pc: u32,
    pub native: NativeCall,
    /// None means these arguments cross a basic block boundary.
    pub arguments: Option<Vec<Argument>>,
}

#[derive(Clone, Default)]
pub struct Argument {
    pub pc: u32,
    pub value: Option<i32>,
    pub expression: Option<Vec<u16>>,
    pub end: Option<u32>,
    // The source variable check only relies on direct literals, even when
    // scalar folding can prove a more elaborate index.
    reference: Option<(u16, Width)>,
    literal: Option<i32>,
    reads_memory: bool,
}

impl Argument {
    /// Require push literal, expression end, argument, with no intervening instructions.
    pub fn literal_pc(&self, program: &Program) -> Option<u32> {
        let end = self.end?;
        let pc = end.checked_sub(self.expression.as_ref()?.len() as u32)?;
        let (Op::Push(_), next) = program.instruction(pc)? else {
            return None;
        };
        (next == end && program.instruction(end) == Some((Op::Calculate(0), self.pc))).then_some(pc)
    }
}

fn address(limit: Option<u32>, at: u16, width: Width) -> Result<Option<(u16, Width)>, Error> {
    if limit.is_some_and(|max| u32::from(at) + width.bytes() as u32 > max) {
        return Err(Error::Variable(at));
    }
    Ok(Some((at, width)))
}

impl Expressions {
    fn invalidate_sources(&mut self) {
        for arg in self.values.iter_mut().filter_map(|s| s.source.as_mut()) {
            if arg.reads_memory {
                arg.expression = None;
            }
        }
    }

    fn calculation_source(
        &mut self,
        opcode: u8,
        pc: u32,
        limit: Option<u32>,
    ) -> Result<Argument, Error> {
        let spec = semantics::calculator(opcode).unwrap();
        if spec.writes_reference {
            self.invalidate_sources();
        }
        let mut inputs = self.values.iter_mut().rev().map(|slot| slot.source.take());
        let mut pop = || *inputs.next().flatten().unwrap_or_default();
        let right = pop();
        let pure = !spec.writes_reference && right.end == Some(pc);
        let mut arg = if spec.inputs == 1 {
            let mut arg = right;
            if opcode != 6 {
                arg.literal = None;
            }
            arg
        } else {
            let mut left = pop();
            if opcode == 0x0f && limit.is_some() {
                left.reference = match (left.reference, right.literal) {
                    (Some((at, width)), Some(index)) => {
                        address(limit, width.indexed(at, index).ok_or(Error::Index)?, width)?
                    }
                    _ => None,
                };
            }
            left.literal = if opcode == 0x10 { right.literal } else { None };
            left.reads_memory |= right.reads_memory;
            left.expression = left.expression.zip(right.expression).map(|(mut a, b)| {
                a.extend(b);
                a
            });
            left
        };
        if !pure {
            arg.expression = None;
        }
        Ok(arg)
    }
}

/// Observe call sites in program order. When a variable-region limit is set,
/// check every direct or statically indexed access, including outside the
/// selected calls. Dynamic indexing retains the native bounds invariant.
pub fn replayable_calls(
    program: &Program,
    analysis: &scenario::Analysis,
    limit: Option<u32>,
    selected: &[NativeCall],
) -> Result<Vec<Call>, Error> {
    let mut calls = Vec::new();
    for block in analysis.basic_blocks().into_values() {
        let mut state = Expressions::default();
        for i in block.instructions {
            let pc = i.pc;
            let (op, next) = program.instruction(pc).unwrap();
            let words = || {
                analysis.data[i.offset..analysis.header.offset(next)]
                    .as_chunks::<2>()
                    .0
                    .iter()
                    .copied()
                    .map(u16::from_be_bytes)
            };
            let mut source = match op {
                Op::Push(literal) => Argument {
                    literal: Some(literal),
                    expression: Some(words().collect()),
                    ..Default::default()
                },
                Op::Load(at, width) => Argument {
                    reference: address(limit, at, width)?,
                    expression: Some(words().collect()),
                    reads_memory: true,
                    ..Default::default()
                },
                Op::Calculate(0) => {
                    state.step(op);
                    state
                        .result
                        .get_or_insert(Slot::UNKNOWN)
                        .source
                        .get_or_insert_default()
                        .end = Some(pc);
                    continue;
                }
                Op::Calculate(opcode) => {
                    let mut arg = state.calculation_source(opcode, pc, limit)?;
                    if let Some(code) = &mut arg.expression {
                        code.extend(words());
                    }
                    arg
                }
                Op::Argument => {
                    state.step(op);
                    let slot = state.arguments.last_mut().unwrap();
                    let value = slot.scalar();
                    let argument = slot.source.get_or_insert_default();
                    argument.pc = pc;
                    argument.value = value;
                    continue;
                }
                Op::Native(code) => {
                    state.invalidate_sources();
                    if let Some(native) = NativeCall::from_opcode(code)
                        && selected.contains(&native)
                    {
                        let count = native.procedure().arguments.len();
                        let arguments = state.arguments.len().checked_sub(count).map(|start| {
                            state.arguments[start..]
                                .iter_mut()
                                .map(|slot| *slot.source.take().unwrap())
                                .collect()
                        });
                        calls.push(Call {
                            pc,
                            native,
                            arguments,
                        });
                    }
                    Argument::default()
                }
                _ => {
                    state.step(op);
                    continue;
                }
            };
            if let Some(mut slot) = state.execute(op, None) {
                // A native return can be read through RESULT until the next write.
                if matches!(op, Op::Native(_)) {
                    source.expression = Some(vec![0x1200, 0x20]);
                    source.reads_memory = true;
                }
                source.end = Some(next);
                slot.source = Some(Box::new(source));
                state.values.push(slot);
            }
        }
    }
    Ok(calls)
}
