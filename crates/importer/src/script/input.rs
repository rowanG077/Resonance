//! Adapt source input masks using ordinary GC bytecode and its existing native.
//! The engine continues to sample logical GameCube actions.
use super::Script;
use crate::prelude::*;
use crate::source::Language;
use symphonia_constants::{
    DialogueAnchor, DialogueFlag, DialogueGrid, DialogueSlot, EventKind, MessageControl,
};
use symphonia_script::compiler::scenario::Context as ScriptContext;
use symphonia_script::scenario::calls::Call;
use symphonia_script::{NativeCall, Op};

const RESULT: u16 = 0x20;
// The first 0x2000 bytes hold variables. The message buffer follows.
// Skits and fields copy only the variable region, so reserve GC-only
// transient storage outside it. Each skit starts with input context
// zero because the variable copy excludes this byte.
const SOURCE_VARIABLE_BYTES: u32 = 0x2000;
const INPUT_CONTEXT: u16 = symphonia_script::COMPILER_TRANSIENT_BYTE;
const MAPPED: &[(u16, u32)] = &[
    (1, 4),
    (2, 8),
    (4, 2),
    (8, 1),
    (0x10, 0x10000),
    (0x40, 0x40000),
    (0x100, 0x20),
    (0x200, 0x80),
    (0x1000, 0x20000),
];
const RAW: &[(u16, u32)] = &[
    (1, 4),
    (2, 8),
    (4, 2),
    (8, 1),
    (0x10, 0x20),
    (0x20, 0x200),
    (0x40, 0x100),
    (0x100, 0x1000),
    (0x200, 0x2000),
    (0x400, 0x4000),
    (0x800, 0x8000),
    (0x1000, 0x10),
];
// The recorder distinguishes stick and D-pad horizontal movement. Field input
// merges them, so use the other axis for hundreds. Each binding pairs the
// sampled button with its Steam mask and the glyph for the same action.
const SKIT_RECORDER: [(u16, u32, u8); 9] = [
    (1, 0x400, 4),        // left: -1
    (2, 0x800, 3),        // right: +1
    (4, 4, 2),            // down: -100
    (8, 8, 1),            // up: +100
    (0x40, 0x40000, 14),  // previous: -10
    (0x20, 0x200000, 16), // next: +10
    (0x100, 0x80, 6),     // confirm: play
    (0x200, 0x20, 8),     // cancel: exit
    (0x1000, 0x20, 18),   // start: exit
];
// The bridge race and lightning temple both count repeated Confirm presses
// as 0x80. The race also reads both shoulders without spawning an event.
const TAPPING: &[(u16, u32)] = &[
    (0x100, 0x80),     // confirm
    (0x40, 0x40000),   // previous: steer left
    (0x20, 0x200000),  // next: steer right
    (0x1000, 0x20000), // start: quit
];

// The recorder is linked into multiple fields under the same spawned event.
// Its caller, dialogue indices and local storage vary between programs.
#[derive(Default)]
pub(crate) struct RecorderHelp(BTreeSet<usize>);

impl RecorderHelp {
    fn detect(script: &Script, calls: &[Call]) -> Result<Self> {
        if script
            .program
            .event(EventKind::Spawned.raw().into(), 4445)
            .is_none()
        {
            return Ok(Self::default());
        }
        requirements!("missing skit recorder catalogue" =>
            calls
                .iter()
                .any(|call| call.native == NativeCall::GetReplaySkit)
        );
        // The four progress displays all use the same fixed window. Their
        // secondary messages contain the controls, with field-local indices.
        let flags = DialogueFlag::AutoSide.raw() | DialogueFlag::AutoPages.raw();
        let window = [
            Some(i32::from(DialogueSlot::Main.raw())),
            Some(i32::from(flags)),
            Some(DialogueAnchor::ScreenGrid.raw()),
            Some(i32::from(DialogueGrid::BottomCenter.raw())),
        ];
        let mut slots = BTreeSet::new();
        for call in calls
            .iter()
            .filter(|call| call.native == NativeCall::ConfigureDialogue)
        {
            let args = call
                .arguments
                .as_ref()
                .context("dialogue arguments cross a branch")?;
            if args[..4].iter().map(|arg| arg.value).eq(window) {
                slots.insert(usize::try_from(
                    args[7].value.context("dynamic recorder help")?,
                )?);
            }
        }
        ensure!(slots.len() == 4, "unexpected skit recorder help windows");
        Ok(Self(slots))
    }

    pub(crate) fn is_empty(&self) -> bool {
        self.0.is_empty()
    }

    // Replace the same slots in each canonical UTF-8 table. English is still
    // attached to the executable, while the other tables start at byte zero.
    pub(crate) fn localize(
        &self,
        bytes: &mut Vec<u8>,
        start: usize,
        language: Language,
    ) -> Result<()> {
        if self.is_empty() {
            return Ok(());
        }
        let region = &bytes[start..];
        let table = symphonia_script::message::offset_table(region)?
            .context("missing skit recorder messages")?;
        requirements!("invalid skit recorder message table" =>
            table.entry_bytes == 4, self.0.iter().all(|&slot| slot < table.offsets.len())
        );
        let help = skit_recorder(language);
        let last = *table.offsets.last().unwrap();
        let messages = super::NativeMessages::at(bytes, start, table);
        let mut result = messages.emit(u32::to_be_bytes, |slot, body| {
            let line = if self.0.contains(&slot) {
                &help[..]
            } else {
                body
            };
            Ok(std::borrow::Cow::Borrowed(line))
        })?;
        // Recompute the final halfword padding after resizing the help.
        if !result.len().is_multiple_of(2) {
            if region[last..].ends_with(&[0, 0]) {
                result.pop();
            } else {
                result.push(0);
            }
        }
        *bytes = result;
        Ok(())
    }
}

fn skit_recorder(language: Language) -> Vec<u8> {
    let (play, exit) = match language {
        Language::English => ("Playback", "End"),
        Language::French => ("Lecture", "Quitter"),
        Language::Spanish => ("Ver", "Salir"),
        Language::German => ("Abspielen", "Ende"),
        Language::Italian => ("Esegui", "Esci"),
    };
    let [left, right, down, up, prev, next, play_key, cancel, start] =
        SKIT_RECORDER.map(|row| row.2);
    let control = |op: MessageControl, value| [op.raw(), 0, value, 0x30, 0, 0x20, 0xff];
    let glyph = |id| control(MessageControl::InputGlyph, id);
    let mut body = control(MessageControl::Delay, 0).to_vec();
    body.extend(control(MessageControl::Color, 0));
    body.extend(play.as_bytes());
    body.push(b' ');
    body.extend(glyph(play_key));
    body.push(b'\n');
    body.extend(exit.as_bytes());
    body.push(b' ');
    body.extend(glyph(cancel));
    body.extend(b" / ");
    body.extend(glyph(start));
    for (step, minus, plus) in [(1, left, right), (10, prev, next), (100, down, up)] {
        body.extend(format!("\n-{step} ").as_bytes());
        body.extend(glyph(minus));
        body.extend(format!("  +{step} ").as_bytes());
        body.extend(glyph(plus));
    }
    body.push(0);
    body
}

pub(super) fn normalize(context: ScriptContext, script: &mut Script) -> Result<RecorderHelp> {
    super::actor_coordinates::normalize(script)?;
    let program = &script.program;
    let calls = script.resolved(
        &[
            NativeCall::ReadMappedInput,
            NativeCall::SpawnEvent,
            NativeCall::ReleaseEvent,
            NativeCall::GetReplaySkit,
            NativeCall::ConfigureDialogue,
        ],
        Some(SOURCE_VARIABLE_BYTES),
    )?;
    let recorder = RecorderHelp::detect(script, &calls)?;
    // Only this program's input reads can observe its transient context.
    if !calls
        .iter()
        .any(|call| call.native == NativeCall::ReadMappedInput)
    {
        ensure!(recorder.is_empty(), "missing skit recorder input reads");
        return Ok(recorder);
    }
    let mut recorder_modes = Vec::new();
    let recorder_mask = SKIT_RECORDER.map(|(button, mask, _)| (button, mask));
    let mut replacements = BTreeMap::new();
    // Instrument the argument's existing scalar, before expression-end consumes
    // it. Assignment * 0 + the original scalar preserves its reference, number,
    // stack depth, expression register and pending outer native arguments.
    for call in calls {
        if !matches!(
            call.native,
            NativeCall::SpawnEvent | NativeCall::ReleaseEvent | NativeCall::ReadMappedInput
        ) {
            continue;
        }
        let arguments = call
            .arguments
            .context("input lifecycle arguments cross a branch")?;
        let argument = if call.native == NativeCall::ReadMappedInput {
            &arguments[0]
        } else {
            arguments.last().unwrap()
        };
        native!(producer = argument.end.context("input lifecycle has no expression")? =>
            program.instruction(producer) == Some((Op::Calculate(0), argument.pc)),
            "input lifecycle expression is not adjacent to its argument");
        if call.native != NativeCall::ReadMappedInput {
            let context = if call.native == NativeCall::SpawnEvent {
                5
            } else {
                0
            };
            // Store context without consuming the sampled event argument.
            replacements.insert(
                producer,
                vec![
                    0x1000,
                    INPUT_CONTEXT,
                    context,
                    0x3010,
                    0,
                    0x3033,
                    0x3031,
                    0x3000,
                ],
            );
            continue;
        }
        // Keep the source scalar on the value stack while passing zero.
        replacements.insert(producer, vec![0, 0x3000, 0x4000, 0x3000]);
        replacements.insert(argument.pc, vec![]);
        // Modes may be composed with a pause flag. Raw mode alone requires
        // a literal, because its producer must be rewritten in place.
        let pc = call.pc;
        let mode = arguments[1]
            .value
            .with_context(|| format!("input mode at PC {pc:#x} is dynamic"))?;
        requirements!("unknown input mode {mode:#x}" =>
            matches!(mode, 0 | 1 | 2 | 0x8000 | 0x8001)
        );
        let mut code = Code::default();
        if mode == 2 {
            let literal = arguments[1]
                .literal_pc(program)
                .filter(|_| program.instruction(arguments[1].pc) == Some((Op::Argument, pc)))
                .context("raw input mode needs a direct literal")?;
            let producer = script.analysis.instructions[&literal];
            // Steam mode 2 means raw presses; GC mode 1 means presses. Retain
            // the source expression register after passing the changed argument.
            let mut replacement = Vec::new();
            producer.encoding.write(1, 0, &mut replacement)?;
            replacements.insert(
                producer.pc,
                replacement
                    .as_chunks::<2>()
                    .0
                    .iter()
                    .copied()
                    .map(u16::from_be_bytes)
                    .collect(),
            );
            code.push(mode as u32);
            code.words.push(0x3000);
        }
        code.words
            .extend([0, 0x1200, RESULT, 0x2000 | call.native as u16]);
        // Only the interactive sequences bypass the pause gate in these fields.
        let fixed = match (context, mode) {
            (_, 2) => Some(RAW),
            (_, 0x8000 | 0x8001) if !recorder.is_empty() => {
                recorder_modes.push(mode);
                Some(&recorder_mask[..])
            }
            (ScriptContext::FieldScene(77 | 478), 0x8000 | 0x8001) => Some(TAPPING),
            _ => None,
        };
        code.mask(fixed.unwrap_or(MAPPED));
        if fixed.is_none() {
            // Only these three physical controls depend on native global context.
            // a0 is ignored by the original input service; it is not a context ID.
            for (from, to, contexts, invert) in [
                (0x400, 0x10, &[1, 3, 5][..], true),
                (0x400, 0x40, &[1, 3, 5][..], false),
                (0x800, 0x40, &[1, 3, 5][..], true),
                (0x800, 0x10, &[5][..], false),
                (0x20, 0x200000, &[1, 3, 5][..], false),
            ] {
                code.bit(from, to);
                code.context(contexts);
                if invert {
                    code.words.push(0x3008);
                }
                code.words.extend([0x3033, 0x3037]);
            }
        }
        // Preserve the implicit return cell and one scalar, leaving the
        // caller's expression and pending arguments untouched.
        code.words.extend([0x3010, 0x3031]);
        replacements.insert(pc, code.words);
    }
    // The listener waits for release, then polls presses or held buttons.
    requirements!("unexpected skit recorder input reads" =>
        recorder.is_empty() || recorder_modes == [0x8000, 0x8001, 0x8000]
    );
    script.apply(replacements)?;
    Ok(recorder)
}

#[derive(Default)]
struct Code {
    words: Vec<u16>,
}
impl Code {
    fn push(&mut self, value: u32) {
        self.words.extend(super::audio::literal(value as i32));
    }
    fn context(&mut self, values: &[u16]) {
        for (index, &value) in values.iter().enumerate() {
            self.words.extend([0x1000, INPUT_CONTEXT, value, 0x3020]);
            if index != 0 {
                self.words.push(0x3027);
            }
        }
    }
    fn bit(&mut self, from: u16, to: u32) {
        self.words.extend([0x1200, RESULT]);
        self.push(u32::from(from));
        self.words.push(0x3036);
        let shift = to.trailing_zeros() as i32 - from.trailing_zeros() as i32;
        if shift != 0 {
            self.push(shift.unsigned_abs());
            self.words.push(if shift > 0 { 0x3039 } else { 0x303a });
        }
    }
    fn mask(&mut self, mappings: &[(u16, u32)]) {
        self.words.extend([0, 0x3036]); // Clear the scalar accumulator, leaving RESULT intact.
        for &(from, to) in mappings {
            self.bit(from, to);
            self.words.push(0x3037);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::script::trial::*;

    fn normalize(bytes: &[u8]) -> Result<Vec<u8>> {
        let mut script = Script::read(bytes)?;
        super::normalize(ScriptContext::Field, &mut script)?;
        Ok(script.analysis.data.to_vec())
    }

    fn program(bytes: &[u8]) -> Result<Arc<Program>> {
        Ok(Arc::new(Program::decode_utf8(&normalize(bytes)?)?))
    }

    fn sample(
        program: &Arc<Program>,
        mode: u16,
        mask: i32,
        context: Option<i32>,
        expected: i32,
    ) -> Result<()> {
        let mut initial = Memory::default();
        let (at, width, value, budget) = match context {
            Some(id) => (INPUT_CONTEXT, Width::S8, id, 2000),
            None => (0x100, Width::S32, 1234, 1000),
        };
        initial.write(at, width, value)?;
        let mode = i32::from(mode);
        let args = [0, if mode == 2 { 1 } else { mode }];
        let (_, memory, vm) = execute(program, initial, budget, mask, &[(ReadMappedInput, &args)])?;
        observe!(format_args!("context {context:?}, mode {mode}, mask {mask:#x}");
            memory.read(RESULT, Width::S32)? => expected;
            memory.read(at, width)? => value;
        );
        caller(&vm, 2, mode);
        Ok(())
    }

    fn source(player: u16, mode: u16) -> Vec<u8> {
        let caller = vec![0x0100, 321, 0x3000, 0x4000, 0x1200, 0x100];
        let mode = if mode & 0x8000 != 0 {
            vec![0x0300, mode & 15, 0x0300, 0x8000, 0x3037]
        } else {
            vec![0x0300, mode]
        };
        let mut code = invoke(caller, 0x20b8, &[&[player], &mode]);
        let target = code.len() as u32 + 4;
        // The second jump is retained by the source compiler but never executed.
        code.extend([0x2001, target as u16, 0x2001, target as u16, 0x20ff]);
        let mut bytes = [16u16, 0, 0, 2]
            .into_iter()
            .flat_map(u16::to_be_bytes)
            .collect::<Vec<_>>();
        for record in [[1u32, 42, 0], [1, 43, target]] {
            bytes.extend(record.into_iter().flat_map(u32::to_be_bytes));
        }
        bytes.extend(code.into_iter().flat_map(u16::to_be_bytes));
        let auxiliary = (bytes.len() / 2) as u16;
        bytes[4..6].copy_from_slice(&auxiliary.to_be_bytes());
        bytes.extend_from_slice(b"\0\0\0\x04Buttons\0");
        bytes
    }
    #[test]
    fn input_conversion_uses_existing_vm_and_preserves_caller_state() -> Result<()> {
        for (mode, mask, expected) in [
            (0, 0x100, 0x20),                 // accept
            (1, 0x200, 0x80),                 // cancel
            (0x8001, 0x10, 0x10000),          // skit, ignoring the pause gate
            (0, 0x400, 0x10),                 // ring
            (0, 0x800, 0x40),                 // menu
            (0, 0x100 | 1 | 8, 0x20 | 4 | 1), // simultaneous actions
            (2, 0x100, 0x1000),               // raw press of accept
            (2, 0x1000, 0x10),                // raw press of start
        ] {
            let bytes = normalize(&source(0, mode))?;
            let (path, source) = crate::script::definitions()?.scenario_file_utf8(
                "fields/input",
                &bytes,
                ScriptContext::Field,
            )?;
            let (program, mut analysis) =
                crate::script::definitions()?.compile(&path, std::str::from_utf8(&source)?)?;
            let target = program.event(1, 43).unwrap();
            let program = Arc::new(program);
            observe!(format_args!("lifted input mode {mode:#x}");
                analysis.recover_retained().contains(&(target - 2));
                analysis.instructions[&(target - 2)].target() => Some(target);
                program.messages()[0].tokens => [crate::script::trial::text("Buttons")];
                program.instruction(target).unwrap().0 => Op::End;
            );
            sample(&program, mode, mask, None, expected)?;
        }
        Ok(())
    }

    #[test]
    fn native_context_profiles_ignore_player_and_keep_raw_independent() -> Result<()> {
        for mode in [0, 1, 0x8001, 2] {
            let program = program(&source(1, mode))?;
            for context in [0, 1, 2, 3, 5, 9] {
                for (mask, default, restricted, event, raw) in [
                    (0x400, 0x10, 0x40, 0x40, 0x4000),
                    (0x800, 0x40, 0, 0x10, 0x8000),
                    (0x20, 0, 0x200000, 0x200000, 0x200),
                    (0x400 | 0x800 | 0x20, 0x50, 0x200040, 0x200050, 0xc200),
                ] {
                    let expected = if mode == 2 {
                        raw
                    } else {
                        match context {
                            1 | 3 => restricted,
                            5 => event,
                            _ => default,
                        }
                    };
                    sample(&program, mode, mask, Some(context), expected)?;
                }
            }
        }
        Ok(())
    }

    #[test]
    fn context_writers_preserve_the_caller() -> Result<()> {
        let program = program(&fixture([
            0, 0x3000, 0x4000, 1, 0x3000, 0x4000, 0x20b8, 0x3000, // Read input.
            0x0100, 321, 0x3000, 0x4000, // Pending outer argument.
            0x1200, 0x100, // Live outer assignment reference.
            0x1200, 0x108, 0x3001, 0x3000, 0x4000, 0x2039,
            0x3000, // Consume the native return as in source.
            0, 0x3000, 0x4000, 0x203a, 0x0300, 1500, 0x3000, 0x4000, 0x2039, 0x20ff,
        ]))?;
        let memory = memory(&[(0x100, 5678), (0x108, 42)])?;
        let calls: &[(NativeCall, &[i32])] = &[
            (ReadMappedInput, &[0, 1]),
            (SpawnEvent, &[42]),
            (ReleaseEvent, &[0]),
            (SpawnEvent, &[1500]),
        ];
        let (host, memory, vm) = execute(&program, memory, 1000, 0, calls)?;
        observe!(
            host.contexts => [5,0,5],
            memory.read(0x108, Width::S32)? => 43,
        ); // Source postfix runs once.
        assert_eq!(memory.read(0x100, Width::S32)?, 5678);
        assert_eq!(memory.read(RESULT, Width::S32)?, 777);
        assert_eq!(memory.read(INPUT_CONTEXT, Width::S8)?, 5);
        caller(&vm, 2, 1500);
        Ok(())
    }

    #[test]
    fn calls_without_input_reads_remain_source_bytecode() -> Result<()> {
        // Scene-close state belongs to the common runtime boundary. Keep the
        // original calls, arguments and continuation ordering untouched here.
        let bytes = fixture([
            1, 0x3000, 0x4000, 0x2039, 0x3000, // Spawn event.
            0, 0x3000, 0x4000, 0x203a, // Release event.
            0x0300, 9999, 0x3000, 0x4000, 0x2067, 0x3000, 0x0300, 628, 0x3000, 0x4000, 1, 0x3000,
            0x4000, 0, 0x3000, 0x4000, 0x2083, 2, 0x3000, 0x4000, 0x20ed, 0x3000, 0x4000, 0x20ee,
            0x20ff,
        ]);
        assert_eq!(normalize(&bytes)?, bytes);
        Ok(())
    }

    #[test]
    fn native_variable_copy_keeps_private_skit_context_at_zero() -> Result<()> {
        let mut parent = Memory::default();
        parent.write(INPUT_CONTEXT, Width::S8, 5)?;
        parent.write(0x100, Width::S32, 5678)?;
        parent.write(0x1fff, Width::S8, 73)?;
        let mut child = Memory::default();
        child.copy_from(&parent, 0..SOURCE_VARIABLE_BYTES as u16)?;
        assert_eq!(child.read(INPUT_CONTEXT, Width::S8)?, 0);
        assert_eq!(child.read(0x100, Width::S32)?, 5678);
        assert_eq!(child.read(0x1fff, Width::S8)?, 73);
        let program = program(&source(0, 1))?;
        let (_, child, _) = execute(&program, child, 2000, 0x400, &[(ReadMappedInput, &[0, 1])])?;
        assert_eq!(child.read(RESULT, Width::S32)?, 0x10);
        assert_eq!(parent.read(INPUT_CONTEXT, Width::S8)?, 5);
        Ok(())
    }

    // Model field 237's Gnomelette listener through the first accepted
    // ring press. The Steam script is in gra_d02_bin0001.bin_ and the
    // GameCube script is in section 6. Stop after one input check,
    // before the next iteration or the jump animation. A failed check
    // branches directly to the end of the fixture.
    fn gnomelette_listener(source_mask: u16, timestamp: u16) -> Vec<u8> {
        let mut code = invoke(Vec::new(), 0x2039, &[&[0x0300, 1502]]);
        code.extend([0x3000, 0x1200, 0x600]);
        // The player argument is ignored on Steam.
        let mut code = invoke(code, 0x20b8, &[&[1], &[1, 0x0300, 0x8000, 0x3037]]);
        code.extend([0x3010, 0x3000]);
        code.extend([0x1200, 0x600, 0x0300, source_mask, 0x3036]); // Ring pressed.
        code.extend([0x1200, timestamp, 0, 0x3020, 0x3026, 0x3000, 0x2004]); // No prior timestamp.
        let ticks = 0x2000 | NativeCall::GetScenarioTicks as u16;
        let skip = code.len();
        code.extend([0, 0x1200, timestamp, ticks, 0x3010, 0x3000, 0x20ff]);
        code[skip] = (code.len() - 1) as u16;
        fixture(code)
    }

    #[test]
    fn actual_gnomelette_listener_records_ring_in_spawn_context() -> Result<()> {
        for (edition, source_mask, timestamp, steam) in [
            ("original GC", 0x400, 0x844, false),
            ("original Steam", 0x40, 0x84c, true),
        ] {
            let source = gnomelette_listener(source_mask, timestamp);
            let bytes = if steam { normalize(&source)? } else { source };
            let program = Arc::new(Program::decode_utf8(&bytes)?);
            for (mask, expected_reads) in [(0x400, 1), (0x800, 0)] {
                let player = i32::from(!steam);
                let calls: &[(NativeCall, &[i32])] = &[
                    (SpawnEvent, &[1502]),
                    (ReadMappedInput, &[player, 0x8001]),
                    (GetScenarioTicks, &[]),
                ];
                let (_, memory, _) = execute(
                    &program,
                    Memory::default(),
                    2000,
                    mask,
                    &calls[..2 + expected_reads],
                )?;
                observe!(format_args!("{edition}, input {mask:#x}");
                    memory.read(INPUT_CONTEXT, Width::S8)? => if steam { 5 } else { 0 };
                    memory.read(timestamp, Width::S32)? =>
                        if expected_reads == 1 { 1234 } else { 0 };
                );
            }
        }
        Ok(())
    }

    #[test]
    fn source_variables_stay_inside_the_native_owned_region() {
        for words in [
            vec![0x1000, INPUT_CONTEXT, 0x20ff],
            vec![0x1200, INPUT_CONTEXT - 3, 0x20ff],
            vec![0x1000, 0x1fff, 1, 0x300f, 0x20ff],
        ] {
            let error = normalize(&fixture(words)).unwrap_err();
            assert!(error.to_string().contains("exceeds native variable region"));
        }
    }

    #[test]
    fn unknown_input_modes_are_not_guessed() {
        assert!(normalize(&source(0, 3)).is_err());
        let mut dynamic = source(0, 0);
        // The mode producer becomes a state load instead of a literal.
        dynamic[32 + 9 * 2..32 + 11 * 2].copy_from_slice(&[0x12, 0, 0x01, 0x20]);
        assert!(normalize(&dynamic).is_err());
    }
}
