//! Observe native arguments across every decoded event branch. Unknown values
//! remain unknown; this analysis never executes a script or guesses saved state.
use crate::{NativeCall, Op, Program, ProgramError, scenario, semantics::NativeRegistry};
use std::collections::{BTreeMap, BTreeSet};

mod expressions;
mod skit;
pub use expressions::finite_arguments;

/// Observed native arguments indexed by the PC of the call.
pub type Arguments = BTreeMap<u32, Vec<Option<i32>>>;

#[derive(Default)]
pub struct AudioSelectors {
    pub music: BTreeSet<u32>,
    pub effects: BTreeSet<u32>,
    pub voices: BTreeSet<u32>,
    pub dynamic: bool,
}

/// Numeric audio operands and inline dialogue cues. Named operands have their
/// own entries in the program's asset table.
pub fn audio_selectors(
    program: &Program,
    analysis: &scenario::Analysis,
) -> Result<AudioSelectors, Error> {
    use NativeCall::*;
    let queries = [
        (AudioCommand, 0),
        (PlayVoice, 0),
        (PlaySoundSimple, 0),
        (PlaySound, 0),
        (PlayActorSound, 1),
        (SetActorAmbientSound, 1),
    ];
    let arguments = observed_arguments(
        &analysis.basic_blocks(),
        queries.map(|(call, index)| (call, Some(index))),
        |pc| Ok(program.instruction(pc).unwrap().0),
        None,
    )?;
    let mut audio = AudioSelectors::default();
    let mut collect = |target: &mut BTreeSet<u32>, value: Option<i32>| match value {
        Some(id) if id >= 0 => {
            target.insert(id as u32);
        }
        Some(_) => {} // Stop, suspend and resume.
        None => audio.dynamic = true,
    };
    for ((call, index), rows) in queries.into_iter().zip(arguments) {
        let target = match call {
            AudioCommand => &mut audio.music,
            PlayVoice => &mut audio.voices,
            _ => &mut audio.effects,
        };
        for row in rows.into_values() {
            collect(target, row[index]);
        }
    }
    // PlayVoice ignores selectors without an archive. Inline voices use the entire ID.
    audio.voices.retain(|voice| voice >> 16 != 0);
    for token in program
        .messages()
        .iter()
        .flat_map(|message| &message.tokens)
    {
        if let crate::message::Token::Control { opcode, expression } = token
            && *opcode == symphonia_constants::MessageControl::Voice.raw()
        {
            collect(&mut audio.voices, expression.constant());
        }
    }
    Ok(audio)
}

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

/// `analysis` must describe the same validated scenario program as `program`.
pub fn analyzed_arguments(
    program: &Program,
    analysis: &scenario::Analysis,
    call: NativeCall,
) -> Result<Arguments, Error> {
    observed_arguments(
        &analysis.basic_blocks(),
        [(call, None)],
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
        [(call, None)],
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
    skit_selectors(analysis, messages, queries.map(|call| (call, None)))
}

/// Skip known named arguments already captured from the program's asset table.
/// Unknown dynamic selectors still require the usual conservative fallback.
pub fn skit_selectors<const N: usize>(
    analysis: &scenario::Analysis,
    messages: &[crate::message::Message],
    queries: [(NativeCall, Option<usize>); N],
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
    queries: [(NativeCall, Option<usize>); N],
    mut operation: impl FnMut(u32) -> Result<Op, ProgramError>,
    effects: Option<&skit::Effects>,
) -> Result<[Arguments; N], Error> {
    let registry = NativeRegistry::gqseaf();
    let queries = queries.map(|(call, selector)| {
        let procedure = registry.get(call.into()).expect("catalogued native call");
        (call, procedure.arguments.len(), selector)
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
                for ((call, count, selector), found) in queries.iter().zip(&mut values) {
                    if opcode == *call as u8
                        && !selector.is_some_and(|i| expressions.named_argument(*count, i))
                    {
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
