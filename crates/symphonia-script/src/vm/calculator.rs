use super::{Execution, Fault, Memory, NativeAssetResolver, NativeValue, Value};
use crate::semantics;

fn number(value: &NativeValue, resolver: Option<&dyn NativeAssetResolver>) -> Execution<i32> {
    match value {
        NativeValue::Scalar(value) => Ok(*value),
        NativeValue::Asset(asset) => resolver
            .ok_or_else(|| Fault::ResourceValue("resource namespace unavailable".into()))?
            .project_native(asset)
            .map_err(Fault::ResourceValue),
    }
}
fn equal(
    a: &NativeValue,
    b: &NativeValue,
    resolver: Option<&dyn NativeAssetResolver>,
) -> Execution<bool> {
    match (a, b) {
        (NativeValue::Scalar(a), NativeValue::Scalar(b)) => Ok(a == b),
        (NativeValue::Asset(a), NativeValue::Asset(b)) => Ok(a == b),
        (NativeValue::Asset(asset), NativeValue::Scalar(number))
        | (NativeValue::Scalar(number), NativeValue::Asset(asset)) => resolver
            .ok_or_else(|| Fault::ResourceValue("resource namespace unavailable".into()))?
            .matches_native(asset, *number)
            .map_err(Fault::ResourceValue),
    }
}
pub(crate) fn truth(
    value: &NativeValue,
    resolver: Option<&dyn NativeAssetResolver>,
) -> Execution<bool> {
    equal(value, &NativeValue::Scalar(0), resolver).map(|zero| !zero)
}
fn assign(slot: &mut Value, result: NativeValue, store: bool, memory: &mut Memory) -> Execution {
    if let Value::Reference(value, offset, width) = slot {
        *value = result;
        if store {
            memory.write_value(*offset, *width, value)?;
        }
    } else {
        *slot = Value::Native(result);
    }
    Ok(())
}
pub(crate) fn calculate(
    op: u8,
    values: &mut Vec<Value>,
    expression: &mut Option<NativeValue>,
    memory: &mut Memory,
    resolver: Option<&dyn NativeAssetResolver>,
) -> Execution {
    if op == 0 {
        *expression = Some(values.pop().ok_or(Fault::ValueUnderflow)?.into_native()?);
        return Ok(());
    }
    if (1..=8).contains(&op) {
        let value = values.last_mut().ok_or(Fault::ValueUnderflow)?;
        let old = value.native_value()?;
        // Logical negation compares asset identity to zero without requiring
        // a unique numeric projection. Arithmetic does require one.
        let changed = if op == 8 && matches!(old, NativeValue::Asset(_)) {
            i32::from(!truth(&old, resolver)?)
        } else {
            semantics::calculator_unary_value(op, number(&old, resolver)?)
                .ok_or(Fault::Calculator(op))?
        };
        assign(value, changed.into(), op <= 4, memory)?;
        if op <= 2 {
            assign(value, old, false, memory)?;
        }
        return Ok(());
    }
    let right = values.pop().ok_or(Fault::ValueUnderflow)?.into_native()?;
    let left = values.last_mut().ok_or(Fault::ValueUnderflow)?;
    if op == 0x0f {
        if let Value::Reference(_, offset, width) = *left {
            let address =
                i64::from(offset) + i64::from(number(&right, resolver)?) * width.bytes() as i64;
            let address = u16::try_from(address).map_err(|_| Fault::Index)?;
            *left = Value::Reference(memory.read_value(address, width)?, address, width);
        }
        return Ok(());
    }
    let a = left.native_value()?;
    let result = match op {
        0x10 => right,
        0x20 | 0x21 => NativeValue::Scalar(i32::from(equal(&a, &right, resolver)? == (op == 0x20))),
        0x26 => NativeValue::Scalar(i32::from(truth(&a, resolver)? && truth(&right, resolver)?)),
        0x27 => NativeValue::Scalar(i32::from(truth(&a, resolver)? || truth(&right, resolver)?)),
        _ => NativeValue::Scalar(
            semantics::calculator_binary_value(
                op,
                number(&a, resolver)?,
                number(&right, resolver)?,
            )
            .ok_or(Fault::Calculator(op))?,
        ),
    };
    assign(left, result, (0x10..=0x1a).contains(&op), memory)
}
