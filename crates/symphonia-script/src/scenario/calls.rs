//! Observe native arguments across every decoded event branch. Unknown values
//! remain unknown; this analysis never executes a script or guesses saved state.
use crate::{NativeCall, Op, Program, ProgramError, scenario, semantics::NativeRegistry};
use std::collections::BTreeMap;

mod expressions;
mod skit;
pub use expressions::finite_arguments;

/// Observed native arguments indexed by the PC of the call.
pub type Arguments = BTreeMap<u32, Vec<Option<i32>>>;

#[derive(Debug, thiserror::Error)]
pub enum Error {
    #[error(transparent)]
    Program(#[from] ProgramError),
    #[error(transparent)]
    Scenario(#[from] scenario::Error),
    #[error(transparent)]
    Message(#[from] crate::message::MessageError),
    #[error("unresolved {call:?} argument stack at PC {pc:#x}")]
    Arguments { call: NativeCall, pc: u32 },
}

pub fn arguments(bytes: &[u8], call: NativeCall) -> Result<Arguments, Error> {
    decoded_arguments(&scenario::Analysis::decode(bytes)?, call)
}

/// `analysis` must describe the same validated legacy program as `program`.
pub fn analyzed_arguments(
    program: &Program,
    analysis: &scenario::Analysis,
    call: NativeCall,
) -> Result<Arguments, Error> {
    observed_arguments(
        &analysis.basic_blocks(),
        [call],
        |pc| Ok(program.instruction(pc).unwrap().0),
        None,
    )
    .map(|[values]| values)
}

/// Observe a supplied canonical instruction view, including retained code when
/// present. This does not make those instructions executable or prove their
/// reachability. Basic-block entries start with unknown stack/memory values.
pub fn decoded_arguments(
    analysis: &scenario::Analysis,
    call: NativeCall,
) -> Result<Arguments, Error> {
    observed_arguments(
        &analysis.basic_blocks(),
        [call],
        |pc| analysis.instructions[&pc].operation(),
        None,
    )
    .map(|[values]| values)
}

/// Observe original skits with their actual messages and closed spawned-script effects.
/// This proves possible source contexts, not reachability or runtime execution.
pub fn skit_arguments(bytes: &[u8], call: NativeCall) -> Result<Arguments, Error> {
    let analysis = scenario::Analysis::decode(bytes)?;
    skit_calls(&analysis, &analysis.messages()?, [call]).map(|[values]| values)
}

/// Observe several native calls during one walk of the original conversation.
/// Messages come from this same scenario and determine the effects of dialogue calls.
pub fn skit_calls<const N: usize>(
    analysis: &scenario::Analysis,
    messages: &[crate::message::Message],
    queries: [NativeCall; N],
) -> Result<[Arguments; N], Error> {
    let blocks = analysis.basic_blocks();
    let effects = skit::Effects::read(analysis, messages, &blocks)?;
    observed_arguments(
        &blocks,
        queries,
        |pc| analysis.instructions[&pc].operation(),
        Some(&effects),
    )
}

fn observed_arguments<const N: usize>(
    blocks: &[scenario::BasicBlock],
    queries: [NativeCall; N],
    mut operation: impl FnMut(u32) -> Result<Op, ProgramError>,
    effects: Option<&skit::Effects>,
) -> Result<[Arguments; N], Error> {
    let registry = NativeRegistry::gqseaf();
    let queries = queries.map(|call| {
        let procedure = registry.get(call.into()).expect("catalogued native call");
        (call, procedure.arguments.len())
    });
    let mut values = queries.map(|_| Arguments::new());
    for block in blocks {
        let mut expressions = expressions::Expressions::with_memory(
            effects
                .and_then(|effects| effects.entries.get(&block.start_pc))
                .cloned()
                .unwrap_or_default(),
        );
        for &pc in &block.instruction_pcs {
            let op = operation(pc)?;
            if let Op::Native(opcode) = op {
                for ((call, count), found) in queries.iter().zip(&mut values) {
                    if opcode == *call as u8 {
                        found.insert(
                            pc,
                            expressions
                                .arguments(*count)
                                .ok_or(Error::Arguments { call: *call, pc })?,
                        );
                    }
                }
            }
            if let Some(effects) = effects {
                effects.step(&mut expressions, op, pc, registry);
            } else {
                expressions.step(op, registry);
            }
        }
    }
    Ok(values)
}
