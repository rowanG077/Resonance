//! Exercise a translated script through the real VM. Fixtures declare just
//! the services a given scenario may invoke, with the original call arities.
use anyhow::Result;
pub(super) use std::sync::Arc;
pub(super) use symphonia_script::{
    NativeCall::{self, *},
    Program, Width,
    vm::{Memory, Vm},
};
use symphonia_script::{
    message::{Expression, Token},
    vm::{Host, NativeBindings, NativeResult, RunEvent},
};

pub(super) fn normalize(bytes: &[u8]) -> Result<Vec<u8>> {
    let (script, _) = super::Script::prepare(bytes, super::ScriptContext::Field)?;
    Ok(script.analysis().data.to_vec())
}

pub(super) fn round_trip(
    owner: &str,
    bytes: &[u8],
    context: super::ScriptContext,
) -> Result<(Program, symphonia_script::scenario::Analysis)> {
    let scripts = super::definitions()?;
    let binary = super::Binary::decode_utf8(bytes)?;
    let (path, source) = scripts.scenario_file_utf8(owner, &binary, context)?;
    assert_eq!(path, format!("{owner}/scenario.sym"));
    scripts.compile(&path, &source)
}

pub(super) fn text(value: &str) -> Token {
    Token::Text { text: value.into() }
}

pub(super) fn constant(opcode: u8, value: i32) -> Token {
    Token::Control {
        opcode,
        expression: Expression::Constant(value),
    }
}

pub(super) fn auxiliary(region: &[u8]) -> Vec<u8> {
    [b"\x04\0\0\0\x05\0\0\0\xff\x20".as_slice(), region].concat()
}

pub(super) fn message(body: &[u8]) -> Vec<u8> {
    auxiliary(&[4u32.to_le_bytes().as_slice(), body, &[0]].concat())
}
/// Each test specifies the exact ordered service calls. An extra native,
/// a repeated read, a wrong argument or an unconsumed expectation all fail.
pub(super) struct Trace {
    expected: std::collections::VecDeque<(NativeCall, Vec<i32>)>,
    pub value: i32,
    pub contexts: Vec<i32>,
}

impl Trace {
    fn dispatch(
        &mut self,
        call: NativeCall,
        args: &[i32],
        memory: &Memory,
    ) -> Result<NativeResult, String> {
        let Some((op, expected)) = self.expected.pop_front() else {
            return Err(format!("unexpected {call:?}{args:?}"));
        };
        assert_eq!((call, args), (op, expected.as_slice()));
        let response = match call {
            SetActorProperty => Some(std::mem::replace(&mut self.value, args[2])),
            GetActorProperty | ReadMappedInput => Some(self.value),
            ConfigureSession => Some(3),
            RandomMod => Some(4),
            GetScenarioTicks => Some(1234),
            SpawnEvent | ReleaseEvent => {
                self.contexts.push(
                    memory
                        .read(symphonia_script::COMPILER_TRANSIENT_BYTE, Width::S8)
                        .map_err(|error| error.to_string())?,
                );
                (call == SpawnEvent).then_some(777)
            }
            _ => None,
        };
        Ok(NativeResult::Continue(response.map(Into::into)))
    }
}
macro_rules! services {
    ($($name:ident($count:literal) => $returns:literal),+ $(,)?) => {
        NativeBindings::<Self>::new()$(.register($name as u8, $count, $returns, |host, args, memory| {
            host.dispatch($name, args, memory)
        }))+
    };
}
impl Host for Trace {
    const NATIVES: NativeBindings<Self> = services! {
        PlaySoundSimple(2) => false, PlaySound(4) => false,
        PlayActorSound(4) => false, SetActorAmbientSound(4) => false,
        SetActorProperty(3) => true, GetActorProperty(2) => true,
        ConfigureSession(2) => true, RandomMod(1) => true,
        ReadMappedInput(2) => true, GetScenarioTicks(0) => true,
        SpawnEvent(1) => true, ReleaseEvent(1) => false,
    };
}

/// Keep the caller's pending argument and assignment on the stack while
/// invoking a service. Operands are source expressions, not evaluated values.
pub(super) fn invoke(mut code: Vec<u16>, opcode: u16, operands: &[&[u16]]) -> Vec<u16> {
    for operand in operands {
        code.extend_from_slice(operand);
        code.extend([0x3000, 0x4000]);
    }
    code.push(opcode);
    code
}

pub(super) fn fixture(code: impl IntoIterator<Item = u16>) -> Vec<u8> {
    [4u16, 0, 0, 0]
        .into_iter()
        .chain(code)
        .flat_map(u16::to_be_bytes)
        .collect()
}

pub(super) fn memory(words: &[(u16, i32)]) -> Result<Memory> {
    let mut memory = Memory::default();
    for &(at, value) in words {
        memory.write(at, Width::S32, value)?;
    }
    Ok(memory)
}

pub(super) fn execute(
    program: &Arc<Program>,
    mut memory: Memory,
    limit: u32,
    value: i32,
    expected: &[(NativeCall, &[i32])],
) -> Result<(Trace, Memory, Vm)> {
    let mut host = Trace {
        expected: expected
            .iter()
            .map(|&(op, args)| (op, args.to_vec()))
            .collect(),
        value,
        contexts: Vec::new(),
    };
    let mut vm = Vm::new(program.clone(), program.entry())?;
    let event = vm.run(&mut host, &mut memory, limit)?.event;
    resonance_content::observe!(format_args!("pending calls {:?}", host.expected);
        event => RunEvent::Halted; host.expected.is_empty();
    );
    Ok((host, memory, vm))
}

#[track_caller]
pub(super) fn caller(vm: &Vm, values: usize, expression: i32) {
    assert_eq!((vm.value_depth(), vm.argument_depth()), (values, 1));
    assert_eq!(vm.expression(), Some(expression));
}
