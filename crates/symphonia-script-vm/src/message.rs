//! Message expressions use the same operand and calculator boundary as bytecode.
use crate::{Fault, Memory, NativeAssetResolver, NativeResult, NativeValue, Value};
use symphonia_script::message::Expression;

pub fn evaluate(expression: &Expression, memory: &mut Memory) -> Result<i32, Fault> {
    evaluate_value(expression, memory)?
        .as_scalar()
        .map_err(Fault::ResourceValue)
}
pub fn evaluate_value(expression: &Expression, memory: &mut Memory) -> Result<NativeValue, Fault> {
    evaluate_value_with_host(expression, memory, None, &mut |name, _, _| {
        Err(format!("unsupported dialogue call {name}"))
    })
}
pub fn evaluate_with_host(
    expression: &Expression,
    memory: &mut Memory,
    call: &mut impl FnMut(&str, &[i32], &mut Memory) -> Result<NativeResult, String>,
) -> Result<i32, Fault> {
    evaluate_value_with_host(expression, memory, None, &mut |name, args, memory| {
        let args = args
            .iter()
            .map(NativeValue::as_scalar)
            .collect::<Result<Vec<_>, _>>()?;
        call(name, &args, memory)
    })?
    .as_scalar()
    .map_err(Fault::ResourceValue)
}
pub fn evaluate_value_with_host(
    expression: &Expression,
    memory: &mut Memory,
    resolver: Option<&dyn NativeAssetResolver>,
    call: &mut impl FnMut(&str, &[NativeValue], &mut Memory) -> Result<NativeResult, String>,
) -> Result<NativeValue, Fault> {
    fn visit(
        expression: &Expression,
        memory: &mut Memory,
        resolver: Option<&dyn NativeAssetResolver>,
        call: &mut impl FnMut(&str, &[NativeValue], &mut Memory) -> Result<NativeResult, String>,
        budget: &mut u32,
    ) -> Result<Option<Value>, Fault> {
        *budget = budget.checked_sub(1).ok_or(Fault::Budget(1024))?;
        Ok(Some(match expression {
            Expression::Constant(value) => Value::scalar(*value),
            Expression::State { offset, width } => {
                let mut value = Value::native(memory.read_value(*offset, *width)?);
                value.reference = Some((*offset, *width));
                value
            }
            Expression::Calculate {
                operator,
                arguments,
            } => {
                let spec = symphonia_script::semantics::calculator(*operator)
                    .filter(|spec| spec.opcode != 0 && usize::from(spec.inputs) == arguments.len())
                    .ok_or(Fault::Calculator(*operator))?;
                let mut operands = Vec::new();
                for argument in arguments {
                    operands.push(
                        visit(argument, memory, resolver, call, budget)?
                            .ok_or(Fault::ValueUnderflow)?,
                    );
                }
                crate::calculator::calculate(
                    spec.opcode,
                    &mut operands,
                    &mut None,
                    memory,
                    resolver,
                )?;
                operands.pop().ok_or(Fault::ValueUnderflow)?
            }
            Expression::Call {
                function,
                arguments,
            } => {
                let mut args = Vec::new();
                for argument in arguments {
                    args.push(
                        visit(argument, memory, resolver, call, budget)?
                            .ok_or(Fault::ValueUnderflow)?
                            .native_value()?,
                    );
                }
                let result = match call(function, &args, memory).map_err(Fault::Host)? {
                    NativeResult::Continue(Some(value)) => NativeValue::Scalar(value),
                    NativeResult::Resource(value) => value,
                    NativeResult::LegacyNoResult => return Ok(None),
                    _ => return Err(Fault::NativeResult),
                };
                memory.write_value(0x20, symphonia_script::Width::S32, &result)?;
                Value::native(result)
            }
        }))
    }
    visit(expression, memory, resolver, call, &mut 1024)?
        .map(|value| value.native_value())
        .transpose()
        .map(|value| value.unwrap_or(NativeValue::Scalar(-1)))
}
