//! Normalize Steam scenario storage at import, keeping the shared VM format.
use crate::prelude::{BTreeSet, lookup};
use anyhow::{Context, Result};
use resonance_content::Required;
#[cfg(test)]
use resonance_content::observe;
use std::borrow::Cow;
use symphonia_constants::MessageControl;
use symphonia_script::compiler::scenario::{Binary, Context as ScriptContext};
pub use symphonia_script::message::TextEncoding;
use symphonia_script::{message::OffsetTable, scenario, scenario::calls};
mod actor_coordinates;
mod audio;
pub(crate) use calls::{AudioSelectors as Media, message_voices};
mod definitions;
mod input;
mod text;
#[cfg(test)]
pub(crate) use definitions::cook_scripts;
pub(crate) use definitions::{cook_menu, definitions};
mod localization;
pub(crate) use localization::{cook, treasure};
mod patch;
#[cfg(test)]
mod trial;

pub(crate) fn code_digest(code: &[u8]) -> String {
    use sha2::{Digest, Sha256};
    Sha256::digest(code)
        .iter()
        .map(|byte| format!("{byte:02x}"))
        .collect()
}

/// Keep only the live dependency graph and voice selectors after lifting.
pub(crate) struct Script {
    pub(crate) analysis: scenario::Analysis,
    /// Dialogue in another language can select a different recording.
    pub(crate) voices: BTreeSet<Option<i32>>,
}

impl Script {
    pub fn media(&self) -> Result<Media> {
        Ok(calls::audio_selectors(&self.analysis, false)?)
    }

    pub fn skit_effects(&self, id: u16) -> Result<BTreeSet<u32>> {
        let audio = calls::audio_selectors(&self.analysis, true)?;
        (!audio.voices.contains(&None)).require_with(|| format!("dynamic skit voice {id}"))?;
        Ok(audio.effects)
    }
}

/// Keep executable PCs and registry entries intact while converting storage
/// to the shared VM byte order and auxiliary text to UTF-8.
pub(crate) fn normalize(bytes: &[u8], encoding: TextEncoding) -> Result<Vec<u8>> {
    (8..=symphonia_script::scenario::BINARY_LIMIT)
        .contains(&bytes.len())
        .require("invalid Steam scenario length")?;
    let mut result = bytes.to_vec();
    swap_words(&mut result[..8]);
    let header = symphonia_script::scenario::parse_header(&result)?;
    let registry_end = 8 + usize::from(header.registry_count) * 12;
    let code_start = header.code_base();
    let code_end = if header.auxiliary_words == 0 {
        bytes.len()
    } else {
        header.auxiliary_offset()
    };
    (registry_end <= code_start
        && code_start <= code_end
        && code_end <= bytes.len()
        && code_end.is_multiple_of(2))
    .require("invalid Steam scenario regions")?;
    for field in result[8..registry_end].chunks_exact_mut(4) {
        field.reverse();
    }
    swap_words(&mut result[code_start..code_end]);
    text::normalize(result, code_end, encoding)
}

fn swap_words(bytes: &mut [u8]) {
    for word in bytes.chunks_exact_mut(2) {
        word.swap(0, 1);
    }
}

// A one-byte literal followed by the native expression terminator.
pub(super) fn control(op: MessageControl, value: u8) -> [u8; 7] {
    [op.raw(), value, 0, 0, 0x30, 0xff, 0x20]
}

/// Localized control codes use native bytes before conversion to UTF-8.
/// Only message bodies and their little-endian offsets can change.
pub(super) struct NativeMessages<'a> {
    prefix: &'a [u8],
    pub lines: Vec<&'a [u8]>,
}

impl<'a> NativeMessages<'a> {
    pub fn read(bytes: &'a [u8]) -> Result<Self> {
        let start = usize::from(crate::pe::half(bytes, 4)?) * 2;
        let region = lookup!(bytes[start..] => "invalid Steam message offset")?;
        if start == 0 || region.is_empty() || region.starts_with(&[0; 4]) {
            return Ok(Self {
                prefix: bytes,
                lines: Vec::new(),
            });
        }
        let table = OffsetTable::little_endian(region, 4).context("invalid Steam message table")?;
        Ok(Self::at(bytes, start, table))
    }

    /// Equal offsets retain a run of empty aliases followed by their one body.
    /// Both source corrections and translated help retain this slot ordering.
    fn at(bytes: &'a [u8], start: usize, mut table: OffsetTable) -> Self {
        let (prefix, region) = bytes.split_at(start);
        table.offsets.push(region.len());
        let lines = table
            .offsets
            .windows(2)
            .map(|p| &region[p[0]..p[1]])
            .collect();
        Self { prefix, lines }
    }

    fn emit(
        &self,
        order: fn(u32) -> [u8; 4],
        mut edit: impl FnMut(usize, &'a [u8]) -> Result<Cow<'a, [u8]>>,
    ) -> Result<Vec<u8>> {
        let start = self.prefix.len();
        let mut result = self.prefix.to_vec();
        result.resize(start + self.lines.len() * 4, 0);
        for (slot, &body) in self.lines.iter().enumerate() {
            let at = start + slot * 4;
            let offset = u32::try_from(result.len() - start)?;
            result[at..at + 4].copy_from_slice(&order(offset));
            result.extend_from_slice(&edit(slot, body)?);
        }
        Ok(result)
    }

    pub fn rewrite(
        &self,
        edit: impl FnMut(usize, &'a [u8]) -> Result<Cow<'a, [u8]>>,
    ) -> Result<Vec<u8>> {
        self.emit(u32::to_le_bytes, edit)
    }
}

pub(super) fn expression_length(bytes: &[u8]) -> Result<usize> {
    let words = bytes
        .chunks_exact(2)
        .take(2048)
        .position(|word| word == [0xff, 0x20])
        .context("unterminated Steam message expression")?;
    Ok((words + 1) * 2)
}

pub(super) fn decode_line(
    body: &[u8],
    encoding: TextEncoding,
) -> Result<symphonia_script::message::Message> {
    let mut line = body.to_vec();
    normalize_body(&mut line, encoding)?;
    Ok(symphonia_script::message::parse_body(&line, 0, encoding)?.0)
}

fn normalize_body(body: &mut [u8], encoding: TextEncoding) -> Result<()> {
    let mut at = 0;
    while let Some(&byte) = body.get(at) {
        at += 1;
        match byte {
            0 => return Ok(()),
            1..=9 | 0x11 | 0x12 => {
                let length = expression_length(&body[at..])?;
                swap_words(&mut body[at..at + length]);
                if byte == 6
                    && let [0, frame, 0x30, 0, 0x20, 0xff] = body[at..at + length]
                {
                    // Field text also uses Back and the right-stick diagram,
                    // which have separate frames outside the menu mapping.
                    let glyph = match frame {
                        34 => 23,
                        40 => 24,
                        _ => crate::menu_art::BUTTON_FRAMES
                            .iter()
                            .position(|&id| id == usize::from(frame))
                            .with_context(|| {
                                format!("unknown Steam dialogue button frame {frame}")
                            })?,
                    };
                    body[at - 1] = MessageControl::InputGlyph.raw();
                    body[at + 1] = glyph as u8;
                }
                at += length;
            }
            byte if encoding.is_lead_byte(byte) => {
                body.get(at)
                    .is_some_and(|&byte| byte != 0)
                    .require("truncated Steam message character")?;
                at += 1;
            }
            _ => (),
        }
    }
    anyhow::bail!("unterminated Steam message")
}

#[cfg(test)]
mod tests {
    use super::trial::{constant, message, text};
    use super::*;
    use symphonia_script::{Program, message};

    fn decode(bytes: &[u8], encoding: TextEncoding) -> Result<Binary> {
        Ok(Script::prepare(&normalize(bytes, encoding)?, ScriptContext::Battle)?.0)
    }

    fn compile(script: &Binary) -> Result<Program> {
        let bytes = script.analysis().data.as_ref();
        let (program, analysis) = trial::round_trip("world", bytes, ScriptContext::World)?;
        assert_eq!(&*analysis.data, bytes);
        Ok(program)
    }

    #[test]
    fn source_identifier_encodings_become_utf8_before_runtime_loading() -> Result<()> {
        use TextEncoding::{ShiftJis, WesternWithShiftJisSymbols as Mixed, Windows1252};
        let sjis = encoding_rs::SHIFT_JIS.encode("羽").0;
        for (text, encoding, expected) in [
            (sjis.as_ref(), ShiftJis, "羽"),
            (b"\x81\x91\x81\x92", ShiftJis, "￠￡"),
            (b"\x81\x91\x81\x92\x81\xcd\x81?", Mixed, "∀♪∀？"),
            (b"\x82\xa0", Mixed, "あ"),
            (b"clich^d", Mixed, "clichéd"),
            (b"\xb5\xcc\xde\xbc\xde\xaa\xb8\xc404", Mixed, "ｵﾌﾞｼﾞｪｸﾄ04"),
            (b"caf\xe9", Windows1252, "café"),
        ] {
            let script = decode(&message(text), encoding)?;
            assert_eq!(compile(&script)?.string(0).as_deref(), Some(expected));
        }
        Ok(())
    }

    #[test]
    fn registry_and_aliased_unaligned_message_expressions_keep_their_values() -> Result<()> {
        let header = crate::battle_fixtures::native_row!(30;
            0 => 10u16, 4 => 11u16, 6 => 1u16, 8 => 1u32, 12 => 0x12345678u32,
            20 => 0x20ffu16, 22 => 8u32, 26 => 8u32);
        let mut native = header.to_vec();
        native.extend(b"Hi\x1f\x09");
        for word in [0x0200_u16, 0x1234, 0x000b, 0x3000, 0x20ff] {
            native.extend(word.to_le_bytes());
        }
        native.extend(b"!\0");
        let canonical = normalize(&native, TextEncoding::ShiftJis)?;
        let program = Program::decode(&canonical)?;
        assert_eq!(program.event(1, 0x12345678), Some(0));
        let messages = message::parse(&canonical[22..])?;
        observe!("aliased registry messages";
            messages.len() => 2;
            messages[0] => messages[1];
            messages[0].tokens[1] => constant(9,0x000b1234);
            messages[0].tokens[0] => text("Hi");
        );
        Ok(())
    }

    #[test]
    fn malformed_regions_and_expressions_are_rejected() {
        let invalid = message(&[9, 0]);
        for bytes in [&[][..], &[4, 0, 0, 0, 3, 0, 0, 0], &invalid] {
            assert!(
                normalize(bytes, TextEncoding::ShiftJis).is_err(),
                "{bytes:?}"
            );
        }
        // Unknown programs are never repaired merely for having a bad branch.
        let branch = [4, 0, 0, 0, 0, 0, 0, 0, 1, 0x20, 0xff, 0xff];
        assert!(decode(&branch, TextEncoding::ShiftJis).is_err());
    }

    #[test]
    fn scenarios_preserve_mixed_text_around_control_expressions() -> Result<()> {
        // A trailing accent abuts the control expression. Mistaking it for
        // a Shift-JIS lead byte would also corrupt the numeric byte order.
        let native = message(b"Z\xe9los: s\x9cur n\x81\x8b1\x81\xcd\x81\x92 clich\xe9d caf\xe9\x09\x01\x00\x00\x30\xff\x20! \x81gOK\x81h\x82\xa0");
        let expected = [
            text("Zélos: sœur n°1∀♪ clichéd café"),
            constant(9, 1),
            text("! “OK”あ"),
        ];
        for name in ["field.bin_", "world.bin", "FC_W001.skp"] {
            let script = decode(&native, crate::source::scenario_encoding(name))?;
            assert_eq!(compile(&script)?.messages()[0].tokens, expected, "{name}");
        }
        observe!(crate::source::scenario_encoding("fc_c004.SKP") => TextEncoding::ShiftJis);
        Ok(())
    }

    #[test]
    fn tutorial_buttons_survive_cooking_and_scenario_roundtrip() -> Result<()> {
        let buttons = [0, 10, 26, 34, 40].map(|frame| [6, frame, 0, 0, 0x30, 0xff, 0x20]);
        let script = decode(&message(buttons.as_flattened()), TextEncoding::Windows1252)?;
        let expected = [0, 27, 16, 23, 24].map(|value| constant(0x13, value));
        assert_eq!(compile(&script)?.messages()[0].tokens, expected);
        Ok(())
    }
}
