//! Static dialogue and inline expressions from the scenario auxiliary section.
mod expression;
use encoding_rs::{SHIFT_JIS, WINDOWS_1252};
pub use expression::Expression;
use std::borrow::Cow;
use thiserror::Error;

#[derive(Debug, Error)]
pub enum MessageError {
    #[error("invalid message offset table")]
    Table,
    #[error("message {0} has no terminator")]
    Terminator(usize),
    #[error("message {0} contains a truncated escape or character")]
    Character(usize),
    #[error("message {0} contains an unterminated control expression")]
    Expression(usize),
    #[error("message {0}: {1}")]
    ExpressionValue(usize, String),
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Token {
    Text { text: String },
    Control { opcode: u8, expression: Expression },
    Raw { value: u8 },
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Message {
    pub tokens: Vec<Token>,
}

/// Encodings of original or normalized text spans, selected before VM execution.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TextEncoding {
    Utf8,
    ShiftJis,
    Windows1252,
    /// Steam dialogue uses Windows-1252 with retained Japanese symbols and diagnostics.
    WesternWithShiftJisSymbols,
}

impl TextEncoding {
    /// Only literal Shift-JIS always consumes a trailing byte. Mixed encodings
    /// identify pairs inside text spans, after separating controls and padding.
    pub fn is_lead_byte(self, byte: u8) -> bool {
        self == Self::ShiftJis && matches!(byte, 0x81..=0x9f | 0xe0..=0xfc)
    }

    /// Decode a source text span while leaving unsupported glyph bytes explicit.
    pub fn decode(self, bytes: &[u8]) -> Option<Cow<'_, str>> {
        match self {
            Self::Utf8 => std::str::from_utf8(bytes).ok().map(Cow::Borrowed),
            Self::ShiftJis => SHIFT_JIS.decode_without_bom_handling_and_without_replacement(bytes),
            Self::Windows1252 => {
                WINDOWS_1252.decode_without_bom_handling_and_without_replacement(bytes)
            }
            Self::WesternWithShiftJisSymbols => western_with_shift_jis_symbols(bytes),
        }
    }
}

/// All five Western releases retain Shift-JIS symbols and whole Japanese
/// diagnostic strings. Trying Shift-JIS first also turns “clichéd” into “clich馘”.
fn western_with_shift_jis_symbols(bytes: &[u8]) -> Option<Cow<'_, str>> {
    // Some diagnostic labels are entirely half-width kana with a numeric suffix.
    if matches!(bytes, [0xb1..=0xdd, 0xa1..=0xdf, ..])
        && bytes
            .iter()
            .all(|byte| matches!(byte, 0xa1..=0xdf | b'0'..=b'9' | b'\n'))
    {
        return TextEncoding::ShiftJis.decode(bytes);
    }
    let mut rest = bytes;
    let mut text = String::new();
    loop {
        let end = rest
            .iter()
            .position(|&byte| byte == 0x81)
            .unwrap_or(rest.len());
        let (western, symbol) = rest.split_at(end);
        // Outside symbols, these lead bytes mark retained Japanese text.
        // Western ellipses, apostrophes and œ also occupy this range.
        if western
            .iter()
            .any(|&byte| (0x82..=0x9f).contains(&byte) && !matches!(byte, 0x85 | 0x92 | 0x9c))
            && let Some(original) = TextEncoding::ShiftJis.decode(bytes)
        {
            return Some(original);
        }
        let run = TextEncoding::Windows1252.decode(western)?;
        // Steam's Western dialogue uses the caret as an alternate encoding of é.
        // Decode it here so literal carets in player names keep their own glyph.
        let run = if western.contains(&b'^') {
            Cow::Owned(run.replace('^', "é"))
        } else {
            run
        };
        if symbol.is_empty() && text.is_empty() {
            return Some(run);
        }
        text.push_str(&run);
        if symbol.is_empty() {
            return Some(Cow::Owned(text));
        }
        let (pair, remaining) = symbol.split_at_checked(2)?;
        match pair[1] {
            // PAL aliases for the heart (81 CD) and note (81 F4).
            0x91 => text.push('∀'),
            0x92 => text.push('♪'),
            // Tower of Salvation 502, Lloyd's reply on the Kratos route.
            // The alternate route uses the correct 81 48 for the same question.
            0x3f => text.push('？'),
            _ => text.push_str(&TextEncoding::ShiftJis.decode(pair)?),
        }
        rest = remaining;
    }
}

/// Original scenario binaries and `j` literals use Shift-JIS.
pub fn parse(region: &[u8]) -> Result<Vec<Message>, MessageError> {
    parse_with_encoding(region, TextEncoding::ShiftJis)
}

/// Offsets remain relative to a 16- or 32-bit auxiliary table.
pub fn parse_with_encoding(
    region: &[u8],
    encoding: TextEncoding,
) -> Result<Vec<Message>, MessageError> {
    let Some(table) = offset_table(region)? else {
        return Ok(Vec::new());
    };
    let mut messages = Vec::with_capacity(table.offsets.len());
    for (slots, span) in table.bodies(region.len()) {
        let (message, _) = parse_body(&region[span], slots.start, encoding)?;
        messages.resize(slots.end, message);
    }
    Ok(messages)
}

/// Validated byte offsets relative to their message region.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct OffsetTable {
    pub entry_bytes: usize,
    pub offsets: Vec<usize>,
}

impl OffsetTable {
    /// Source archives can store the same table with little-endian entries.
    pub fn little_endian(region: &[u8], width: usize) -> Option<Self> {
        offsets(region, width, true)
    }

    /// Aliased slots share a single body and its source locations.
    pub fn bodies(
        &self,
        end: usize,
    ) -> impl Iterator<Item = (std::ops::Range<usize>, std::ops::Range<usize>)> {
        let mut slot = 0;
        self.offsets.chunk_by(|a, b| a == b).map(move |group| {
            let first = slot;
            slot += group.len();
            let start = group[0];
            let stop = self.offsets[slot..]
                .iter()
                .copied()
                .find(|&n| n > start)
                .unwrap_or(end);
            (first..slot, start..stop)
        })
    }
}

pub fn offset_table(region: &[u8]) -> Result<Option<OffsetTable>, MessageError> {
    // A zero first offset denotes an empty table, possibly followed by other data.
    if region.is_empty() || region == [0, 0] || region.starts_with(&[0, 0, 0, 0]) {
        return Ok(None);
    }
    [4, 2]
        .into_iter()
        .find_map(|width| offsets(region, width, false))
        .map(Some)
        .ok_or(MessageError::Table)
}

/// Exact control/expression bytes, including the leading control byte.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ControlRange {
    pub opcode: u8,
    pub bytes: std::ops::Range<usize>,
}

#[derive(Debug, Default)]
pub struct SourceRanges {
    pub text: Vec<std::ops::Range<usize>>,
    pub controls: Vec<ControlRange>,
}

/// Source locations validated by the same parser as the runtime message tokens.
/// Padding, terminators and malformed bodies remain explicit raw data.
pub fn source_ranges(region: &[u8], table: &OffsetTable) -> SourceRanges {
    source_ranges_with_encoding(region, table, TextEncoding::ShiftJis)
}

pub fn source_ranges_with_encoding(
    region: &[u8],
    table: &OffsetTable,
    encoding: TextEncoding,
) -> SourceRanges {
    let mut ranges = SourceRanges::default();
    for (slots, span) in table.bodies(region.len()) {
        let Some(body) = region.get(span.clone()) else {
            continue;
        };
        if let Ok((_, mut local)) = parse_at(body, slots.start, encoding, span.start) {
            ranges.text.append(&mut local.text);
            ranges.controls.append(&mut local.controls);
        }
    }
    ranges
}

fn offsets(region: &[u8], width: usize, little: bool) -> Option<OffsetTable> {
    let read = |at: usize| -> Option<usize> {
        let bytes = region.get(at..)?.get(..width)?;
        Some(match (width, little) {
            (4, true) => u32::from_le_bytes(bytes.try_into().ok()?) as usize,
            (4, false) => u32::from_be_bytes(bytes.try_into().ok()?) as usize,
            (2, true) => u16::from_le_bytes(bytes.try_into().ok()?) as usize,
            (2, false) => u16::from_be_bytes(bytes.try_into().ok()?) as usize,
            _ => return None,
        })
    };
    let size = read(0)?;
    if size == 0 || !size.is_multiple_of(width) || size > region.len() || size / width > 65536 {
        return None;
    }
    let mut result = Vec::with_capacity(size / width);
    for at in (0..size).step_by(width) {
        let value = read(at)?;
        if value < size || value >= region.len() || result.last().is_some_and(|&last| last > value)
        {
            return None;
        }
        result.push(value);
    }
    Some(OffsetTable {
        entry_bytes: width,
        offsets: result,
    })
}

fn flush(bytes: &mut Vec<u8>, tokens: &mut Vec<Token>, encoding: TextEncoding) {
    if bytes.is_empty() {
        return;
    }
    if let Some(text) = encoding.decode(bytes) {
        tokens.push(Token::Text {
            text: text.into_owned(),
        });
    } else {
        tokens.extend(bytes.iter().copied().map(|value| Token::Raw { value }));
    }
    bytes.clear();
}

/// Parse a single table entry. The ranges are relative to the start of the body,
/// so importers can transcode only text and copy binary control expressions verbatim.
pub fn parse_body(
    body: &[u8],
    index: usize,
    encoding: TextEncoding,
) -> Result<(Message, SourceRanges), MessageError> {
    parse_at(body, index, encoding, 0)
}

fn parse_at(
    body: &[u8],
    index: usize,
    encoding: TextEncoding,
    base: usize,
) -> Result<(Message, SourceRanges), MessageError> {
    let mut ranges = SourceRanges::default();
    let mut run_start = None;
    let mut tokens = Vec::new();
    let mut text = Vec::new();
    let mut cursor = 0;
    while let Some(&byte) = body.get(cursor) {
        cursor += 1;
        let control = symphonia_constants::MessageControl::try_from(byte).is_ok();
        if matches!(byte, 0 | 0x1f) || control {
            if let Some(start) = run_start.take() {
                ranges.text.push(base + start..base + cursor - 1);
            }
        } else {
            run_start.get_or_insert(cursor - 1);
        }
        match byte {
            0 => {
                flush(&mut text, &mut tokens, encoding);
                return Ok((Message { tokens }, ranges));
            }
            // Skip padding without escaping the next byte, which may be a voice control.
            0x1f => {}
            _ if control => {
                flush(&mut text, &mut tokens, encoding);
                // Control expressions may start at either byte
                // parity. Their embedded NULs are operands, not text terminators.
                let size = body[cursor..]
                    .windows(2)
                    .position(|pair| pair == [0x20, 0xff])
                    .ok_or(MessageError::Expression(index))?
                    + 2;
                ranges.controls.push(ControlRange {
                    opcode: byte,
                    bytes: base + cursor - 1..base + cursor + size,
                });
                tokens.push(Token::Control {
                    opcode: byte,
                    expression: Expression::from_native(&body[cursor..cursor + size])
                        .map_err(|error| MessageError::ExpressionValue(index, error))?,
                });
                cursor += size;
            }
            byte if encoding.is_lead_byte(byte) => {
                let &next = body
                    .get(cursor)
                    .filter(|&&b| b != 0)
                    .ok_or(MessageError::Character(index))?;
                text.extend([byte, next]);
                cursor += 1;
            }
            _ => text.push(byte),
        }
    }
    Err(MessageError::Terminator(index))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn western_text_and_shift_jis_have_independent_character_boundaries() {
        let western = b"\0\0\0\x04caf\xe9\0";
        assert_eq!(
            parse_with_encoding(western, TextEncoding::Windows1252).unwrap()[0].tokens,
            [Token::Text {
                text: "café".into()
            }]
        );
        assert!(parse_with_encoding(western, TextEncoding::ShiftJis).is_err());
        let japanese = b"\0\0\0\x04\x82\xa0\0";
        assert_eq!(
            parse_with_encoding(japanese, TextEncoding::ShiftJis).unwrap()[0].tokens,
            [Token::Text { text: "あ".into() }]
        );
    }

    #[test]
    fn utf8_text_preserves_multibyte_characters() {
        let mut bytes = vec![0, 0, 0, 4];
        bytes.extend("羽 café".as_bytes());
        bytes.push(0);
        assert_eq!(
            parse_with_encoding(&bytes, TextEncoding::Utf8).unwrap()[0].tokens,
            [Token::Text {
                text: "羽 café".into()
            }]
        );
    }

    #[test]
    fn expressions_containing_zero_and_padding_do_not_terminate_text() {
        let mut bytes = vec![0, 0, 0, 4];
        bytes.extend(b"Hello ");
        bytes.extend([0x1f, 1, 0, 2, 0x30, 0, 0x20, 0xff, 0x1f, b'!', 0]);
        let messages = parse(&bytes).unwrap();
        assert_eq!(
            messages[0].tokens,
            [
                Token::Text {
                    text: "Hello ".into()
                },
                Token::Control {
                    opcode: 1,
                    expression: Expression::Constant(2)
                },
                Token::Text { text: "!".into() },
            ]
        );
    }

    #[test]
    fn short_tables_aliases_and_invalid_ranges() {
        let mut bytes = vec![0, 6, 0, 6, 0, 8];
        bytes.extend(b"A\0B\0");
        let messages = parse(&bytes).unwrap();
        assert_eq!(messages.len(), 3);
        assert_eq!(messages[0], messages[1]);
        assert_ne!(messages[0], messages[2]);
        assert!(parse(&[]).unwrap().is_empty());
        assert!(parse(&[0; 6]).unwrap().is_empty());
        assert!(parse(&[0; 18]).unwrap().is_empty());
        assert!(
            parse(&[0, 0, 0, 0, 0, 0, 0, 1, 0xfe, 0xfe])
                .unwrap()
                .is_empty()
        );
        assert!(parse(&[0, 0, 0, 4]).is_err());
        assert!(parse(&[0, 4, 0, 3, b'A', 0]).is_err());
        assert!(parse(&[0, 2, b'A']).is_err());
    }
}
