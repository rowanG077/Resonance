//! Recover field dialogue from the companion Steam message tables.
use crate::{
    script::{self, NativeMessages, control},
    script_audio,
    source::{Language, Source},
};
use anyhow::{Context, Result, ensure};
use std::{
    borrow::Cow::{self, Borrowed, Owned},
    collections::BTreeSet,
};
use symphonia_constants::{CharacterId, MessageControl};

mod books;
mod corrections;
mod items;
pub(crate) use corrections::{field, skit};

fn render<'a>(parts: impl IntoIterator<Item = &'a str>) -> String {
    let mut result = String::new();
    symphonia_script_compiler::scenario::write_message_parts(
        &mut result,
        "    line_0000 = ".len(),
        parts,
    );
    result.push(';');
    result
}

fn replace<'a>(body: &'a [u8], from: &[u8], to: &[u8]) -> Cow<'a, [u8]> {
    let Some(at) = body.windows(from.len()).position(|w| w == from) else {
        return Cow::Borrowed(body);
    };
    let mut updated = body.to_vec();
    updated.splice(at..at + from.len(), to.iter().copied());
    Cow::Owned(updated)
}

fn leading_voice(body: &[u8]) -> Result<&[u8]> {
    let expression = body
        .strip_prefix(&[MessageControl::Voice.raw()])
        .context("missing leading voice control")?;
    Ok(&body[..1 + script::expression_length(expression)?])
}

fn glyph(id: usize) -> [u8; 7] {
    control(
        MessageControl::Evaluate,
        crate::menu_art::BUTTON_FRAMES[id] as u8,
    )
}

// Replace only whole highlighted button names. Leave place names, vehicles
// and movement labels for the ordinary dialogue pass.
fn button_labels(mut body: &[u8], ids: &[Option<usize>]) -> Result<Vec<u8>> {
    let reset = control(MessageControl::Color, 0);
    let mut result = Vec::new();
    for &id in ids {
        let start = body
            .iter()
            .position(|&b| b == MessageControl::Color.raw())
            .context("missing button label")?;
        let end = body
            .windows(reset.len())
            .position(|w| w == reset)
            .context("missing button label reset")?;
        ensure!(start < end, "empty button label");
        if let Some(id) = id {
            result.extend_from_slice(&body[..start]);
            result.extend(glyph(id));
        } else {
            result.extend_from_slice(&body[..end + reset.len()]);
        }
        body = &body[end + reset.len()..];
    }
    result.extend_from_slice(body);
    Ok(result)
}

// Movement labels sometimes share a highlight with the rest of the
// instruction. Replace only the label, including any wrap inside its name.
fn movement_label(text: &[u8]) -> Option<usize> {
    const LABELS: [&[u8]; 6] = [
        b"Control Stick",
        b"ControlStick",
        b"Stick de Control",
        b"Stick\nde Control",
        b"stick directionnel",
        b"stick\ndirectionnel",
    ];
    LABELS.into_iter().find_map(|label| {
        text.get(..label.len())?
            .eq_ignore_ascii_case(label)
            .then_some(label.len())
    })
}

fn dialogue_controls(
    mut body: Cow<'_, [u8]>,
    encoding: script::TextEncoding,
) -> Result<Cow<'_, [u8]>> {
    let mut voiced = false;
    let mut at = 0;
    while let Some(&byte) = body.get(at) {
        if byte == MessageControl::Voice.raw() {
            if voiced {
                // Instant reveal would start both recordings on one channel
                // and cut off the first, so give each voice its own page.
                // Keep any alignment padding with the following control.
                let split = at - usize::from(body[..at].ends_with(&[0x1f]));
                if body[..split].ends_with(b"\n") {
                    body.to_mut()[split - 1] = 12;
                } else {
                    body.to_mut().insert(split, 12);
                    at += 1;
                }
            }
            voiced = true;
        }
        at += 1;
        match byte {
            0 => break,
            12 => voiced = false,
            1..=9 | 0x11 | 0x12 => {
                at += script::expression_length(&body[at..])?;
                if byte == MessageControl::Color.raw()
                    && let Some(len) = movement_label(&body[at..])
                {
                    let movement = glyph(0);
                    body.to_mut().splice(at..at + len, movement);
                    at += movement.len();
                }
            }
            _ if encoding.is_lead_byte(byte) => at += 1,
            _ => {}
        }
    }
    Ok(body)
}

// Palmacosta's quiz compares the chosen row to a one-based answer in
// memory[0x0840]. The translated options are in different orders, and
// several Italian questions have only three choices.
fn quiz(body: &[u8], question: usize, language: Language) -> Result<Cow<'_, [u8]>> {
    let expected = [3, 1, 2, 2, 1, 3, 3, 2, 2, 3];
    let answers = match language {
        Language::English => expected,
        Language::French => [2, 1, 2, 4, 1, 3, 4, 1, 2, 3],
        Language::Spanish => [3, 4, 2, 1, 3, 3, 4, 1, 2, 3],
        Language::German => [1, 3, 4, 3, 2, 3, 3, 2, 2, 3],
        Language::Italian => [2, 1, 1, 3, 2, 3, 1, 2, 2, 3],
    };
    let (from, to) = (answers[question], expected[question]);
    if from == to {
        return Ok(Borrowed(body));
    }
    let text = body
        .strip_prefix(&[0x1f])
        .unwrap_or(body)
        .strip_prefix(&control(MessageControl::Delay, 0))
        .context("missing quiz delay")?;
    let mut rows: Vec<_> = text
        .strip_suffix(&[0])
        .context("unterminated quiz")?
        .split(|&b| b == b'\n')
        .collect();
    ensure!(rows.len() >= from.max(to), "missing quiz answer");
    rows.swap(from - 1, to - 1);
    let mut updated = body[..body.len() - text.len()].to_vec();
    updated.extend(rows.join(&b'\n'));
    updated.push(0);
    Ok(Owned(updated))
}

/// Steam's updated .bin_ can leave slots to the matching .bin. Fill those
/// slots first so the corrections below can use either complete table.
pub(crate) fn scenario(
    source: &Source,
    id: u32,
    name: &str,
    original_voices: &mut BTreeSet<Option<i32>>,
) -> Result<(Vec<u8>, script::TextEncoding)> {
    use Language::{English, French, German, Italian, Spanish};
    let (bytes, encoding) = source.scenario(name)?;
    // Archive reads normally fall back to English. Only pair files from
    // the same archive when looking up a localized message by slot.
    if source.has_localized(&format!("{name}_")) != source.has_localized(name) {
        return Ok((bytes, encoding));
    }
    let Some(original) = source.read(name)? else {
        return Ok((bytes, encoding));
    };
    let mut current = NativeMessages::read(&bytes)?;
    let original = NativeMessages::read(&original)?.lines;
    if current.lines.is_empty() || current.lines.len() != original.len() {
        return Ok((bytes, encoding));
    }
    let missing = |body: &[u8]| body == [0] || body == b"[JP]\0";
    for (line, &alternate) in current.lines.iter_mut().zip(&original) {
        if missing(line) && !missing(alternate) && script::decode_line(alternate, encoding).is_ok()
        {
            *line = alternate;
        }
    }
    let restored = current.rewrite(|slot, body| {
        let alternate = |language| -> Result<Vec<u8>> {
            let (other, _) = source.localized(language).scenario(name)?;
            Ok(NativeMessages::read(&other)?
                .lines
                .get(slot)
                .context("missing alternate message")?
                .to_vec())
        };
        let old = original[slot];
        let edited = match (id, slot, source.language) {
            // Sheena's reply was replaced with Zelos's line 78.
            (25, 68, _) => Borrowed(old),
            // Unavailable prizes have a different response from insufficient chips.
            (28, 63 | 65 | 71 | 73 | 77, _) => Borrowed(old),
            // The stone monument test waits for dialogue advance. Keep the
            // original inline button and show Confirm for the update's fixed A.
            (31, 269, _) => replace(old, &glyph(8), &glyph(6)),
            // These answers must occupy the rows selected by show_choice.
            (28, 626 | 1062, _)
            | (28, 1016 | 1020, German)
            | (39, 60, English | French)
            | (81, 42, _)
            | (202, 85, _)
            | (211, 347, _)
            | (254, 100 | 102 | 104, _)
            | (320, 19 | 37, _)
            | (362, 108, _)
            | (390, 741..=757 | 767..=783 | 793..=809, _)
            | (391, 466..=482 | 492..=508 | 518..=534, _) => Borrowed(old),
            // Keep the updated book title and start the answers on row three.
            (47, 29, _) => replace(body, b"\n", b"\n\n"),
            // Both revisions wrap one answer across two selectable rows.
            (123, 59, German) => replace(body, b"zuerst\n", b"zuerst "),
            (511, 68, Italian) => replace(body, b"per\n", b"per "),
            // Altamira selects lines 5–10 and Flanoir selects lines 2–4.
            (28, 1092, language) if language != English => replace(body, b"\x0c", b"\n\x0c"),
            (310, 571, German) => replace(body, b"\n", b" "),
            (310, 571, Italian) => Owned([b"\n".as_slice(), body].concat()),
            // Seven quantity inputs in the auxiliary window and a separate
            // inventory counter in the main window.
            (28, 1024..=1036, Spanish) | (28, 1038, _) => Borrowed(old),
            (55, 65..=101, language) if (slot - 65).is_multiple_of(4) => {
                quiz(body, (slot - 65) / 4, language)?
            }
            // The update prints "(LLOYD)" in place of the player's saved name.
            (56, 612, English) => Borrowed(old),
            // The exam win and loss both announce the tie score in the update.
            (68 | 69 | 72 | 73, 221 | 245, English | French) => Borrowed(old),
            (77, 161, German | Italian | Spanish) => {
                Owned(button_labels(body, &[6, 16, 6, 14, 6, 18].map(Some))?)
            }
            // These EC lessons retain stray lead bytes from the old arrow
            // symbols. Replace them with native message padding.
            (78, 146, English | French) => Owned(
                body.iter()
                    .map(|&b| if b == 0x81 { 0x1f } else { b })
                    .collect(),
            ),
            (78, 146, _) => Owned(button_labels(
                body,
                &[
                    None,
                    None,
                    None,
                    Some(6),
                    Some(24),
                    Some(14),
                    Some(16),
                    Some(8),
                ],
            )?),
            // Restore the Long-range Mode prompt and the missing pages on
            // discoveries, exploration and the button that toggles the mode.
            (81, 38 | 40, _) => Borrowed(old),
            // Colette's branch stops just before she reads the seals aloud.
            (124, 95, _) => Borrowed(old),
            // The Tower transport question survives in English in R04/R05.
            (150, 254, English) | (535, 266, English) | (536, 159, English) if body == [0] => {
                Owned(alternate(German)?)
            }
            // The climb tutorial calls the action button “Aktionstaste” in
            // the companion and names a fixed A button in the update.
            (193, 119, German) => Borrowed(old),
            (218, 66, language) if language != English => {
                Owned(button_labels(body, &[2, 10].map(Some))?)
            }
            // Messages 68 and 70 open together. The original omits the
            // duplicate cue on 68 and lets 70 play the combined reply.
            (221, 68, _) => Borrowed(old),
            // These translations use Thoda Geyser's recording. Restore the
            // scene's own first cue without changing later cues or page breaks.
            (221, 148, German | Italian | Spanish) | (510, 132, German) => replace(
                body,
                leading_voice(body)?,
                leading_voice(&alternate(English)?)?,
            ),
            // Both Gnomelette prompts have the Ring glyph in the companion.
            // The active English and Spanish updates name the Ring directly.
            (235, 649, _) | (237, 192, French | German | Italian) => Borrowed(old),
            // Both pages of the EX Gem lesson use Confirm.
            (238, 310, English) => replace(body, &glyph(8), &glyph(6)),
            // The translated EX lesson and later dialogue are shifted by
            // one message. Keep the updated button instructions. Both
            // versions repeat an earlier line in place of voice 194.
            (238, 310, _) => Owned(button_labels(current.lines[308], &[6, 6].map(Some))?),
            (238, 593, language) if language != English => Owned(alternate(English)?),
            (238, 302..=614, language) if language != English => Borrowed(old),
            // The German and French Rheaird lessons combine boarding and landing.
            (266, 34, German) => Owned(button_labels(
                body,
                &[Some(8), None, Some(6), Some(24), Some(14), Some(16)],
            )?),
            (266, 34, French) => Owned(button_labels(
                body,
                &[Some(8), None, None, Some(6), Some(24), Some(14), Some(16)],
            )?),
            (266, 34, Italian | Spanish) => Owned(button_labels(
                body,
                &[
                    None,
                    Some(8),
                    None,
                    Some(6),
                    Some(24),
                    Some(14),
                    Some(16),
                    Some(8),
                ],
            )?),
            // Lloyd's question was replaced by Sheena's defeat line 103.
            (329, 89, _) => Borrowed(old),
            // Only movement changes targets. The directional pad issues orders.
            (332, 104, English) => replace(
                body,
                &[b" or press \x1f".as_slice(), &glyph(27)].concat(),
                b"",
            ),
            (332, 104, _) => Owned(button_labels(body, &[Some(16)])?),
            // Phaidra's lesson reverted to Japanese. The French companion
            // repeats the earlier refusal (155) when Colette is finally ready.
            (336, 169, French) => Owned(alternate(English)?),
            (336, 142..=203, language) if language != English => Borrowed(old),
            // Keep the book's title above the two selectable rows.
            (337, 3, language) if language != English => Borrowed(old),
            // Slot 5 swaps Spanish and Italian. Slot 11 holds the same book
            // in the selected language.
            (337, 5, Spanish | Italian) if current.lines.len() > 11 => Borrowed(current.lines[11]),
            // Only the companion has all the pages of the cooking lesson.
            (338, 25, _) => Borrowed(old),
            (347, 24, _) => Borrowed(old), // Raine's voice instead of Colette's.
            (350, 7, language) if language != English => Owned(button_labels(body, &[Some(23)])?),
            (350, 9 | 13, language) if language != English => {
                Owned(button_labels(body, &[6, 8, 10, 12].map(Some))?)
            }
            // These shelves open the books in slots 211, 213, 215, 217 and 219.
            (362, 191 | 195 | 199 | 203 | 207, _) => Borrowed(old),
            (478, 23, language) if language != English => Owned(button_labels(body, &[Some(6)])?),
            // The Spanish originals omit Genis's ID in the name control.
            (524, 349 | 399, Spanish) if body == [0] => replace(
                old,
                b"\x01\x00\x30\xff\x20",
                &control(MessageControl::CharacterName, CharacterId::Genis.raw()),
            ),
            _ => Borrowed(body),
        };
        // Keep the source recordings available in the field's speech bank
        // even when a corrected line selects a different take.
        if edited.as_ref() != body && body.contains(&MessageControl::Voice.raw()) {
            let line = script::decode_line(body, encoding)?;
            original_voices.extend(script_audio::message_voices(&[line]));
        }
        dialogue_controls(edited, encoding)
    })?;
    Ok((restored, encoding))
}
