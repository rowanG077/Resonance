//! Indexed menu text. A TXB contains several languages in one physical bank;
//! its executable references, rather than its archive, choose the encoding.
use super::pe::word;
use crate::prelude::*;
use resonance_content::menu_data::{MenuSpan, MenuText};
use std::ops::Range;

/// The port uses B for confirmation and basic attacks. These prompts mix fixed
/// and device glyphs, which have the same sprite ID after menu decoding.
pub(super) fn action_prompt(text: &str) -> Result<MenuText> {
    let mut prompt = decode(text, 9)?;
    for span in prompt.lines.iter_mut().flatten() {
        if matches!(span, MenuSpan::Button { sprite: 8 }) {
            *span = MenuSpan::Button { sprite: 6 };
        }
    }
    Ok(prompt)
}

pub struct Bank {
    bytes: Box<[u8]>,
    /// Controls can carry zero operands. A record always extends up to
    /// the next distinct offset, even when its plain text ends earlier.
    strings: Vec<(Range<usize>, usize)>,
}

impl Bank {
    fn record(&self, index: u32, missing: &'static str) -> Result<&[u8]> {
        let (span, _) = self.strings.get(index as usize).context(missing)?;
        Ok(&self.bytes[span.clone()])
    }

    /// Plain native text without menu-control interpretation (for staff rolls).
    pub(crate) fn plain(
        &self,
        index: u32,
        encoding: &'static encoding_rs::Encoding,
    ) -> Result<String> {
        let (span, end) = lookup!(self.strings[index as usize] => "plain text ID exceeds bank")?;
        let text = &self.bytes[span.start..*end];
        let (text, invalid) = encoding.decode_without_bom_handling(text);
        (!invalid).require("invalid plain text encoding")?;
        Ok(text.into_owned())
    }
    /// Literal field-service text uses dialogue controls rather than menu controls.
    pub(super) fn system(&self, index: u32) -> Result<Vec<resonance_content::font::TextSpan>> {
        use resonance_content::font::TextSpan;
        let bytes = self.record(index, "system text ID exceeds bank")?;
        let mut spans = Vec::new();
        let (mut at, mut start, mut color) = (0, 0, 0);
        loop {
            let byte = *lookup!(bytes[at] => "unterminated system text")?;
            if matches!(byte, 0 | 2 | 3 | 6) {
                if start < at {
                    let (text, invalid) =
                        encoding_rs::WINDOWS_1252.decode_without_bom_handling(&bytes[start..at]);
                    (!invalid).require("invalid system text encoding")?;
                    spans.push(TextSpan::Text {
                        text: text.into_owned(),
                        color,
                    });
                }
                if byte == 0 {
                    break;
                }
                let operand = *lookup!(bytes[at + 1] => "truncated system text control")?;
                match byte {
                    2 => (at == 0 && operand == 1).require("unknown system window control")?,
                    3 => {
                        color = match operand {
                            8 | 9 | 0x39 => 0,
                            1..=6 => operand,
                            _ => bail!("unknown system text palette"),
                        }
                    }
                    6 => {
                        // In a save-point notice, device button 18 means Confirm.
                        (operand == 18)
                            .require_with(|| format!("unbound system button {operand}"))?;
                        spans.push(TextSpan::Button { sprite: 6 });
                    }
                    _ => unreachable!(),
                }
                at += 2;
                start = at;
            } else {
                (byte >= 32 || matches!(byte, 10 | 12))
                    .require("unsupported system text control")?;
                at += 1;
            }
        }
        for span in &spans {
            span.validate_system()?;
        }
        Ok(spans)
    }

    pub fn parse(bytes: &[u8]) -> Result<Self> {
        (bytes.get(..4) == Some(b"BRXT") && word(bytes, 4)? == 110)
            .require("unsupported Steam text bank")?;
        native!(le bytes; base: offset @ 20 => base >= 32, "Steam text section overlaps header");
        native!(section = lookup!(bytes[base..] => "Steam text section exceeds file")? =>
            section.get(..4) == Some(b"NBXT"), "missing Steam text strings");
        native! { le section;
            offset { count: 4, table: 16 };
            check count <= 1_000_000 && table >= 32, "invalid Steam text directory";
        }
        let table_end = table
            .checked_add(count * 4)
            .context("Steam text directory overflow")?;
        let table = lookup!(section[table..table_end] => "truncated Steam text directory")?;
        let spans = crate::package::spans(
            table,
            table_end..section.len(),
            false,
            "Steam text string overlaps directory or exceeds file",
        )?;
        let strings = read_rows(spans, |span| {
            let text = terminated(&section[span.clone()], "unterminated Steam text string")?;
            Ok((
                base + span.start..base + span.end,
                base + span.start + text.len(),
            ))
        })?;
        Ok(Self {
            bytes: bytes.into(),
            strings,
        })
    }

    /// Preserve menu button/color controls and their byte operands, including
    /// zero operands. These are consumed by the shared menu text decoder.
    pub fn menu(&self, index: u32, encoding: &'static encoding_rs::Encoding) -> Result<String> {
        self.menu_with_buttons(index, encoding, Ok)
    }

    /// Resolve device-button controls in the caller's input context while
    /// keeping fixed icons and palette controls unchanged.
    pub fn menu_with_buttons(
        &self,
        index: u32,
        encoding: &'static encoding_rs::Encoding,
        button: impl Fn(u8) -> Result<u8>,
    ) -> Result<String> {
        let bytes = self.record(index, "Steam text ID exceeds bank")?;
        // TOS_TEXT.TXB has a stray 0x8e before Spanish ¡/¿ and German Ü
        // in these records. Elsewhere it can be a real Ž or a Shift-JIS lead.
        let bytes = match (index, bytes) {
            (9696 | 9698..=9700 | 9703 | 9704, [0x8e, 0xa1, ..])
            | (9748 | 9749, [0x8e, 0xbf, ..])
            | (29741, [0x8e, 0xdc, ..])
                if encoding == encoding_rs::WINDOWS_1252 =>
            {
                &bytes[1..]
            }
            _ => bytes,
        };
        Ok(Self::menu_text(bytes, encoding, &button)?.0)
    }

    pub(super) fn menu_paragraphs(&self, index: u32) -> Result<Vec<String>> {
        let mut bytes = self.record(index, "Steam text ID exceeds bank")?;
        let mut paragraphs = Vec::new();
        loop {
            (paragraphs.len() < 32).require("too many Steam menu paragraphs")?;
            let (text, consumed) = Self::menu_text(bytes, encoding_rs::WINDOWS_1252, &Ok)?;
            paragraphs.push(text);
            bytes = &bytes[consumed..];
            if *bytes
                .first()
                .context("missing Steam menu paragraph terminator")?
                == 0
            {
                return Ok(paragraphs);
            }
        }
    }

    fn menu_text(
        bytes: &[u8],
        encoding: &'static encoding_rs::Encoding,
        button: &impl Fn(u8) -> Result<u8>,
    ) -> Result<(String, usize)> {
        let (mut at, mut part) = (0, 0);
        let mut output = String::new();
        loop {
            (at < 65536).require("unterminated Steam menu text")?;
            let value = *lookup!(bytes[at] => "truncated Steam menu text")?;
            // Western menu captions retain 0x81-prefixed Shift-JIS symbols
            // (notably Colette's matching-costume title). Preserve the native
            // glyph code through Unicode, as the GameCube font importer does.
            // Other high bytes remain Western accents, not guessed lead bytes.
            let symbol = encoding == encoding_rs::WINDOWS_1252 && value == 0x81;
            if matches!(value, 0 | 11 | 12 | 13) || symbol {
                let (text, invalid) = encoding.decode_without_bom_handling(&bytes[part..at]);
                (!invalid).require("invalid Steam menu text encoding")?;
                output.push_str(&text);
                if value == 0 {
                    return Ok((output, at + 1));
                }
                if symbol {
                    let pair = lookup!(bytes[at..at + 2] => "truncated Steam menu symbol")?;
                    let text = encoding_rs::SHIFT_JIS
                        .decode_without_bom_handling_and_without_replacement(pair)
                        .context("invalid Steam menu symbol")?;
                    output.push_str(&text);
                    at += 2;
                    part = at;
                    continue;
                }
                let mut operand = *lookup!(bytes[at + 1] => "missing Steam menu text operand")?;
                // Controls 0x0d and 0x0b share a GameCube button ID.
                // Steam maps 0x0d to the current device's glyph.
                // Shared captions keep the GameCube glyph.
                if value == 13 {
                    (operand < 32).require("unsupported Steam device button glyph")?;
                    operand = button(operand)?;
                    (operand < 32).require("invalid normalized button glyph")?;
                }
                output.push(char::from(if value == 13 { 11 } else { value }));
                output.push(char::from(operand));
                at += 2;
                part = at;
            } else {
                (value >= 32 || matches!(value, 9 | 10))
                    .require("unsupported Steam menu text control")?;
                at += 1;
            }
        }
    }
}

pub(crate) fn string(exe: &[u8], address: u32) -> Result<String> {
    (address != 0).require("null required menu text")?;
    // A native control owns the following byte, including a zero operand.
    let at = |offset| address.checked_add(offset).context("menu address overflow");
    let byte = |offset| -> Result<_> { Ok(dol::slice(exe, at(offset)?, 1)?[0]) };
    let mut source = String::new();
    let (mut offset, mut start) = (0, 0);
    loop {
        (offset < 65536).require("unterminated menu text")?;
        let value = byte(offset)?;
        if !matches!(value, 0 | 11 | 12) {
            offset += 1;
            continue;
        }
        if start < offset {
            let bytes = dol::slice(exe, at(start)?, (offset - start) as usize)?;
            let (decoded, _, invalid) = encoding_rs::SHIFT_JIS.decode(bytes);
            (!invalid).require("invalid menu text encoding")?;
            source.push_str(&decoded);
        }
        if value == 0 {
            at(offset + 1)?;
            return Ok(source);
        }
        source.extend([char::from(value), char::from(byte(offset + 1)?)]);
        offset += 2;
        start = offset;
    }
}

pub fn decode(source: &str, mut color: u8) -> Result<MenuText> {
    let mut lines = vec![Vec::new()];
    let mut start = 0;
    let mut chars = source
        .char_indices()
        .chain(std::iter::once((source.len(), '\0')));
    while let Some((at, value)) = chars.next() {
        if matches!(value, '\0' | '\n' | '\u{b}' | '\u{c}') {
            if start < at {
                lines.last_mut().unwrap().push(MenuSpan::Text {
                    text: source[start..at].into(),
                    color,
                });
            }
            match value {
                '\0' => break,
                '\n' => lines.push(Vec::new()),
                _ => {
                    let (operand_at, operand) = chars
                        .next()
                        .filter(|(at, _)| *at < source.len())
                        .context("missing menu control operand")?;
                    let operand = u8::try_from(u32::from(operand))?;
                    if value == '\u{b}' {
                        lines
                            .last_mut()
                            .unwrap()
                            .push(MenuSpan::Button { sprite: operand });
                    } else {
                        color = operand;
                    }
                    start = operand_at + char::from(operand).len_utf8();
                    continue;
                }
            }
            start = at + value.len_utf8();
        }
    }
    let text = MenuText { lines };
    text.validate()?;
    Ok(text)
}

#[cfg(test)]
mod tests {
    use super::*;
    use encoding_rs::WINDOWS_1252 as WESTERN;

    fn fixture() -> Vec<u8> {
        let mut b = native_row!(80; 4 => 110u32, 20 => 32u32, 36 => 4u32, 48 => 32u32,
            64 => 56u32, 68 => 48u32, 72 => 56u32, 76 => 62u32)
        .to_vec();
        b[..4].copy_from_slice(b"BRXT");
        b[32..36].copy_from_slice(b"NBXT");
        b.extend(b"Fant\xf4me\0Yuan\0\0\0");
        b
    }

    fn single(value: &[u8]) -> Result<Bank> {
        let mut bytes = fixture();
        native_row!(mut bytes; 36 => 1u32);
        bytes.truncate(88);
        bytes.extend_from_slice(value);
        Bank::parse(&bytes)
    }

    #[test]
    fn western_menu_symbols_keep_the_native_glyph_without_consuming_accents() -> Result<()> {
        let bank = single(b"Pr\xe9s\xe9a \x81\xcd\0")?;
        assert_eq!(bank.menu(0, WESTERN)?, "Préséa ∀");
        Ok(())
    }

    #[test]
    fn menu_controls_preserve_zero_and_non_ascii_operands() -> Result<()> {
        let aliases = |body: &[u8]| {
            let mut bytes = fixture();
            bytes.truncate(80);
            for at in [64, 68, 72, 76] {
                native_row!(mut bytes; at => 48u32);
            }
            bytes.extend(body);
            Bank::parse(&bytes)
        };
        let bank = aliases(b"A\x0b\x00B\x0c\xffC\0")?;
        assert_eq!(bank.menu(0, WESTERN)?, "A\u{b}\0B\u{c}ÿC");
        assert!(aliases(b"A\x0b\0")?.menu(0, WESTERN).is_err());
        Ok(())
    }

    #[test]
    fn device_button_controls_normalize_to_shared_gamecube_glyphs() -> Result<()> {
        let bank = single(b"Use \r\x17 or \r\x08 and \r\0.\0")?;
        let remap = |id| Ok(if id == 8 { 6 } else { id });
        let save = single(b"Press \x06\x12 to save.\0")?;
        let notice = resonance_content::font::SystemText(save.system(0)?);
        observe!("device and system operands";
            bank.menu(0,WESTERN)? => "Use \u{b}\x17 or \u{b}\x08 and \u{b}\0.";
            bank.menu_with_buttons(0,WESTERN,remap)? => "Use \u{b}\x17 or \u{b}\x06 and \u{b}\0.";
            serde_json::to_string(&notice)? => r#"["Press ",{"button":"a_pressed"}," to save."]"#;
        );
        for suffix in [&b"\r\x20\0"[..], b"\r\0"] {
            assert!(single(suffix)?.menu(0, WESTERN).is_err(), "{suffix:?}");
        }
        Ok(())
    }

    #[test]
    fn indexed_captions_retain_aliases_empty_strings_and_language_encoding() -> Result<()> {
        let bytes = fixture();
        let bank = Bank::parse(&bytes)?;
        observe!(
            bank.menu(0, WESTERN)? => "Yuan",
            bank.menu(1, WESTERN)? => "Fantôme",
            bank.menu(0, WESTERN)? => bank.menu(2, WESTERN)?,
            bank.menu(3, WESTERN)? => "",
            bank.menu(4, WESTERN).is_err(),
        );
        crate::tests::rejects_native!(bytes, Bank::parse;
            4 => 0u32, 20 => 4u32, 36 => u32::MAX,
            48 => 8u32, 64 => 1u32, 64 => u32::MAX,
        );
        let mut bad = bytes.clone();
        bad[80..88].fill(b'x');
        assert!(Bank::parse(&bad).is_err());
        let mut expression = bytes.clone();
        expression[88] = 5;
        assert!(Bank::parse(&expression)?.menu(0, WESTERN).is_err());
        Ok(())
    }
}

/// Language-selected executable references into the common TXB bank.
pub(crate) struct Menu<'a> {
    pub image: &'a super::pe::Image,
    pub bank: &'a Bank,
    pub slot: u32,
}
impl Menu<'_> {
    pub fn word(&self, at: u32) -> Result<u32> {
        self.image.word(at)
    }
    pub fn directory(&self, at: u32) -> Result<u32> {
        self.word(at + self.slot * 4)
    }
    pub fn caption(&self, at: u32, index: u32) -> Result<String> {
        self.bank
            .menu(self.word(at + index * 4)?, encoding_rs::WINDOWS_1252)
    }
    /// Six language pointers precede a martial or spell handler descriptor.
    pub fn handler_caption(&self, handler: u32, index: u32) -> Result<String> {
        let directory = handler.checked_sub(24).context("missing handler titles")?;
        self.caption(self.directory(directory)?, index)
    }
    pub fn strings(&self, at: u32, count: u32) -> Result<Vec<String>> {
        let directory = self.directory(at)?;
        (0..count).map(|i| self.caption(directory, i)).collect()
    }
}

/// Names follow the native slot order, with a new start for each gap or alias.
/// The reader can also decode EX button controls and other nonstandard tables.
pub(crate) fn named(
    mut read: impl FnMut(&str, u32, u32) -> Result<String>,
    groups: &[(u32, u32, &str, &[&str])],
) -> Result<BTreeMap<String, String>> {
    let mut labels = BTreeMap::new();
    for &(directory, first, prefix, keys) in groups {
        for (index, key) in (first..).zip(keys) {
            let key = format!("{prefix}{key}");
            let value = read(&key, directory, index)?;
            labels.insert(key, value);
        }
    }
    Ok(labels)
}

macro_rules! captions {
    (directories $read:expr; $($dir:literal, $first:literal, $prefix:literal => $keys:tt),+ $(,)?) => {
        $crate::text::named($read, &[$(
            ($dir, $first, $prefix, $crate::text::captions!(@keys $keys))
        ),+])
    };
    ($read:expr; $($first:literal => $keys:tt),+ $(,)?) => {
        $crate::text::captions!(directories |_, _, i| ($read)(i); $(0, $first, "" => $keys),+)
    };
    (@keys [$($name:ident),+ $(,)?]) => { &[$(stringify!($name)),+] };
    (@keys $keys:ident) => { &$keys };
}
pub(crate) use captions;
