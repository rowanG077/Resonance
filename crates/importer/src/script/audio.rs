//! Packed source sound IDs become ordinary shared cue IDs in the cooked code.
//! Pure expressions are replayed with ordinary calculator operations; no VM
//! instructions, scratch globals or edition-dependent native handlers are needed.
use crate::prelude::*;
use symphonia_script::{
    NativeCall, Op, Program, scenario,
    scenario::calls::{self, Arguments, SOUNDS, sound_argument},
};

pub(crate) use calls::{AudioSelectors as Media, message_voices};

/// Decode once while collecting a scene's audio dependencies.
pub(crate) struct Script {
    pub(crate) program: Program,
    pub(crate) analysis: scenario::Analysis,
    /// Dialogue in another language can select a different recording.
    pub(crate) voices: BTreeSet<Option<i32>>,
}

impl Script {
    pub fn read(bytes: &[u8]) -> Result<Self> {
        let (program, analysis) = Program::decode_with_analysis_utf8(bytes)?;
        let voices = message_voices(program.messages()).collect();
        Ok(Self {
            program,
            analysis,
            voices,
        })
    }

    pub(super) fn resolved(
        &self,
        calls: &[NativeCall],
        limit: Option<u32>,
    ) -> Result<Vec<calls::Call>> {
        Ok(calls::replayable_calls(
            &self.program,
            &self.analysis,
            limit,
            calls,
        )?)
    }

    pub fn known(&self, call: NativeCall) -> Result<Arguments> {
        Ok(calls::analyzed_arguments(
            &self.program,
            &self.analysis,
            call,
        )?)
    }

    pub fn media(&self) -> Result<Media> {
        Ok(calls::audio_selectors(
            &self.program,
            &self.analysis,
            false,
        )?)
    }

    pub fn skit_effects(&self, id: u16) -> Result<BTreeSet<u32>> {
        let audio = calls::audio_selectors(&self.program, &self.analysis, true)?;
        ensure!(!audio.voices.contains(&None), "dynamic skit voice {id}");
        Ok(audio.effects)
    }
}

pub(crate) fn normalize(script: &mut Script) -> Result<()> {
    let program = &script.program;
    let mut replacements = BTreeMap::new();
    for call in script.resolved(&SOUNDS, None)? {
        let position = sound_argument(call.native);
        let arguments = call.arguments.context("sound arguments cross a branch")?;
        let argument = &arguments[position];
        let pc = call.pc;
        let mut code = Vec::new();
        let original = if let Some(value) = argument.value {
            let mapped = if value as u16 == u16::MAX {
                -1
            } else {
                i32::from(crate::audio_effects::id(value as u16)?)
            };
            code.extend(literal(mapped));
            // The next literal replaces the expression before anything can
            // reuse it. Keep the original call readable by changing only its ID.
            if let Some(producer) = argument.literal_pc(program)
                && let Some(next) = arguments[position + 1].literal_pc(program)
                && program.instruction(argument.pc) == Some((Op::Argument, next))
            {
                declare!(replacements, producer => code, "sound literal has conflicting owners");
                continue;
            }
            literal(value)
        } else {
            let original = argument
                .expression
                .as_ref()
                .with_context(|| format!("sound ID at PC {pc:#x} is not a pure expression"))?;
            // The native consumer uses the low unsigned word,
            // even when an S16 script load sign-extends a stream
            // selector. For u = x & FFFF, lower to
            // u + 512 - (u >= 8000)*1200 - (u == FFFF)*F000.
            // This retains the native FFFF stop sentinel as -1.
            let mut unsigned = original.clone();
            unsigned.extend(literal(0xffff));
            unsigned.push(0x3036);
            code.extend_from_slice(&unsigned);
            code.extend(literal(512));
            code.push(0x3031);
            for (test, compare, adjustment) in [(0x8000, 0x3023, 0x1200), (0xffff, 0x3020, 0xf000)]
            {
                code.extend_from_slice(&unsigned);
                code.extend(literal(test));
                code.push(compare);
                code.extend(literal(adjustment));
                code.extend([0x3033, 0x3032]);
            }
            original.clone()
        };
        code.extend([0x3000, 0x4000]);
        // Later arguments and the caller see the original expression.
        code.extend(original);
        code.push(0x3000);
        if let Some(previous) = replacements.insert(argument.pc, code.clone()) {
            ensure!(previous == code, "sound argument has conflicting owners");
        }
    }
    script.apply(replacements)
}

pub(super) fn literal(value: i32) -> Vec<u16> {
    if (-128..=127).contains(&value) {
        vec![u16::from(value as u8)]
    } else if (0..=65535).contains(&value) {
        vec![0x0300, value as u16]
    } else {
        vec![0x0200, value as u16, (value >> 16) as u16]
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::script::trial::*;

    #[test]
    fn sounds_preserve_caller_state_and_reused_arguments_without_vm_extensions() -> Result<()> {
        for (call, position) in [
            (NativeCall::PlaySoundSimple, 0),
            (NativeCall::PlaySound, 0),
            (NativeCall::PlayActorSound, 1),
            (NativeCall::SetActorAmbientSound, 1),
        ] {
            let arity = call.procedure().arguments.len();
            for dynamic in [false, true] {
                for id in [-1, 0xffff, 0, 28, 0x123, 0x8001, -32767, 0x1001c] {
                    let mut code = literal(321);
                    code.extend([0x3000, 0x4000, 0x1200, 0x110]); // Outer argument and value.
                    code.extend([42, 0x3000, 0x4000].repeat(position));
                    if dynamic {
                        // Pure indexed memory, unknown until the event runs.
                        code.extend([0x1200, 0x100, 0x1200, 0x108, 0x300f]);
                    } else {
                        code.extend(literal(id));
                    }
                    code.push(0x3000);
                    // Later parameters deliberately reuse the original expression.
                    code.extend(std::iter::repeat_n(0x4000, arity - position));
                    let mut expected = vec![id; arity];
                    expected[..position].fill(42);
                    expected[position] = if id as u16 == u16::MAX {
                        -1
                    } else {
                        i32::from(crate::audio_effects::id(id as u16)?)
                    };
                    code.extend([0x2000 | call as u16, 0x20ff]);
                    let mut script = Script::read(&fixture(code))?;
                    normalize(&mut script)?;
                    let program = Arc::new(script.program);
                    let initial = [
                        (0x20, 777),
                        (0x100, 999),
                        (0x104, id),
                        (0x108, 1),
                        (0x110, 1234),
                    ];
                    let result =
                        execute(&program, memory(&initial)?, 1000, 0, &[(call, &expected)]);
                    let (_, memory, vm) =
                        result.with_context(|| format!("{call:?}, {id:#x}, dynamic={dynamic}"))?;
                    caller(&vm, 1, id);
                    assert_eq!(memory.read(0x20, Width::S32)?, 777);
                    assert_eq!(memory.read(0x104, Width::S32)?, id);
                    assert_eq!(memory.read(0x110, Width::S32)?, 1234);
                }
            }
        }
        Ok(())
    }
}
