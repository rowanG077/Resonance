//! Observe native arguments across every decoded event branch. Unknown values
//! remain unknown; this analysis never executes a script or guesses saved state.
use crate::{NativeCall, Op, Program, ProgramError, scenario};
use std::collections::{BTreeMap, BTreeSet};

mod expressions;
mod skit;
pub use expressions::{
    finite_arguments,
    replay::{Argument, Call, replayable_calls},
};

/// Observed native arguments indexed by the PC of the call.
pub type Arguments = BTreeMap<u32, Vec<Option<i32>>>;

/// Selector observations shared by fields, battles and the world. The
/// receiving scene decides which dynamic calls expand into a full catalogue.
#[derive(Default)]
pub struct AudioSelectors {
    pub music: Vec<Option<i32>>,
    pub voices: Vec<Option<i32>>,
    pub effects: BTreeSet<u32>,
    pub dynamic_effects: bool,
}

pub fn message_voices(
    messages: &[crate::message::Message],
) -> impl Iterator<Item = Option<i32>> + '_ {
    messages
        .iter()
        .flat_map(|message| &message.tokens)
        .filter_map(|token| match token {
            crate::message::Token::Control { opcode, expression }
                if *opcode == symphonia_constants::MessageControl::Voice.raw() =>
            {
                Some(expression.constant())
            }
            _ => None,
        })
}

pub const SOUNDS: [NativeCall; 4] = [
    NativeCall::PlaySoundSimple,
    NativeCall::PlaySound,
    NativeCall::PlayActorSound,
    NativeCall::SetActorAmbientSound,
];

pub fn sound_argument(call: NativeCall) -> usize {
    usize::from(matches!(
        call,
        NativeCall::PlayActorSound | NativeCall::SetActorAmbientSound
    ))
}

/// Observe script cues without guessing dynamic IDs. Skip named operands
/// already in the asset table. Skits have no music catalogue.
pub fn audio_selectors(
    program: &Program,
    analysis: &scenario::Analysis,
    skit: bool,
) -> Result<AudioSelectors, Error> {
    use NativeCall::*;
    let mut audio = AudioSelectors::default();
    observe(
        &analysis.basic_blocks(),
        Some(program),
        None,
        |pc, call, state| {
            let index = match call {
                PlayVoice => 0,
                AudioCommand if !skit => 0,
                _ if SOUNDS.contains(&call) => sound_argument(call),
                _ => return Ok(()),
            };
            let count = call.procedure().arguments.len();
            if !state.named_argument(count, index) {
                let args = state
                    .arguments(count)
                    .ok_or(Error::Arguments { call, pc })?;
                match call {
                    PlayVoice => audio.voices.push(args[index]),
                    AudioCommand => audio.music.push(args[index]),
                    _ => match args[index] {
                        Some(id) if id >= 0 => {
                            audio.effects.insert(id as u32);
                        }
                        Some(_) => {} // Stop, suspend and resume.
                        None => audio.dynamic_effects = true,
                    },
                }
            }
            Ok(())
        },
    )?;
    Ok(audio)
}

#[derive(Debug, thiserror::Error)]
pub enum Error {
    #[error("source variable at {0:#x} exceeds native variable region")]
    Variable(u16),
    #[error("source index exceeds script memory")]
    Index,
    #[error(transparent)]
    Program(#[from] ProgramError),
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
        Some(program),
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
    observed_arguments(&analysis.basic_blocks(), [(call, None)], None, None).map(|[values]| values)
}

/// Observe the original skit's messages and closed spawned-script effects.
/// Skip known named arguments already captured from the program's asset table.
/// Unknown dynamic selectors still require the usual conservative fallback.
pub fn skit_selectors<const N: usize>(
    analysis: &scenario::Analysis,
    messages: &[crate::message::Message],
    queries: [(NativeCall, Option<usize>); N],
) -> Result<[Arguments; N], Error> {
    let blocks = analysis.basic_blocks();
    let effects = skit::Effects::read(analysis, messages, &blocks)?;
    observed_arguments(&blocks, queries, None, Some(&effects))
}

fn observed_arguments<const N: usize>(
    blocks: &scenario::Blocks,
    queries: [(NativeCall, Option<usize>); N],
    program: Option<&Program>,
    effects: Option<&skit::Effects>,
) -> Result<[Arguments; N], Error> {
    let mut values = queries.map(|_| Arguments::new());
    observe(blocks, program, effects, |pc, call, state| {
        let count = call.procedure().arguments.len();
        for ((target, selector), found) in queries.iter().zip(&mut values) {
            if call == *target && !selector.is_some_and(|i| state.named_argument(count, i)) {
                found.insert(
                    pc,
                    state
                        .arguments(count)
                        .ok_or(Error::Arguments { call, pc })?,
                );
            }
        }
        Ok(())
    })?;
    Ok(values)
}

fn observe(
    blocks: &scenario::Blocks,
    program: Option<&Program>,
    effects: Option<&skit::Effects>,
    mut visit: impl FnMut(u32, NativeCall, &expressions::Expressions) -> Result<(), Error>,
) -> Result<(), Error> {
    for (start, block) in blocks {
        let mut expressions = expressions::Expressions::with_memory(
            effects
                .and_then(|effects| effects.entries.get(start))
                .cloned()
                .unwrap_or_default(),
        );
        for i in &block.instructions {
            let pc = i.pc;
            let op = match program {
                Some(program) => program.instruction(pc).unwrap().0,
                None => i.operation()?,
            };
            if let Op::Native(opcode) = op
                && let Some(call) = NativeCall::from_opcode(opcode)
            {
                visit(pc, call, &expressions)?;
            }
            if let Some(effects) = effects {
                effects.step(&mut expressions, op, pc);
            } else {
                expressions.step(op);
            }
        }
    }
    Ok(())
}
