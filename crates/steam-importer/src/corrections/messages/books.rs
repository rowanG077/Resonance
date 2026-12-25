//! Restore page breaks and missing pages from the cooked Steam messages.
use crate::source::Language;
use anyhow::{Context, Result, ensure};

const END: &str = "\\0\";";

// Keep the German telling's six and five pages. Each row length counts
// Unicode characters, preserving the French nonbreaking space. Two French
// breaks separate words that run together in Steam's text.
pub(super) fn reflow(body: &str, language: Language, slot: usize) -> Result<String> {
    let pages: &[&[usize]] = match (language, slot) {
        (Language::English, 33) => &[
            &[21, 34, 43],
            &[44, 50],
            &[54],
            &[29, 41],
            &[31, 36],
            &[40, 47],
        ],
        (Language::English, 35) => &[&[35, 37], &[47, 52], &[47, 51], &[36, 42], &[45]],
        (Language::French, 33) => &[
            &[21, 36, 41],
            &[41, 42],
            &[50],
            &[27, 45],
            &[30, 42],
            &[41, 42],
        ],
        (Language::French, 35) => &[&[36, 39], &[57, 58], &[51, 53], &[36, 48], &[44]],
        _ => anyhow::bail!("unexpected Asgard book passage {slot}"),
    };
    let text = body
        .strip_prefix("u\"")
        .and_then(|s| s.strip_suffix(END))
        .context("expected one Asgard book literal")?
        .replace("\\n", " ");
    let mut chars = text.chars().peekable();
    let mut result = String::from("u\"");
    for (page, rows) in pages.iter().enumerate() {
        if page > 0 {
            result.push_str("\\f\"\n        + u\"");
        }
        for (row, &width) in rows.iter().enumerate() {
            if row > 0 {
                result.push_str("\\n");
            }
            for _ in 0..width {
                result.push(chars.next().context("short Asgard book passage")?);
            }
            chars.next_if_eq(&' ');
        }
    }
    ensure!(chars.next().is_none(), "long Asgard book passage");
    result.push_str(END);
    Ok(result)
}

// Tiga's French reply in Mizuho stops after cue 325. Take both the missing
// cue and the last page from the same message in the English table.
pub(super) fn finish_reply(body: &str, english: &str) -> Result<String> {
    let start = body
        .strip_suffix(END)
        .context("unterminated Mizuho reply")?;
    let page = english
        .rfind("\\f\"")
        .context("missing English closing page")?;
    let closing = &english[page..];
    ensure!(
        !start.contains(", 326))") && closing.contains(", 326))") && closing.ends_with(END),
        "unexpected Mizuho closing cue"
    );
    Ok(format!("{start}{closing}"))
}
