//! Native expressions embedded in scenario dialogue.
use crate::{
    Op,
    scenario::{Instruction, analyze_message},
    semantics,
};
use std::sync::Arc;

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Expression {
    Constant(i32),
    Program(Code),
}

/// A checked, straight-line expression without its final result and end markers.
/// Its instructions retain source order, including argument evaluation and writes.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Code(pub(crate) Arc<[Instruction]>);

impl Expression {
    pub fn constant(&self) -> Option<i32> {
        match self {
            Self::Constant(value) => Some(*value),
            Self::Program(_) => None,
        }
    }

    pub fn reads_state(&self) -> bool {
        matches!(self, Self::Program(code) if code.0.iter().any(|i| matches!(i.executable(), Op::Load(..))))
    }

    pub(crate) fn pure(&self) -> bool {
        let Self::Program(code) = self else {
            return true;
        };
        code.0.iter().all(|i| match i.executable() {
            // Even a read-only query writes the VM return cache.
            Op::Native(_) => false,
            Op::Calculate(op) => !semantics::calculator(op).unwrap().writes_reference,
            _ => true,
        })
    }

    /// Check the operand and argument stacks once, without constructing
    /// another expression tree for each control in a message.
    pub fn from_native(bytes: &[u8]) -> Result<Self, String> {
        let analysis = analyze_message(bytes)?;
        let mut depth = 0usize;
        let mut arguments = 0;
        let mut result = false;
        let mut code = Vec::<Instruction>::new();
        for &i in analysis.instructions() {
            match i.executable() {
                Op::Push(_) | Op::Load(..) => depth += 1,
                Op::Calculate(0) => {
                    if result {
                        return Err("unused intermediate message expression".into());
                    }
                    depth = depth.checked_sub(1).ok_or("empty message expression")?;
                    result = true;
                }
                Op::Calculate(op) => {
                    let arity = semantics::calculator(op).unwrap().inputs;
                    depth = depth
                        .checked_sub(usize::from(arity))
                        .ok_or("missing expression operands")?
                        + 1;
                }
                Op::Argument => {
                    if !std::mem::take(&mut result) {
                        return Err("missing message argument".into());
                    }
                    arguments += 1;
                }
                Op::Native(op) => {
                    let call = semantics::NativeProcedure::get(op).ok_or("unknown message call")?;
                    if call.arguments.len() != arguments {
                        return Err(format!("invalid message arguments for {}", call.name));
                    }
                    arguments = 0;
                    depth += 1;
                }
                Op::End if depth == 0 && arguments == 0 => {
                    if !result {
                        return Err("missing message result".into());
                    }
                    code.pop(); // The final expression-end marker.
                    if let [literal] = code.as_slice()
                        && let Op::Push(value) = literal.executable()
                    {
                        return Ok(Self::Constant(value));
                    }
                    return Ok(Self::Program(Code(code.into())));
                }
                _ => return Err("unsupported message expression instruction".into()),
            }
            code.push(i);
        }
        Err("missing expression instruction".into())
    }
}
