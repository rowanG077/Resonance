//! Apply editorial changes by message ID after recovering companion tables.
//! Work on the local UTF-8 source so edits can also name script constants.
use super::{books, items};
use crate::source::Language;
use anyhow::{Context, Result};
use std::{borrow::Cow, ops::Range};

fn body(text: &str, slot: usize) -> Result<Range<usize>> {
    let label = format!("\n    line_{slot:04} = ");
    let start = text
        .find(&label)
        .with_context(|| format!("missing message {slot}"))?
        + label.len();
    let end = text[start..].find(";\n").context("unterminated message")?;
    Ok(start..start + end + 1)
}

pub(crate) fn field<'a>(
    id: u32,
    language: Language,
    tables: &'a [Cow<'_, str>],
) -> Result<Cow<'a, str>> {
    use Language::*;
    let mut result = Cow::Borrowed(tables[language as usize].as_ref());
    let mut edit =
        |slots: &[usize], change: &dyn Fn(usize, &str) -> Result<String>| -> Result<()> {
            let text = result.to_mut();
            for &slot in slots {
                let range = body(text, slot)?;
                let updated = change(slot, &text[range.clone()])?;
                text.replace_range(range, &updated);
            }
            Ok(())
        };

    // Only the announcement is swapped. The leading padding, recipient
    // and any literal title name belong to the destination language.
    if matches!(language, Spanish | Italian) {
        let slots: &[usize] = match id {
            0 | 11 => &[876],
            13 => &[887, 889, 909, 911],
            22 => &[267],
            23 => &[285, 287],
            27 => &[229],
            28 => &[686, 724],
            312 => &[597, 599, 667],
            315 => &[294, 296, 364],
            327 => &[717, 719],
            372 => &[672],
            374 => &[838],
            533 => &[93, 95],
            _ => &[],
        };
        if !slots.is_empty() {
            let other = if language == Italian {
                Spanish
            } else {
                Italian
            };
            let source = tables[other as usize].as_ref();
            edit(slots, &|slot, text| {
                let original = &source[body(source, slot)?];
                let (speaker, rest) = text.split_once('\n').context("missing title recipient")?;
                let (_, translated) = original.split_once('\n').context("missing title notice")?;
                let (notice, _) = translated
                    .split_once("::Color, 5)")
                    .context("missing title color")?;
                let (_, title) = rest
                    .split_once("::Color, 5)")
                    .context("missing title color")?;
                let combined = format!("{speaker}\n{notice}::Color, 5){title}");
                Ok(rewrap(&combined))
            })?;
        }
    }

    match (id, language) {
        (1, _) => edit(&[246], &|_, s| Ok(s.replace('踪', "そう")))?,
        (2, _) => edit(&[502], &|_, s| Ok(s.replace('靱', "靭")))?,
        (541, _) => edit(&[12], &|_, s| Ok(s.replace('煌', "きら")))?,
        (25, English) => edit(&[68], &|_, s| {
            Ok(s.replace("alll", "all").replace("/f", "\\f"))
        })?,
        (47, English | French) => edit(&[33, 35], &|slot, s| books::reflow(s, language, slot))?,
        (327, French) => {
            let english = tables[English as usize].as_ref();
            edit(&[129], &|slot, s| {
                books::finish_reply(s, &english[body(english, slot)?])
            })?;
        }

        // Award messages must agree with the shared script's actual recipient and title.
        (56, _) => {
            if language == Spanish {
                edit(&[436], &|_, s| {
                    Ok(s.replace("ColetteTurboWaitress", "ColetteDogLover"))
                })?;
            }
            edit(&[614], &|_, s| {
                Ok(s.replace("CharacterId::Colette", "CharacterId::Lloyd")
                    .replace(
                        if language == Spanish {
                            "characters::TitleId::ColetteTurboWaitress"
                        } else {
                            "characters::TitleId::ColetteDogLover"
                        },
                        "s16(characters::TitleId::LloydPalmacostaPro)",
                    ))
            })?;
        }
        (425, Spanish) => edit(&[361], &|_, s| {
            Ok(s.replace("ColetteIllFatedGirl", "ColetteDogLover"))
        })?,
        (91, _) | (469, _) | (499, Italian) => {
            let slots: &[usize] = match id {
                91 if language == English => &[190],
                91 => &[190, 218, 220],
                469 => &[3, 6],
                _ => &[124],
            };
            edit(slots, &|slot, s| items::correct(id, language, slot, s))?;
        }
        (390 | 391, Italian) => {
            let slots = if id == 390 { [749, 775] } else { [474, 500] };
            edit(&slots, &|_, s| {
                Ok(s.replace("CharacterId::Lloyd", "CharacterId::Sheena"))
            })?;
        }

        // Replace literal names and placeholders with the current party names.
        (138, German) => edit(&[86], &|_, s| Ok(inline_name(s, "Presea", "Presea")))?,
        (354, Italian) => edit(&[7], &|_, s| Ok(inline_name(s, "Genis", "Genis")))?,
        (377, German) => edit(&[103], &|_, s| Ok(inline_name(s, "Presea", "Presea")))?,
        (517, French | German | Italian | Spanish) => {
            edit(&[52], &|_, s| Ok(inline_name(s, "Sheena", "Sheena")))?
        }

        // The skit prompt is on the left. Keep the two mapped glyphs.
        (340, Italian) => edit(&[263], &|_, s| {
            Ok(s.replace(r"'angolo in basso\na destra", "a parte sinistra")
                .replace("del \"", "\\x1F\"")
                .replace("il \"", "\\x1F\"")
                .replace("pulsante ", "\\x1F"))
        })?,
        (478, English) => edit(
            &[23],
            &|_, s| Ok(s.replace("u\" to ", "u\" repeatedly to ")),
        )?,

        // Word boundaries and wrapping.
        (13, Italian) => edit(&[881, 903], &|_, s| Ok(s.replace("d'Oro ", "d'Oro\\n")))?,
        (21, Italian) => edit(&[242], &|_, s| Ok(s.replace("solo ", "solo\\n")))?,
        (21, Spanish) => edit(&[284], &|_, s| Ok(s.replace("dicen, ", "dicen,\\n")))?,
        (337, Italian) => edit(&[5, 11], &|_, s| Ok(s.replace("concessa ", "concessa\\n")))?,
        (338, German) => edit(&[25], &|_, s| {
            Ok(s.replace("Geschmack ", "Geschmack\\n")
                .replace("Charakter mit", "Charakter\\nmit"))
        })?,
        (372, English) => edit(&[229], &|_, s| Ok(s.replace("Dadleft", "Dad left")))?,
        (400, German) => edit(&[5], &|_, s| Ok(s.replace("Dunkel ", "Dunkel\\n")))?,
        (484, English) => edit(&[89], &|_, s| Ok(s.replace("reright", "re right")))?,
        (524, German) => edit(&[289], &|_, s| Ok(s.replace(".Jetzt", ".\\nJetzt")))?,
        (535, English) => edit(&[166], &|_, s| Ok(s.replace("Pleaselend", "Please lend")))?,
        _ => {}
    }
    Ok(result)
}

// These specific name and title notices contain only literals and simple
// controls. Rewrap their concatenations after a control changes length.
fn rewrap(text: &str) -> String {
    super::render(text.trim_end_matches(';').split(" + ").map(str::trim))
}

fn inline_name(text: &str, literal: &str, character: &str) -> String {
    let control = format!(
        "message_control(scenario::MessageControl::CharacterName, characters::CharacterId::{character})"
    );
    let start = format!("u\"{literal}");
    if text.contains(&start) {
        rewrap(&text.replace(&start, &format!("{control} + u\"")))
    } else {
        rewrap(&text.replace(literal, &format!("\" + {control} + u\"")))
    }
}

pub(crate) fn skit<'a>(owner: &str, language: Language, text: &'a str) -> Result<Cow<'a, str>> {
    let (slot, literal, character) = match (owner, language) {
        ("skits/zelos-rich-and-poor", Language::German) => (11, "Colette", "Colette"),
        ("skits/sheena-crying-about-the-past", Language::Italian) => (23, "p(SHIHNA)", "Sheena"),
        _ => return Ok(Cow::Borrowed(text)),
    };
    let range = body(text, slot)?;
    let updated = inline_name(&text[range.clone()], literal, character);
    let mut result = text.to_owned();
    result.replace_range(range, &updated);
    Ok(Cow::Owned(result))
}
