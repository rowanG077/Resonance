//! Lift one executable per owner. Alternate archives supply only message tables.
use super::{NativeMessages, Script, TextEncoding, control, definitions, message_voices};
use crate::corrections::messages as dialogue;
use crate::prelude::*;
use resonance_content::localization::{self, Language};
use std::{borrow::Cow, fmt::Write};
use symphonia_constants::MessageControl;
use symphonia_script::compiler::scenario::{self, Context as ScriptContext};
use symphonia_script::message;

/// The shared field service supplies the tasks and typed declarations. Steam
/// stores their four format strings beside the memory-circle text in the TXB.
pub(crate) fn treasure(job: Import<'_>) -> Result<()> {
    let module = definitions()?.treasure_module()?;
    let image = job.source.image();
    let bank = job.source.text()?;
    let mut shared = String::new();
    let mut tables = Language::ALL.map(|language| (language, String::new()));
    for line in module.lines() {
        let Some(declaration) = line.strip_prefix("message ") else {
            writeln!(shared, "{line}")?;
            continue;
        };
        let (signature, _) = declaration
            .split_once(" = ")
            .context("invalid treasure message")?;
        let (directory, format, argument) = match signature {
            "received_item(item: text::Item)" => (0x8d7de0, "%s", "{item}"),
            "full_item(item: text::Item)" => (0x8d7db0, "%s", "{item}"),
            "received_gald(amount: i32)" => (0x8d7d80, "%d", "{amount}"),
            "full_gald(amount: i32)" => (0x8d7d50, "%d", "{amount}"),
            _ => bail!("unknown treasure message {signature}"),
        };
        for (language, table) in &mut tables {
            let id = image.word(image.word(directory + language.slot() * 4)?)?;
            native!(text = bank.plain(id, encoding_rs::WINDOWS_1252)? =>
                text.matches(format).count() == 1, "invalid treasure notice {id}");
            let template = serde_json::to_string(&text.replace(format, argument))?;
            writeln!(table, "message {signature} = {template};")?;
        }
    }
    // Only the full script installation owns the tasks. A table refresh
    // supplies their localized notices without overwriting installed code.
    if job.previous().is_none() {
        shared.push_str(localization::MESSAGE_MARKER);
        job.output
            .save_bytes("scripts/field/treasure.sym", shared.as_bytes())?;
    }
    for (language, table) in tables {
        let path = localization::path(language, "scripts/field/treasure.messages");
        job.output.save_bytes(path, table.as_bytes())?;
    }
    Ok(())
}

pub(crate) fn cook(
    job: Import<'_>,
    owner: &str,
    context: ScriptContext,
    mut read: impl FnMut(&Source) -> Result<(Vec<u8>, TextEncoding)>,
) -> Result<(String, Script)> {
    let (native, encoding) = read(&job.source.localized(Language::English))?;
    let (binary, recorder) = Script::prepare(&super::normalize(&native, encoding)?, context)?;
    let scripts = definitions()?;
    let (path, mut script) = scripts.scenario_file_utf8(owner, &binary, context)?;
    let english_lines = binary.program().messages();
    let mut voices: BTreeSet<_> = message_voices(english_lines).collect();
    let analysis = binary.analysis();
    let english = if analysis.header.auxiliary_words == 0 {
        &[][..]
    } else {
        &analysis.data[analysis.header.auxiliary_offset()..]
    };
    if let Some(table) = message::offset_table(english)? {
        let at = script
            .find("\nmessages32 {")
            .context("missing lifted Steam message table")?;
        let messages = script.split_off(at + 1);
        script.push_str(localization::MESSAGE_MARKER);
        let logical = format!("{owner}/scenario.messages");
        // Keep the five original tables together until cross-language
        // corrections have read their source lines in both directions.
        let mut tables = Language::ALL.map(|_| Cow::Borrowed(messages.as_str()));
        for language in Language::ALL.into_iter().skip(1) {
            let destination = localization::path(language, &logical);
            let (other, encoding) = read(&job.source.localized(language))?;
            if other == native && recorder.is_empty() {
                continue;
            }
            let other = quantity_inputs(english_lines, other)?;
            let mut translated = translation(context, &native, other, encoding, english)
                .with_context(|| format!("align {destination}"))?;
            recorder.localize(&mut translated, 0, language)?;
            native!(lines = message::parse_with_encoding(&translated, TextEncoding::Utf8)? =>
                lines.len() == table.offsets.len(), "message count changed in {destination}");
            voices.extend(message_voices(&lines));
            let (text, imports) =
                scenario::decompile_utf8_messages(&translated, &scripts.definitions, context)
                    .with_context(|| format!("decompile {destination}"))?;
            // Localized controls may need constants unused by the English table.
            for import in imports {
                let statement = format!("use std::{import};\n");
                if !script.contains(&statement) {
                    script.insert_str("script scenario;\n".len(), &statement);
                }
            }
            tables[language as usize] = Cow::Owned(text);
        }
        for language in Language::ALL {
            let text = &tables[language as usize];
            let corrected = match context {
                ScriptContext::FieldScene(id) => dialogue::field(u32::from(id), language, &tables)?,
                ScriptContext::Skit => dialogue::skit(owner, language, text)?,
                _ => Cow::Borrowed(text.as_ref()),
            };
            let destination = localization::path(language, &logical);
            job.output.save_bytes(destination, corrected.as_bytes())?;
        }
    }
    job.output.save_bytes(&path, script.as_bytes())?;
    Ok((
        path,
        Script {
            analysis: binary.into_analysis(),
            voices,
        },
    ))
}

/// A localized quantity prompt may encode its final digit field as "(n)".
/// Only decode that spelling when the shared script's message ends in
/// NumberInput(n). Ordinary parenthesized numbers remain literal text.
fn quantity_inputs(english: &[message::Message], other: Vec<u8>) -> Result<Vec<u8>> {
    let width = |line: &message::Message| match line.tokens.last()? {
        message::Token::Control { opcode, expression }
            if *opcode == MessageControl::NumberInput.raw() =>
        {
            u8::try_from(expression.constant()?).ok()
        }
        _ => None,
    };
    if !english.iter().any(|line| width(line).is_some()) {
        return Ok(other);
    }
    NativeMessages::read(&other)?.rewrite(|slot, body| {
        if let Some(n) = english.get(slot).and_then(width)
            && let Some(prefix) = body.strip_suffix(format!("({n})\0").as_bytes())
        {
            let mut line = prefix.to_vec();
            line.extend(control(MessageControl::NumberInput, n));
            line.push(0);
            Ok(Cow::Owned(line))
        } else {
            Ok(Cow::Borrowed(body))
        }
    })
}

fn native_code(bytes: &[u8]) -> Result<&[u8]> {
    let start = usize::from(half(bytes, 4)?) * 2;
    lookup!(bytes[..start] => "invalid Steam auxiliary offset")
}

fn translation(
    context: ScriptContext,
    native: &[u8],
    other: Vec<u8>,
    encoding: TextEncoding,
    english: &[u8],
) -> Result<Vec<u8>> {
    let base = native_code(native)?;
    let code = native_code(&other)?;
    if base == code {
        // This header and code have already passed the English region checks.
        let start = code.len();
        (other.len() <= symphonia_script::scenario::BINARY_LIMIT)
            .require("invalid Steam scenario length")?;
        let mut bytes = super::text::normalize(other, start, encoding)?;
        bytes.drain(..start);
        return Ok(bytes);
    }
    let bytes = super::normalize(&other, encoding)?;
    let region = &bytes[code.len()..];
    // The four translated archives share two distinct field revisions. Limit
    // these exceptions to the known executable bytes, excluding all dialogue.
    let known = match context {
        ScriptContext::FieldScene(380) => (
            "45e1c7c6a2abd9ad54b55f3069b5212854ff74c659ccdba628f1285478f7cd99",
            "5072579b578ffa0018fc210b0ca09dfb7a534a75225c403ba3e48b63b3a92c86",
        ),
        ScriptContext::FieldScene(477) => (
            "df42313c2081bf304de5fc6c50a171cac8bbfcfa3fa2415843859e8e9bcba257",
            "ccb30d08e526485e9ea6633d6bb0903f30cf1b17991c0e17d23d9a0112423df1",
        ),
        _ => bail!("localized scenario has different executable code"),
    };
    (super::code_digest(base) == known.0 && super::code_digest(code) == known.1)
        .require("unknown localized field revision")?;
    if context == ScriptContext::FieldScene(380) {
        // Meltokio adds camera setup in English without moving message IDs.
        return Ok(region.to_vec());
    }
    // The English Temple of Lightning adds a diagnostic string before panel_on.
    // Keep every translated body intact, shifting its slot and byte offset.
    const DIAGNOSTIC: &[u8] = b"n\n\0";
    let table = message::offset_table(region)?.context("missing temple messages")?;
    let bodies = table.offsets[0];
    native!(first = bodies + table.entry_bytes =>
        table.entry_bytes == 4 && table.offsets.len() == 40
            && english.get(first..first + DIAGNOSTIC.len()) == Some(DIAGNOSTIC)
            && region[bodies..].starts_with(b"panel_on\0"),
        "unexpected temple message order");
    let mut messages = NativeMessages::at(region, 0, table);
    messages.lines.insert(0, DIAGNOSTIC);
    let mut aligned = messages.emit(u32::to_be_bytes, |_, body| Ok(Cow::Borrowed(body)))?;
    aligned.push(0); // retain halfword alignment
    Ok(aligned)
}
