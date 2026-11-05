use std::{collections::BTreeMap, sync::Arc};
use symphonia_script::{
    Program,
    authored::{NativeDeclaration, Type},
    vm::{Fault, Host, Memory, Vm},
};
use symphonia_script_compiler::{Compilation, Diagnostic, compile};

pub fn compile_main(
    source: &str,
    natives: &[NativeDeclaration],
) -> Result<Compilation, Diagnostic> {
    compile(
        "main",
        &BTreeMap::from([("main".into(), source.into())]),
        natives,
    )
}

#[track_caller]
pub fn compile_for<H: Host>(source: &str) -> Compilation {
    compile_main(
        source,
        &H::AUTHORED_NATIVES.declarations().collect::<Vec<_>>(),
    )
    .unwrap()
}

pub const fn native(
    name: &'static str,
    opcode: u16,
    parameters: &'static [Type],
    result: Option<Type>,
) -> NativeDeclaration {
    NativeDeclaration {
        name,
        opcode,
        parameters,
        result,
        suspends: false,
    }
}

#[track_caller]
pub fn start(program: &Arc<Program>) -> Vm {
    Vm::new(program.clone(), program.entry()).unwrap()
}

/// Fresh host memory for a non-suspending script. Inspect the VM directly
/// in tests that need to resume it or inspect intermediate stack state.
#[track_caller]
pub fn run(program: &Arc<Program>, host: &mut impl Host, budget: u32) -> Result<Vec<i32>, Fault> {
    let mut vm = start(program);
    vm.run(host, &mut Memory::default(), budget)
        .map_err(|error| error.fault)?;
    Ok(vm.result().expect("expected the entry function to return"))
}
