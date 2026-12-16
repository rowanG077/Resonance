//! Read-only evaluation of original instruction encodings; never executes calls,
//! shared memory accesses or reference writes.
use symphonia_script::semantics;

pub(super) fn unary(op: u8, value: i32) -> Option<i32> {
    // A constant expression cannot perform a reference write.
    semantics::calculator(op).filter(|spec| !spec.writes_reference)?;
    semantics::calculator_unary_value(op, value)
}

pub(super) fn binary(op: u8, left: i32, right: i32) -> Option<i32> {
    let spec = semantics::calculator(op)?;
    if spec.writes_reference || spec.inputs != 2 || spec.form != semantics::OperatorForm::Binary {
        return None;
    }
    semantics::calculator_binary_value(op, left, right)
}
