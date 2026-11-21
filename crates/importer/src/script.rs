//! Normalize Steam scenario storage at import, keeping the shared VM format.
use crate::prelude::lookup;
use anyhow::{Context, Result, ensure};
use std::borrow::Cow;
use symphonia_constants::MessageControl;
pub use symphonia_script::message::TextEncoding;
mod actor_coordinates;
mod arguments;
mod audio;
pub(crate) use audio::{Script, message_voices, select};
mod definitions;
mod input;
mod text;
pub use definitions::cook_scripts;
pub(crate) use definitions::{cook_menu, definitions};
mod localization;
pub(crate) use localization::{cook, treasure};
mod patch;

pub(crate) fn code_digest(code: &[u8]) -> String {
    use sha2::{Digest, Sha256};
    Sha256::digest(code)
        .iter()
        .map(|byte| format!("{byte:02x}"))
        .collect()
}

/// Prepare canonical bytecode with UTF-8 messages and shared sound selectors.
fn decode(bytes: &[u8], encoding: TextEncoding) -> Result<Script> {
    let mut script = Script::read(&utf8(bytes, encoding)?)?;
    audio::normalize(&mut script)?;
    Ok(script)
}

fn utf8(bytes: &[u8], encoding: TextEncoding) -> Result<Vec<u8>> {
    let bytes = normalize(bytes, encoding)?;
    text::normalize_scenario_text(&bytes, encoding)
}

/// Preserve PCs and all source content while changing numeric storage to the
/// existing canonical bytecode representation. Registry entries and message
/// offsets are 32-bit values; code and control expressions are 16-bit words.
/// Text remains byte-for-byte intact. Script patches are applied separately.
pub(crate) fn normalize(bytes: &[u8], encoding: TextEncoding) -> Result<Vec<u8>> {
    ensure!(
        (8..=symphonia_script::scenario::BINARY_LIMIT).contains(&bytes.len()),
        "invalid Steam scenario length"
    );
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
    ensure!(
        registry_end <= code_start
            && code_start <= code_end
            && code_end <= bytes.len()
            && code_end.is_multiple_of(2),
        "invalid Steam scenario regions"
    );
    for field in result[8..registry_end].chunks_exact_mut(4) {
        field.reverse();
    }
    swap_words(&mut result[code_start..code_end]);
    if header.auxiliary_words != 0 {
        normalize_messages(&mut result[code_end..], encoding)?;
    }
    Ok(result)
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
        let mut offsets = offsets(region, 4).context("invalid Steam message table")?;
        offsets.push(region.len());
        Ok(Self {
            prefix: &bytes[..start],
            lines: offsets.windows(2).map(|p| &region[p[0]..p[1]]).collect(),
        })
    }

    pub fn rewrite(
        &self,
        mut edit: impl FnMut(usize, &'a [u8]) -> Result<Cow<'a, [u8]>>,
    ) -> Result<Vec<u8>> {
        let start = self.prefix.len();
        let mut result = self.prefix.to_vec();
        result.resize(start + self.lines.len() * 4, 0);
        for (slot, &body) in self.lines.iter().enumerate() {
            let offset = u32::try_from(result.len() - start)?;
            let at = start + slot * 4;
            result[at..at + 4].copy_from_slice(&offset.to_le_bytes());
            result.extend_from_slice(&edit(slot, body)?);
        }
        Ok(result)
    }
}

fn offsets(bytes: &[u8], width: usize) -> Option<Vec<usize>> {
    let read = |at: usize| {
        let field = bytes.get(at..)?.get(..width)?;
        Some(if width == 4 {
            u32::from_le_bytes(field.try_into().ok()?) as usize
        } else {
            u16::from_le_bytes(field.try_into().ok()?) as usize
        })
    };
    let size = read(0)?;
    if size == 0 || !size.is_multiple_of(width) || size > bytes.len() || size / width > 65536 {
        return None;
    }
    let mut result = Vec::with_capacity(size / width);
    for at in (0..size).step_by(width) {
        let value = read(at)?;
        if value < size || value >= bytes.len() || result.last().is_some_and(|&last| last > value) {
            return None;
        }
        result.push(value);
    }
    Some(result)
}

pub(super) fn expression_length(bytes: &[u8]) -> Result<usize> {
    let words = bytes
        .chunks_exact(2)
        .take(2048)
        .position(|word| word == [0xff, 0x20])
        .context("unterminated Steam message expression")?;
    Ok((words + 1) * 2)
}

fn normalize_messages(bytes: &mut [u8], encoding: TextEncoding) -> Result<()> {
    if bytes.is_empty() || bytes == [0, 0] || bytes.starts_with(&[0; 4]) {
        return Ok(());
    }
    let (width, mut offsets) = [4, 2]
        .into_iter()
        .find_map(|width| offsets(bytes, width).map(|offsets| (width, offsets)))
        .context("invalid Steam message table")?;
    let table_end = offsets.len() * width;
    for field in bytes[..table_end].chunks_exact_mut(width) {
        field.reverse();
    }
    // Shared message offsets must only be normalized once.
    offsets.dedup();
    for (index, &start) in offsets.iter().enumerate() {
        let end = offsets.get(index + 1).copied().unwrap_or(bytes.len());
        normalize_body(&mut bytes[start..end], encoding)?;
    }
    Ok(())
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
    let mut terminated = false;
    while let Some(&byte) = body.get(at) {
        at += 1;
        match byte {
            0 => {
                terminated = true;
                break;
            }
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
                ensure!(
                    body.get(at).is_some_and(|&byte| byte != 0),
                    "truncated Steam message character"
                );
                at += 1;
            }
            _ => (),
        }
    }
    ensure!(terminated, "unterminated Steam message");
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use symphonia_script::{
        Program,
        message::{self, Expression, Token},
    };

    fn compile(script: &Script) -> Result<Program> {
        let bytes = script.analysis.data.as_ref();
        let (path, source) = definitions()?.scenario_file_utf8(
            "world",
            bytes,
            symphonia_script_compiler::scenario::Context::World,
        )?;
        assert_eq!(path, "world/scenario.sym");
        let (program, analysis) = definitions()?.compile(&path, std::str::from_utf8(&source)?)?;
        assert_eq!(&*analysis.data, bytes);
        Ok(program)
    }

    #[test]
    fn source_identifier_encodings_become_utf8_before_runtime_loading() -> Result<()> {
        let sjis = encoding_rs::SHIFT_JIS.encode("羽").0.into_owned();
        for (text, encoding, expected) in [
            (sjis, TextEncoding::ShiftJis, "羽"),
            (b"\x81\x91\x81\x92".to_vec(), TextEncoding::ShiftJis, "￠￡"),
            (
                b"\x81\x91\x81\x92\x81\xcd\x81?".to_vec(),
                TextEncoding::WesternWithShiftJisSymbols,
                "∀♪∀？",
            ),
            (
                b"\x82\xa0".to_vec(),
                TextEncoding::WesternWithShiftJisSymbols,
                "あ",
            ),
            (
                b"clich^d".to_vec(),
                TextEncoding::WesternWithShiftJisSymbols,
                "clichéd",
            ),
            (
                b"\xb5\xcc\xde\xbc\xde\xaa\xb8\xc404".to_vec(),
                TextEncoding::WesternWithShiftJisSymbols,
                "ｵﾌﾞｼﾞｪｸﾄ04",
            ),
            (b"caf\xe9".to_vec(), TextEncoding::Windows1252, "café"),
        ] {
            let mut native = vec![4, 0, 0, 0, 5, 0, 0, 0, 0xff, 0x20, 4, 0, 0, 0];
            native.extend(text);
            native.push(0);
            let script = decode(&native, encoding)?;
            assert_eq!(compile(&script)?.string(0).as_deref(), Some(expected));
        }
        Ok(())
    }

    #[test]
    fn registry_and_aliased_unaligned_message_expressions_keep_their_values() -> Result<()> {
        let mut native = Vec::new();
        for word in [10_u16, 0, 11, 1] {
            native.extend(word.to_le_bytes());
        }
        for word in [1_u32, 0x12345678, 0] {
            native.extend(word.to_le_bytes());
        }
        native.extend(0x20ff_u16.to_le_bytes());
        native.extend(8_u32.to_le_bytes());
        native.extend(8_u32.to_le_bytes());
        native.extend(b"Hi\x1f\x09");
        for word in [0x0200_u16, 0x1234, 0x000b, 0x3000, 0x20ff] {
            native.extend(word.to_le_bytes());
        }
        native.extend(b"!\0");
        let canonical = normalize(&native, TextEncoding::ShiftJis)?;
        let program = Program::decode(&canonical)?;
        assert_eq!(program.event(1, 0x12345678), Some(0));
        let messages = message::parse(&canonical[22..])?;
        assert_eq!(messages.len(), 2);
        assert_eq!(messages[0], messages[1]);
        assert_eq!(
            messages[0].tokens[1],
            Token::Control {
                opcode: 9,
                expression: Expression::Constant(0x000b1234)
            }
        );
        assert_eq!(messages[0].tokens[0], Token::Text { text: "Hi".into() });
        Ok(())
    }

    #[test]
    fn malformed_regions_and_expressions_are_rejected() {
        assert!(normalize(&[], TextEncoding::ShiftJis).is_err());
        assert!(normalize(&[4, 0, 0, 0, 3, 0, 0, 0], TextEncoding::ShiftJis).is_err());
        let native = [4, 0, 0, 0, 5, 0, 0, 0, 0xff, 0x20, 4, 0, 0, 0, 9, 0, 0];
        assert!(normalize(&native, TextEncoding::ShiftJis).is_err());
        // Unknown programs are never repaired merely for having a bad branch.
        assert!(
            decode(
                &[4, 0, 0, 0, 0, 0, 0, 0, 1, 0x20, 0xff, 0xff],
                TextEncoding::ShiftJis
            )
            .is_err()
        );
    }

    #[test]
    fn scenarios_preserve_mixed_text_around_control_expressions() -> Result<()> {
        let mut native = vec![4, 0, 0, 0, 5, 0, 0, 0, 0xff, 0x20, 4, 0, 0, 0];
        native.extend(b"Z\xe9los: s\x9cur n\x81\x8b1\x81\xcd\x81\x92 ");
        // The accent immediately precedes a control expression, so treating it
        // as a Shift-JIS lead byte would also corrupt the numeric byte order.
        native.extend(b"clich\xe9d caf\xe9\x09\x01\x00\x00\x30\xff\x20! \x81gOK\x81h\x82\xa0\0");
        for name in ["field.bin_", "world.bin", "FC_W001.skp"] {
            let script = decode(&native, crate::source::scenario_encoding(name))?;
            assert_eq!(
                compile(&script)?.messages()[0].tokens,
                [
                    Token::Text {
                        text: "Zélos: sœur n°1∀♪ clichéd café".into()
                    },
                    Token::Control {
                        opcode: 9,
                        expression: Expression::Constant(1)
                    },
                    Token::Text {
                        text: "! “OK”あ".into()
                    },
                ]
            );
        }
        assert_eq!(
            crate::source::scenario_encoding("fc_c004.SKP"),
            TextEncoding::ShiftJis
        );
        Ok(())
    }

    #[test]
    fn tutorial_buttons_survive_cooking_and_scenario_roundtrip() -> Result<()> {
        let mut native = vec![4, 0, 0, 0, 5, 0, 0, 0, 0xff, 0x20, 4, 0, 0, 0];
        for frame in [0, 10, 26, 34, 40] {
            native.extend([6, frame, 0, 0, 0x30, 0xff, 0x20]);
        }
        native.push(0);
        let script = decode(&native, TextEncoding::Windows1252)?;
        let expected: Vec<_> = [0, 27, 16, 23, 24]
            .map(|value| Token::Control {
                opcode: 0x13,
                expression: Expression::Constant(value),
            })
            .into();
        assert_eq!(compile(&script)?.messages()[0].tokens, expected);
        Ok(())
    }
}
