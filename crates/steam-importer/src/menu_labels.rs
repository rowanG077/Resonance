//! Native menu captions, with numbered saves normalized to the shared A/B banks.
use crate::{Language, source::Source};
use anyhow::{Context, Result, ensure};
use resonance_content::menu::{self, EngineLabels};
use std::collections::BTreeMap;
mod casino;

pub(super) fn engine(language: Language) -> Result<EngineLabels> {
    let english = menu::engine();
    let text = match language {
        Language::English => return Ok(english.clone()),
        Language::French => include_str!("menu_labels/french.json"),
        Language::Spanish => include_str!("menu_labels/spanish.json"),
        Language::German => include_str!("menu_labels/german.json"),
        Language::Italian => include_str!("menu_labels/italian.json"),
    };
    let captions: EngineLabels = serde_json::from_str(text)?;
    ensure!(
        captions.ui.keys().eq(english.ui.keys())
            && captions.presentation.keys().eq(english.presentation.keys()),
        "incomplete {language:?} menu translations"
    );
    Ok(captions)
}

// Shop comparisons and the item panel follow the same stat order.
pub(super) const EQUIPMENT_STATS: [&str; 7] = [
    "slash",
    "thrust",
    "defense",
    "accuracy",
    "evasion",
    "intelligence",
    "luck",
];

// Language directory, first row, key prefix and consecutive caption names.
#[rustfmt::skip]
const CAPTIONS: &[(u32, u32, &str, &[&str])] = &[
    // Native shop drawing at 0x51c79a / 0x51d741 / 0x51db62 uses short stat labels.
    (0x8b88e4,  0, "shop_", &["buy", "sell", "equip", "exit"]),
    (0x8b88fc,  0, "shop_", &EQUIPMENT_STATS),
    (0x8b8914,  0, "shop_", &[
        "status", "empty", "confirm", "yes", "no", "total", "gald", "select",
        "add", "reduce", "ok", "info",
    ]),
    (0x8b8914, 15, "shop_", &["attack"]),
    (0x8b8914, 17, "shop_", &["cannot_equip"]),
    (0x8b9328,  0, "", &[
        "tech", "unison", "strategy", "status", "synopsis", "items", "ex_skill",
        "equip", "cooking", "system", "save", "load", "customize",
    ]),
    (0x8b9310,  0, "", &["gald", "time", "encounter", "combo", "next"]),
    (0x8b9340,  0, "", &["hp", "tp"]),
    (0x8b87e8,  1, "", &["level", "experience"]),
    (0x8dfa9c,  0, "world_", &["item_full"]),
    (0x8dfab4,  0, "world_", &["item"]),
    (0x8dfacc,  0, "world_", &["guidepost"]),
    (0x8dfae4,  0, "world_", &["enter", "leave"]),
    (0x8dfafc,  0, "world_", &["to_tethe_alla", "to_sylvarant"]),
    (0x8dfbbc,  0, "world_", &["disembark", "embark"]),
];

pub(crate) fn read(source: &Source) -> Result<BTreeMap<String, String>> {
    let menu = source.menu()?;
    let mut labels = BTreeMap::new();
    casino::read(&menu, &mut labels)?;
    for &(directory, first, prefix, keys) in CAPTIONS {
        let table = menu.directory(directory)?;
        for (index, key) in (first..).zip(keys) {
            let key = format!("{prefix}{key}");
            let id = menu.word(table + index * 4)?;
            let mut text = menu.bank.menu(id, encoding_rs::WINDOWS_1252)?;
            // The Spanish inventory-full notice has a corrupt final consonant.
            if source.language == Language::Spanish && key == "world_item_full" {
                text = text.replace('Ô', "s");
            }
            if matches!(
                key.as_str(),
                "world_item" | "world_item_full" | "world_guidepost"
            ) {
                ensure!(text.matches("%s").count() == 1, "invalid world notice {id}");
            }
            labels.insert(key, text);
        }
    }
    // The technique panel changes color before printing the numeric cost.
    let cost = menu.caption(menu.directory(0x8b8890)?, 0)?;
    labels.insert(
        "tech_cost".into(),
        cost.strip_suffix("\x0c\t%d")
            .context("invalid Steam technique cost format")?
            .into(),
    );
    save(source, &mut labels)?;
    // Localized field-action captions are inline arrays of 26 text IDs.
    let actions = 0x8d7e8c + menu.slot * 26 * 4;
    for (index, key) in [
        (0, "go_in"),
        (1, "talk"),
        (3, "shop"),
        (4, "examine"),
        (5, "open"),
        (6, "push"),
        (7, "pull"),
        (8, "operate"),
        (9, "switch"),
        (10, "climb"),
        (11, "descend"),
        (12, "jump"),
        (13, "hit"),
        (14, "read"),
        (15, "rest"),
        (16, "eat"),
        (17, "go_out"),
        (18, "move"),
        (19, "grab"),
        (20, "question"),
        (21, "exclamation"),
        (23, "warp"),
    ] {
        labels.insert(key.into(), menu.caption(actions, index)?);
    }
    labels.extend(engine(source.language)?.ui);
    Ok(labels)
}

fn save(source: &Source, labels: &mut BTreeMap<String, String>) -> Result<()> {
    let caption = localization(source)?;
    for (key, native) in [
        ("save", "mn_data_save"),
        ("load", "mn_data_load"),
        ("empty", "mn_data_nodata"),
        ("gald", "mn_data_gald"),
        ("play_time", "mn_data_playtime"),
        ("encounters", "mn_data_encounter"),
        ("max_combo", "mn_data_maxcombo"),
        ("yes", "mn_custom_text_yes"),
        ("no", "mn_custom_text_no"),
    ] {
        labels.insert(key.into(), caption(native)?);
    }
    // Native drawing at 0x5065c7 formats the selected numbered save into these
    // keys. Resonance's existing contract instead selects one caption per bank.
    for action in ["save", "load", "overwrite"] {
        let text = caption(&format!("mn_data_{action}confirm"))?;
        ensure!(
            text.matches('%').count() == 1 && text.contains("%d"),
            "unexpected Steam save prompt format"
        );
        for (key, bank) in [("a", "A"), ("b", "B")] {
            labels.insert(format!("confirm_{action}_{key}"), text.replace("%d", bank));
        }
    }
    Ok(())
}

pub(crate) fn localization(source: &Source) -> Result<impl Fn(&str) -> Result<String>> {
    let resource = source.require("LOC.TXT")?;
    let (text, invalid) = encoding_rs::WINDOWS_1252.decode_without_bom_handling(&resource);
    ensure!(!invalid, "invalid Steam menu localization encoding");
    let rows = text.lines().map(row).collect::<Result<Vec<_>>>()?;
    ensure!(rows.len() == 7, "unexpected Steam localization languages");
    let keys = &rows[0];
    ensure!(
        !keys.is_empty() && rows.iter().all(|row| row.len() == keys.len()),
        "inconsistent Steam localization columns"
    );
    // Header, unused Japanese row, then the five selectable text languages.
    let index = source.language.slot() as usize + 1;
    let mut labels = BTreeMap::<String, String>::new();
    for (key, value) in keys.iter().zip(&rows[index]) {
        ensure!(
            !key.is_empty() && labels.insert(key.clone(), value.trim().into()).is_none(),
            "duplicate Steam localization key {key}"
        );
    }
    Ok(move |key: &str| {
        let text = labels
            .get(key)
            .with_context(|| format!("missing Steam menu label {key}"))?;
        ensure!(
            !text.is_empty() && text.chars().all(|ch| !ch.is_control()),
            "invalid Steam menu label {key}"
        );
        Ok(text.clone())
    })
}

fn row(line: &str) -> Result<Vec<String>> {
    let mut chars = line.chars().peekable();
    let mut cells = Vec::new();
    loop {
        let mut cell = String::new();
        if chars.peek() == Some(&'"') {
            chars.next();
            loop {
                match chars
                    .next()
                    .context("unterminated Steam localization quote")?
                {
                    '"' if chars.peek() == Some(&'"') => {
                        chars.next();
                        cell.push('"');
                    }
                    '"' => break,
                    ch => cell.push(ch),
                }
            }
        } else {
            while chars.peek().is_some_and(|&ch| ch != ',') {
                let ch = chars.next().unwrap();
                ensure!(ch != '"', "unexpected Steam localization quote");
                cell.push(ch);
            }
        }
        cells.push(cell);
        match chars.next() {
            None => return Ok(cells),
            Some(',') => (),
            Some(_) => anyhow::bail!("text after Steam localization quote"),
        }
    }
}
