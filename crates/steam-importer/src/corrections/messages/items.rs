//! Use the same items in the messages as in the field's inventory operations.
use crate::source::Language;
use anyhow::{Context, Result, ensure};
use symphonia_constants::ItemId;

const EIGHT: &str = "message_control(scenario::MessageControl::Number, 8)";

fn name(item: ItemId) -> String {
    format!("message_control(scenario::MessageControl::ItemName, items::ItemId::{item})")
}

pub(super) fn correct(id: u32, language: Language, slot: usize, body: &str) -> Result<String> {
    use Language::{French, German, Italian, Spanish};
    let body = body
        .strip_suffix(';')
        .context("unterminated item message")?;
    let mut parts: Vec<_> = body
        .split(" + ")
        .map(|part| part.trim().to_owned())
        .collect();
    match (id, slot, language) {
        // The fourth reward costs 12. Keep the local decimal separator and padding.
        (91, 190, _) => {
            let price = parts
                .iter()
                .position(|p| p == EIGHT)
                .context("missing reward price")?;
            ensure!(price > 0, "missing reward label");
            let (before, row) = parts[price - 1]
                .rsplit_once("\\n")
                .context("missing reward row")?;
            let (_, padding) = row.split_once(':').context("missing price separator")?;
            parts.splice(
                price - 1..=price,
                [
                    format!("{before}\\n\""),
                    name(ItemId::MetalSphere),
                    format!("u\":{padding}"),
                    "message_control(scenario::MessageControl::Number, 12)".to_owned(),
                ],
            );
        }
        // These translations spell out the item inside a single text literal.
        (91, 218, French | Spanish) | (469, 3 | 6, French | Spanish) => {
            ensure!(
                parts.len() == 1 && body.starts_with("u\"") && body.ends_with("\\0\""),
                "expected one item literal"
            );
            let (words, item) = match (id, language) {
                (91, French) => (2, ItemId::MetalSphere),
                (91, _) => (3, ItemId::MetalSphere),
                (469, French) => (4, ItemId::EXGemLv2),
                _ => (3, ItemId::EXGemLv2),
            };
            let (space, _) = body
                .match_indices(' ')
                .nth(words - 1)
                .context("missing item label")?;
            let (before, label) = body.split_at(space + 1);
            let after = if id == 91 {
                label.find(".\\0\"").map(|end| &label[end..])
            } else {
                label.split_once(" 1").map(|(_, rest)| rest)
            }
            .context("missing end of item label")?;
            parts = vec![format!("{before}\""), name(item), format!("u\"{after}")];
        }
        // Keep the alignment byte before the color reset.
        (91, 220, French | Spanish) => {
            let [_, color, label, ..] = &parts[..] else {
                anyhow::bail!("missing reward highlight")
            };
            ensure!(
                color == "message_control(scenario::MessageControl::Color, 5)"
                    && label.ends_with("\\x1F\""),
                "unexpected reward label"
            );
            parts.splice(2..3, [name(ItemId::MetalSphere), "u\"\\x1F\"".to_owned()]);
        }
        (91, 218 | 220, German | Italian) | (469, 3 | 6, _) => {
            let (old, item) = match (id, language) {
                (91, German) => (EIGHT.to_owned(), ItemId::MetalSphere),
                (91, Italian) => (name(ItemId::BeastHide), ItemId::MetalSphere),
                _ => (name(ItemId::EXGemLv1), ItemId::EXGemLv2),
            };
            let part = parts
                .iter_mut()
                .find(|p| **p == old)
                .context("missing item control")?;
            *part = name(item);
        }
        // The unresolved ingredient is the only parenthesized label.
        (499, 124, Italian) => {
            let part = parts
                .iter_mut()
                .find(|p| p.starts_with("u\"(") && p.ends_with(")\""))
                .context("missing ingredient placeholder")?;
            *part = name(ItemId::Pasta);
        }
        _ => anyhow::bail!("unexpected item message in field {id}, slot {slot}"),
    }

    Ok(super::render(parts.iter().map(String::as_str)))
}
