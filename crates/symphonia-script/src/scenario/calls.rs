//! Observe native arguments across every decoded event branch. Unknown values
//! remain unknown; this analysis never executes a script or guesses saved state.
use crate::{NativeCall, Op, ProgramError, scenario};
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

/// A single point in the current basic block. Arguments are evaluated
/// lazily so unselected calls can still cross block boundaries.
pub struct Site<'a> {
    pub pc: u32,
    pub call: NativeCall,
    state: &'a expressions::Expressions,
}

impl Site<'_> {
    fn named(&self, index: usize) -> bool {
        self.state
            .named_argument(self.call.procedure().arguments.len(), index)
    }
    pub fn arguments(&self) -> Result<Vec<Option<i32>>, Error> {
        self.state
            .arguments(self.call.procedure().arguments.len())
            .ok_or(Error::Arguments {
                call: self.call,
                pc: self.pc,
            })
    }
}

/// Observe script cues without guessing dynamic IDs. Skip named operands
/// already in the asset table. Skits have no music catalogue.
pub fn audio_selectors(analysis: &scenario::Analysis, skit: bool) -> Result<AudioSelectors, Error> {
    let mut audio = AudioSelectors::default();
    visit(analysis, |site| audio.observe(site, skit))?;
    Ok(audio)
}

impl AudioSelectors {
    pub fn observe(&mut self, site: Site<'_>, skit: bool) -> Result<(), Error> {
        use NativeCall::*;
        let call = site.call;
        let index = match call {
            PlayVoice => 0,
            AudioCommand if !skit => 0,
            _ if SOUNDS.contains(&call) => sound_argument(call),
            _ => return Ok(()),
        };
        if !site.named(index) {
            let value = site.arguments()?[index];
            match call {
                PlayVoice => self.voices.push(value),
                AudioCommand => self.music.push(value),
                _ => match value {
                    Some(id) if id >= 0 => {
                        self.effects.insert(id as u32);
                    }
                    Some(_) => {}
                    None => self.dynamic_effects = true,
                },
            }
        }
        Ok(())
    }
}

/// Visit decoded calls in PC order with conservative values for each argument.
pub fn visit(
    analysis: &scenario::Analysis,
    f: impl FnMut(Site<'_>) -> Result<(), Error>,
) -> Result<(), Error> {
    observe(analysis, None, f)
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

/// Observe a supplied canonical instruction view, including retained code when
/// present. This does not make those instructions executable or prove their
/// reachability. Basic-block entries start with unknown stack/memory values.
pub fn decoded_arguments(
    analysis: &scenario::Analysis,
    call: NativeCall,
) -> Result<Arguments, Error> {
    observed_arguments(analysis, [(call, None)], None).map(|[values]| values)
}

/// Observe the original skit's messages and closed spawned-script effects.
/// Skip known named arguments already captured from the program's asset table.
/// Unknown dynamic selectors still require the usual conservative fallback.
pub fn skit_selectors<const N: usize>(
    analysis: &scenario::Analysis,
    messages: &[crate::message::Message],
    queries: [(NativeCall, Option<usize>); N],
) -> Result<[Arguments; N], Error> {
    let effects = skit::Effects::read(analysis, messages)?;
    observed_arguments(analysis, queries, Some(&effects))
}

fn observed_arguments<const N: usize>(
    analysis: &scenario::Analysis,
    queries: [(NativeCall, Option<usize>); N],
    effects: Option<&skit::Effects>,
) -> Result<[Arguments; N], Error> {
    let mut values = queries.map(|_| Arguments::new());
    observe(analysis, effects, |site| {
        for ((target, selector), found) in queries.iter().zip(&mut values) {
            if site.call == *target && !selector.is_some_and(|i| site.named(i)) {
                found.insert(site.pc, site.arguments()?);
            }
        }
        Ok(())
    })?;
    Ok(values)
}

fn observe(
    analysis: &scenario::Analysis,
    effects: Option<&skit::Effects>,
    mut visit: impl FnMut(Site<'_>) -> Result<(), Error>,
) -> Result<(), Error> {
    for start in analysis.labels() {
        let mut expressions = expressions::Expressions::with_memory(
            effects
                .and_then(|effects| effects.entries.get(&start))
                .cloned()
                .unwrap_or_default(),
        );
        for i in analysis.block(start) {
            let pc = i.pc;
            let op = i.operation()?;
            if let Op::Native(opcode) = op
                && let Some(call) = NativeCall::from_opcode(opcode)
            {
                visit(Site {
                    pc,
                    call,
                    state: &expressions,
                })?;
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
