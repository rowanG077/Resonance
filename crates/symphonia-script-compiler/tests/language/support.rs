use std::sync::Arc;
use symphonia_script::{
    Program,
    authored::NativeDeclaration,
    vm::{Fault, Host, Memory, NativeValue, RunEvent, Vm},
};
use symphonia_script_compiler::{Compilation, Diagnostic, compile};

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
