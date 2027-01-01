//! Message expressions use the same operand and calculator boundary as bytecode.
use super::{Execution, Fault, Memory, NativeAssetResolver, NativeResult, NativeValue, Value};
use crate::message::Expression;

pub fn evaluate(expression: &Expression, memory: &mut Memory) -> Execution<i32> {
    evaluate_value(expression, memory)?
        .as_scalar()
        .map_err(Fault::ResourceValue)
}
pub fn evaluate_value(expression: &Expression, memory: &mut Memory) -> Execution<NativeValue> {
    evaluate_value_with_host(expression, memory, None, &mut |name, _, _| {
        Err(format!("unsupported dialogue call {name}"))
    })
}
pub fn evaluate_value_with_host(
    expression: &Expression,
    memory: &mut Memory,
    resolver: Option<&dyn NativeAssetResolver>,
    call: &mut impl FnMut(&str, &[NativeValue], &mut Memory) -> Result<NativeResult, String>,
) -> Result<NativeValue, Fault> {
    use crate::{Op, Width, semantics::NativeProcedure};
    let code = match expression {
        Expression::Constant(value) => return Ok((*value).into()),
        Expression::Program(code) => &code.0,
    };
    let mut values = Vec::new();
    let mut args = Vec::new();
    let mut result = None;
    let mut budget = 1024u32;
    for (index, instruction) in code.iter().enumerate() {
        let op = instruction.executable();
        if !matches!(op, Op::Calculate(0) | Op::Argument) {
            budget = budget.checked_sub(1).ok_or(Fault::Budget(1024))?;
        }
        match op {
            Op::Push(value) => values.push(Value::scalar(value)),
            Op::Load(at, width) => {
                values.push(Value::Reference(memory.read_value(at, width)?, at, width));
            }
            Op::Calculate(op) => {
                super::calculator::calculate(op, &mut values, &mut result, memory, resolver)?
            }
            Op::Argument => args.push(result.take().ok_or(Fault::ValueUnderflow)?),
            Op::Native(op) => {
                let function = NativeProcedure::get(op).unwrap().name;
                let value = match call(function, &args, memory).map_err(Fault::Host)? {
                    NativeResult::Continue(Some(value)) => value,
                    NativeResult::NoStackValue if index + 1 == code.len() => return Ok((-1).into()),
                    NativeResult::NoStackValue => return Err(Fault::ValueUnderflow),
                    _ => return Err(Fault::NativeResult),
                };
                args.clear();
                memory.write_value(0x20, Width::S32, &value)?;
                values.push(Value::Native(value));
            }
            _ => unreachable!("checked message expression"),
        }
    }
    values.pop().ok_or(Fault::ValueUnderflow)?.into_native()
}
