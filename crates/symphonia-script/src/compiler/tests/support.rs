use crate::compiler::{Compilation, Diagnostic, compile};
use crate::{
    Program,
    authored::NativeDeclaration,
    vm::{Fault, Host, Memory, NativeValue, RunEvent, Vm},
};
use std::sync::Arc;

pub fn compile_main(
    source: &str,
    natives: &[NativeDeclaration],
) -> Result<Compilation, Diagnostic> {
    compile("main", &[("main", source)], natives)
}

#[track_caller]
pub fn compile_for<H: Host>(source: &str) -> Compilation {
    compile_main(
        source,
        &H::AUTHORED_NATIVES.declarations().collect::<Vec<_>>(),
    )
    .unwrap()
}

#[track_caller]
pub fn start(program: &Arc<Program>) -> Vm {
    Vm::new(program.clone(), program.entry()).unwrap()
}

/// Fresh host memory for a non-suspending script. Inspect the VM directly
/// in tests that need to resume it or inspect intermediate stack state.
#[track_caller]
pub fn run(program: &Arc<Program>, host: &mut impl Host, budget: u32) -> Result<Vec<i32>, Fault> {
    run_with(program, host, budget, &[])
}

#[track_caller]
pub fn run_with(
    program: &Arc<Program>,
    host: &mut impl Host,
    budget: u32,
    arguments: &[NativeValue],
) -> Result<Vec<i32>, Fault> {
    let mut vm = Vm::with_values(program.clone(), program.entry(), arguments).unwrap();
    let result = vm
        .run(host, &mut Memory::default(), budget)
        .map_err(|error| error.fault)?;
    assert_eq!(result.event, RunEvent::Halted);
    Ok(vm.result().expect("expected the entry function to return"))
}

#[track_caller]
pub fn reject_abi(natives: &[NativeDeclaration], message: &str) {
    let error = compile_main("script field; fn main() {}", natives).unwrap_err();
    assert!(error.message.contains(message), "{natives:?}: {error}");
}

/// Corrupt just the operand under test after successful source lowering.
/// There is no runtime interface for publishing a hand-assembled module.
pub fn patched(program: &Program, edit: impl FnOnce(&mut Vec<crate::Op>)) -> Arc<Program> {
    let mut module = program.authored().unwrap().clone();
    edit(&mut module.code);
    Arc::new(Program::compiled(module))
}

pub fn bad_arguments(program: &Program, native: NativeDeclaration, words: &[i32]) -> Arc<Program> {
    use crate::Op::*;
    patched(program, |code| {
        *code = words.iter().copied().map(Push).collect();
        code.extend([
            ArgumentValues(words.len() as u16),
            AuthoredNative(native.opcode),
            ReturnValues(0),
        ]);
    })
}
