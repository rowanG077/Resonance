use crate::{
    Diagnostic, Location, SourceResolver,
    scenario::Source,
    syntax::{Cursor, Kind, Token, lex},
};
use std::{
    collections::{BTreeMap, BTreeSet},
    fmt::Write,
};
use symphonia_script::message::TextEncoding;

/// Normalize indentation and spacing while preserving every comment and text
/// literal. The formatter first parses, so invalid input is never rewritten.
pub fn format(file: &str, source: &str) -> Result<String, Diagnostic> {
    let tokens = lex(file, source)?;
    let scenario = Cursor::new(&tokens).authored_entry()?.is_none();
    if scenario {
        let source = Source(tokens);
        source.validate_syntax()?;
        return Ok(render(&source.0, true));
    }
    Ok(render(&tokens, false))
}

/// Validate each whole scenario, then format the entry and its parts separately.
/// Directory-wide formatting can encounter a part before its entry file.
pub fn format_modules(
    modules: &[String],
    sources: &impl SourceResolver,
) -> Result<BTreeMap<String, String>, Diagnostic> {
    let mut result = BTreeMap::new();
    let mut scenarios = BTreeSet::new();
    let mut fragments = Vec::new();
    for module in modules {
        if scenarios.contains(module) {
            continue;
        }
        let source = sources.original_source(module).ok_or_else(|| {
            Location {
                file: module.clone(),
                line: 1,
                column: 1,
            }
            .error("module not found")
        })?;
        let tokens = lex(module, source)?;
        let mut input = Cursor::new(&tokens);
        if !input.token().is("script") {
            fragments.push(input.at().clone());
            continue;
        }
        if input.authored_entry()?.is_some() {
            result.insert(module.clone(), render(&tokens, false));
        } else {
            scenarios.insert(module.clone());
            // Resolve message names against the selected table, but never
            // write a joined translation back into the shared script.
            let tokens = if crate::message_separator(source.as_bytes()).is_some() {
                lex(module, sources.source(module).unwrap_or(source))?
            } else {
                tokens
            };
            Source::from_modules(module, tokens, sources, |id| {
                scenarios.insert(id);
            })?
            .validate_syntax()?;
        }
    }
    for at in fragments {
        if !scenarios.contains(&at.file) {
            return Err(
                at.error("expected a script header or a part included by a selected scenario")
            );
        }
    }
    // Render the original files, preserving directives and comments.
    for id in scenarios {
        let tokens = lex(
            &id,
            sources
                .original_source(&id)
                .expect("resolved scenario source"),
        )?;
        result.insert(id, render(&tokens, true));
    }
    Ok(result)
}

fn render(tokens: &[Token], scenario: bool) -> String {
    let mut output = String::new();
    let mut indent = 0usize;
    let mut parentheses = 0usize;
    let mut brackets = 0usize;
    let mut screen_angles = 0usize;
    let mut previous = String::new();
    let mut after_operand = false;
    let mut after_prefix = false;
    let mut line_start = true;
    for (index, token) in tokens.iter().enumerate() {
        let text = match &token.kind {
            Kind::End => break,
            Kind::Word(v) | Kind::Number(v) | Kind::Symbol(v) | Kind::Comment(v) => v.clone(),
            Kind::Text(v) => quote(v),
            Kind::Bytes(bytes, encoding) => quote_bytes(bytes, *encoding),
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
            && tokens.get(index + 1).is_some_and(|next| {
                matches!(next.kind, Kind::Bytes(..)) || next.is("message_control")
            })
        {
            output.push_str("\n        ");
        }
        let sign = scenario && matches!(text.as_str(), "+" | "-" | "++" | "--");
        let postfix = sign && after_operand && matches!(text.as_str(), "++" | "--");
        // The comma in a Screen<Request, Reply> declaration is part of the type.
        let opening = !scenario && text == "<" && (previous == "Screen" || screen_angles > 0);
        let closing = screen_angles > 0 && matches!(text.as_str(), ">" | ">>");
        let tight_before = opening
            || closing
            || postfix
            || matches!(text.as_str(), ";" | "," | ")" | "]" | "::" | "." | ":")
            || text == "("
                && !matches!(previous.as_str(), "if" | "while" | "match" | "for")
                && (!scenario
                    || after_operand && !matches!(previous.as_str(), "if_false" | "case" | "when"))
            || text == "[" && !matches!(previous.as_str(), "=" | ":" | "return");
        // Keep adjacent unary signs separate so they cannot lex as ++ or --.
        let tight_after = screen_angles > 0 && previous == "<"
            || after_prefix && !sign
            || matches!(previous.as_str(), "(" | "[" | "::" | "." | "!" | "~" | "");
        if !tight_before && !tight_after && !output.ends_with([' ', '\n']) {
            output.push(' ');
        }
        output.push_str(&text);
        match text.as_str() {
            "<" if opening => screen_angles += 1,
            ">" | ">>" if closing => screen_angles = screen_angles.saturating_sub(text.len()),
            "(" => parentheses += 1,
            ")" => parentheses -= 1,
            "[" => brackets += 1,
            "]" => brackets -= 1,
            "{" => {
                indent += 1;
                // Keep a single literal field inline unless it has a trailing comma.
                let inline = !scenario
                    && matches!(&tokens[index + 1..], [field, colon, value, close, ..]
                        if matches!(field.kind, Kind::Word(_)) && colon.is(":") && close.is("}")
                            && (matches!(value.kind, Kind::Text(_) | Kind::Number(_))
                                || value.is("true") || value.is("false")));
                if !inline {
                    output.push('\n');
                    line_start = true;
                }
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
            "," if parentheses == 0 && brackets == 0 && screen_angles == 0 => {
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
                Kind::Word(_) | Kind::Number(_) | Kind::Text(_) | Kind::Bytes(..)
            ) && (previous == "::" || !matches!(text.as_str(), "argument" | "push"));
        previous = text;
    }
    while output.ends_with([' ', '\n']) {
        output.pop();
    }
    output.push('\n');
    if scenario {
        crate::scenario::wrap_calls(&output)
    } else {
        output
    }
}

fn quote(value: &str) -> String {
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
pub(crate) fn quote_bytes(mut bytes: &[u8], encoding: TextEncoding) -> String {
    let mut text = String::from(if encoding == TextEncoding::Utf8 {
        "u\""
    } else {
        "j\""
    });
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
                let width = if encoding == TextEncoding::Utf8 {
                    byte.leading_ones().clamp(1, 4) as usize
                } else if encoding.is_lead_byte(byte) {
                    2
                } else {
                    1
                };
                if byte > 0x80
                    && let Some(raw) = bytes.get(..width)
                    && let Some(decoded) = encoding.decode(raw)
                    && (encoding == TextEncoding::Utf8
                        || encoding_rs::SHIFT_JIS.encode(&decoded).0.as_ref() == raw)
                {
                    text.push_str(&decoded);
                    bytes = &bytes[width..];
                    continue;
                }
                write!(text, "\\x{byte:02X}").unwrap();
            }
        }
        bytes = &bytes[1..];
    }
    text.push('"');
    text
}
