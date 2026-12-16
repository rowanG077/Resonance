//! Native expressions embedded in scenario dialogue.
use crate::{Op, Width, semantics};

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Expression {
    Constant(i32),
    State {
        offset: u16,
        width: Width,
    },
    Calculate {
        operator: u8,
        arguments: Vec<Self>,
    },
    Call {
        function: String,
        arguments: Vec<Self>,
    },
}

impl Expression {
    pub fn constant(&self) -> Option<i32> {
        match self {
            Self::Constant(value) => Some(*value),
            _ => None,
        }
    }

    /// Decode a complete native expression, rejecting unsupported control flow.
    pub fn from_native(bytes: &[u8]) -> Result<Self, String> {
        let analysis = crate::scenario::analyze_message(bytes)?;
        let mut stack = Vec::new();
        let mut arguments = Vec::new();
        let mut result = None;
        for instruction in analysis.instructions.values() {
            match instruction.operation().map_err(|error| error.to_string())? {
                Op::Push(value) => stack.push(Self::Constant(value)),
                Op::Load(offset, width) => stack.push(Self::State { offset, width }),
                Op::Calculate(0) => {
                    if result.is_some() {
                        return Err("unused intermediate message expression".into());
                    }
                    result = Some(stack.pop().ok_or("empty message expression")?);
                }
                Op::Calculate(operator) => {
                    let count = usize::from(
                        semantics::calculator(operator)
                            .ok_or("unknown expression operator")?
                            .inputs,
                    );
                    let start = stack
                        .len()
                        .checked_sub(count)
                        .ok_or("missing expression operands")?;
                    let arguments = stack.split_off(start);
                    stack.push(Self::Calculate {
                        operator,
                        arguments,
                    });
                }
                Op::Argument => arguments.push(result.take().ok_or("missing message argument")?),
                Op::Native(opcode) => {
                    let call = semantics::NativeRegistry::gqseaf()
                        .get(opcode)
                        .ok_or("unknown message call")?;
                    if call.arguments.len() != arguments.len() {
                        return Err(format!("invalid message arguments for {}", call.name));
                    }
                    stack.push(Self::Call {
                        function: call.name.clone(),
                        arguments: std::mem::take(&mut arguments),
                    });
                }
                Op::End if stack.is_empty() && arguments.is_empty() => {
                    return result.ok_or("missing message result".into());
                }
                _ => return Err("unsupported message expression instruction".into()),
            }
        }
        Err("missing expression instruction".into())
    }
}
