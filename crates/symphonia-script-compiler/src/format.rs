use crate::{
    Diagnostic,
    syntax::{Cursor, Kind, lex},
};

use std::fmt::Write;

/// Normalize indentation and spacing while preserving every comment and text
/// literal. The formatter first parses, so invalid input is never rewritten.
pub fn format(file: &str, source: &str) -> Result<String, Diagnostic> {
    let tokens = lex(file, source)?;
    let mut input = Cursor::new(&tokens);
    let scenario = input.authored_entry()?.is_none();
    if scenario {
        crate::scenario::validate_syntax(input)?;
    }
    let mut output = String::new();
    let mut indent = 0usize;
    let mut parentheses = 0usize;
    let mut brackets = 0usize;
    let mut previous = String::new();
    let mut after_operand = false;
    let mut after_prefix = false;
    let mut line_start = true;
    for (index, token) in tokens.iter().enumerate() {
        let text = match &token.kind {
            Kind::End => break,
            Kind::Word(v) | Kind::Number(v) | Kind::Symbol(v) | Kind::Comment(v) => v.clone(),
            Kind::Text(v) => quote(v),
            Kind::Jis(bytes) => quote_jis(bytes),
        };
        if text == "}" {
            indent = indent.saturating_sub(1);
        }
        if line_start {
            output.push_str(&"    ".repeat(indent));
            line_start = false;
        }
        if matches!(token.kind, Kind::Comment(_)) {
            if !output.is_empty() && !output.ends_with([' ', '\n']) {
                output.push(' ');
            }
            output.push_str(&text);
            output.push('\n');
            line_start = true;
            previous.clear();
            continue;
        }
        // Preserve page and control breaks within a long message declaration.
        if scenario
            && text == "+"
            && parentheses == 0
            && !previous.is_empty()
            && tokens[index - 1].at.line < token.at.line
            && tokens
                .get(index + 1)
                .is_some_and(|next| matches!(next.kind, Kind::Jis(_)) || next.is("message_control"))
        {
            output.push_str("\n        ");
        }
        let sign = scenario && matches!(text.as_str(), "+" | "-" | "++" | "--");
        let postfix = sign && after_operand && matches!(text.as_str(), "++" | "--");
        let tight_before = postfix
            || matches!(text.as_str(), ";" | "," | ")" | "]" | "::" | "." | ":")
            || text == "("
                && !matches!(previous.as_str(), "if" | "while" | "match" | "for")
                && (!scenario
                    || after_operand && !matches!(previous.as_str(), "if_false" | "case" | "when"))
            || text == "[" && !matches!(previous.as_str(), "=" | ":" | "return");
        // Keep adjacent unary signs separate so they cannot lex as ++ or --.
        let tight_after = after_prefix && !sign
            || matches!(previous.as_str(), "(" | "[" | "::" | "." | "!" | "~" | "");
        if !tight_before && !tight_after && !output.ends_with([' ', '\n']) {
            output.push(' ');
        }
        output.push_str(&text);
        match text.as_str() {
            "(" => parentheses += 1,
            ")" => parentheses -= 1,
            "[" => brackets += 1,
            "]" => brackets -= 1,
            "{" => {
                indent += 1;
                output.push('\n');
                line_start = true;
            }
            "}" => {
                let next = tokens.get(index + 1);
                if !next.is_some_and(|t| t.is(";") || t.is(",") || t.is(")") || t.is("else")) {
                    output.push('\n');
                    line_start = true;
                }
            }
            ";" if parentheses == 0 && brackets == 0 => {
                output.push('\n');
                line_start = true;
            }
            "," if parentheses == 0 && brackets == 0 => {
                output.push('\n');
                line_start = true;
            }
            ":" if scenario && parentheses == 0 && brackets == 0 => {
                output.push('\n');
                line_start = true;
            }
            _ => {}
        }
        after_prefix = sign && !after_operand;
        after_operand = postfix
            || matches!(text.as_str(), ")" | "]")
            || matches!(
                token.kind,
                Kind::Word(_) | Kind::Number(_) | Kind::Text(_) | Kind::Jis(_)
            ) && (previous == "::" || !matches!(text.as_str(), "argument" | "push"));
        previous = text;
    }
    while output.ends_with([' ', '\n']) {
        output.pop();
    }
    output.push('\n');
    Ok(if scenario {
        crate::scenario::wrap_calls(&output)
    } else {
        output
    })
}

pub(crate) fn quote(value: &str) -> String {
    let mut text = String::from("\"");
    for character in value.chars() {
        match character {
            '\n' => text.push_str("\\n"),
            '\r' => text.push_str("\\r"),
            '\t' => text.push_str("\\t"),
            '\\' => text.push_str("\\\\"),
            '"' => text.push_str("\\\""),
            character => text.push(character),
        }
    }
    text.push('"');
    text
}

/// Keep readable text on either side of any byte that cannot be represented
/// exactly. Some distinct Shift-JIS spellings decode to the same character.
pub(crate) fn quote_jis(mut bytes: &[u8]) -> String {
    let mut text = String::from("j\"");
    while let Some(&byte) = bytes.first() {
        match byte {
            0 => text.push_str("\\0"),
            b'\n' => text.push_str("\\n"),
            b'\r' => text.push_str("\\r"),
            b'\t' => text.push_str("\\t"),
            0x0c => text.push_str("\\f"),
            b'\\' => text.push_str("\\\\"),
            b'"' => text.push_str("\\\""),
            0x20..=0x7e => text.push(char::from(byte)),
            _ => {
                let width = if matches!(byte, 0x81..=0x9f | 0xe0..=0xfc) {
                    2
                } else {
                    1
                };
                if byte > 0x80
                    && let Some(raw) = bytes.get(..width)
                {
                    let (decoded, errors) = encoding_rs::SHIFT_JIS.decode_without_bom_handling(raw);
                    let (encoded, _, unrepresentable) = encoding_rs::SHIFT_JIS.encode(&decoded);
                    if !errors && !unrepresentable && encoded.as_ref() == raw {
                        text.push_str(&decoded);
                        bytes = &bytes[width..];
                        continue;
                    }
                }
                write!(text, "\\x{byte:02X}").unwrap();
            }
        }
        bytes = &bytes[1..];
    }
    text.push('"');
    text
}
