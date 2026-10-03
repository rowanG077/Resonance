//! Lift one executable per owner. Alternate archives supply only message tables.
use super::{NativeMessages, TextEncoding, control, scripts};
use crate::{
    corrections::{messages as dialogue, scenarios},
    pe, script_audio,
    source::Source,
};
use anyhow::{Context, Result, ensure};
use resonance_content::localization::{self, Language};
use resonance_importer::output;
use std::{borrow::Cow, fmt::Write, path::Path};
use symphonia_constants::MessageControl;
use symphonia_script::{message, scenario};
use symphonia_script_compiler::scenario::Context as ScriptContext;

/// The shared field service supplies the tasks and typed declarations. Steam
/// stores their four format strings beside the memory-circle text in the TXB.
pub(crate) fn treasure(source: &Source, library: &Path) -> Result<()> {
    let path = library.join("scripts/field/treasure.sym");
    let module = String::from_utf8(output::read(&path)?)?;
    let image = source.executable.as_ref();
    let word = |at| pe::word(image.slice(at, 4)?, 0);
    let bank = source.text()?;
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
            _ => anyhow::bail!("unknown treasure message {signature}"),
        };
        for (language, table) in &mut tables {
            let id = word(word(directory + language.slot() * 4)?)?;
            let text = bank.plain(id, encoding_rs::WINDOWS_1252)?;
            ensure!(
                text.matches(format).count() == 1,
                "invalid treasure notice {id}"
            );
            let template = serde_json::to_string(&text.replace(format, argument))?;
            writeln!(table, "message {signature} = {template};")?;
        }
    }
    shared.push_str(localization::MESSAGE_MARKER);
    output::write(&path, shared.as_bytes())?;
    for (language, table) in tables {
        let path = localization::path(language, "scripts/field/treasure.messages");
        output::write(&library.join(path), table.as_bytes())?;
    }
    Ok(())
}

pub(crate) fn cook(
    source: &Source,
    library: &Path,
    owner: &str,
    context: ScriptContext,
    mut read: impl FnMut(&Source) -> Result<(Vec<u8>, TextEncoding)>,
) -> Result<(String, script_audio::Script)> {
    let (native, encoding) = read(&source.localized(Language::English))?;
    let mut analyzed = super::decode(&native, encoding)?;
    let recorder = if context == ScriptContext::Battle {
        Default::default()
    } else {
        crate::script_input::normalize(context, &mut analyzed)?
    };
    if !recorder.is_empty() {
        let start = analyzed.analysis.header.auxiliary_offset();
        let mut bytes = analyzed.analysis.data.to_vec();
        recorder.localize(&mut bytes, start, Language::English)?;
        analyzed = script_audio::Script::read(&bytes)?;
    }
    let bytes = &analyzed.analysis.data;
    let (path, script) = scripts()?.scenario_file_utf8(owner, bytes, context)?;
    let mut script = String::from_utf8(script)?;
    let english = auxiliary(bytes)?;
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
            let (other, encoding) = read(&source.localized(language))?;
            if other == native && recorder.is_empty() {
                continue;
            }
            let other = quantity_inputs(analyzed.messages(), other)?;
            let mut translated = translation(context, &native, &other, encoding, english)
                .with_context(|| format!("align {destination}"))?;
            recorder.localize(&mut translated, 0, language)?;
            let lines = message::parse_with_encoding(&translated, TextEncoding::Utf8)?;
            ensure!(
                lines.len() == table.offsets.len(),
                "message count changed in {destination}"
            );
            analyzed.voices.extend(script_audio::message_voices(&lines));
            let (text, imports) = scripts()?
                .messages_utf8(&translated, context)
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
            output::write(&library.join(destination), corrected.as_bytes())?;
        }
    }
    if let ScriptContext::FieldScene(id) = context {
        scenarios::correct(id, &mut script)?;
    }
    output::write(&library.join(&path), script.as_bytes())?;
    Ok((path, analyzed))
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

fn auxiliary(bytes: &[u8]) -> Result<&[u8]> {
    let start = scenario::parse_header(bytes)?.auxiliary_offset();
    if start == 0 {
        return Ok(&[]);
    }
    bytes.get(start..).context("invalid auxiliary offset")
}

fn native_code(bytes: &[u8]) -> Result<&[u8]> {
    let start = usize::from(pe::half(bytes, 4)?) * 2;
    bytes.get(..start).context("invalid Steam auxiliary offset")
}

fn translation(
    context: ScriptContext,
    native: &[u8],
    other: &[u8],
    encoding: TextEncoding,
    english: &[u8],
) -> Result<Vec<u8>> {
    let base = native_code(native)?;
    let code = native_code(other)?;
    let bytes = super::utf8(other, encoding)?;
    let region = auxiliary(&bytes)?;
    if base == code {
        return Ok(region.to_vec());
    }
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
        _ => anyhow::bail!("localized scenario has different executable code"),
    };
    ensure!(
        super::code_digest(base) == known.0 && super::code_digest(code) == known.1,
        "unknown localized field revision"
    );
    if context == ScriptContext::FieldScene(380) {
        // Meltokio adds camera setup in English without moving message IDs.
        return Ok(region.to_vec());
    }
    // The English Temple of Lightning adds a diagnostic string before panel_on.
    // Keep every translated body intact, shifting its slot and byte offset.
    const DIAGNOSTIC: &[u8] = b"n\n\0";
    let table = message::offset_table(region)?.context("missing temple messages")?;
    let bodies = table.offsets[0];
    let first = bodies + table.entry_bytes;
    ensure!(
        table.entry_bytes == 4
            && table.offsets.len() == 40
            && english.get(first..first + DIAGNOSTIC.len()) == Some(DIAGNOSTIC)
            && region[bodies..].starts_with(b"panel_on\0"),
        "unexpected temple message order"
    );
    let mut aligned = u32::try_from(first)?.to_be_bytes().to_vec();
    let shift = table.entry_bytes + DIAGNOSTIC.len();
    for offset in table.offsets {
        aligned.extend(u32::try_from(offset + shift)?.to_be_bytes());
    }
    aligned.extend(DIAGNOSTIC);
    aligned.extend(&region[bodies..]);
    aligned.push(0); // retain halfword alignment
    Ok(aligned)
}
