//! Native casino text uses inline layout commands instead of normal menu controls.
use crate::prelude::*;

pub(super) fn read(menu: &Menu<'_>, labels: &mut BTreeMap<String, String>) -> Result<()> {
    let mut game = |prefix: &str, directory, keys: &[&str]| -> Result<()> {
        for (key, text) in keys.iter().zip(menu.strings(directory, keys.len() as u32)?) {
            labels.insert(format!("{prefix}_{key}"), caption(&text, prefix == "slots"));
        }
        Ok(())
    };
    game("blackjack", 0x8b5b44, &["topics"])?;
    game(
        "blackjack",
        0x8b5ae4,
        &[
            "menu",
            "choose_topic",
            "set_bet",
            "ask_split",
            "ask_insurance",
            "ask_hit",
            "continue",
            "insurance_lost",
            "lose",
            "win",
            "draw",
            "payout",
            "scores",
            "insurance_won",
            "dealer_bust",
            "player_bust",
            "both_bust",
            "insurance_void",
            "bust",
            "record",
            "split_funds",
            "split_result",
            "left",
            "right",
            "no_chips",
        ],
    )?;
    game(
        "blackjack",
        0x8b5b2c,
        &["hit", "stay", "split", "insurance"],
    )?;
    game("blackjack", 0x8b5b14, &["bet", "chips"])?;
    game("blackjack", 0x8b5afc, &["yes", "no"])?;
    game("slots", 0x8b5708, &["continue", "set_bet", "instructions"])?;
    game("slots", 0x8b5738, &["bet", "chips"])?;
    game("slots", 0x8b5720, &["yes", "no"])?;
    game("slots", 0x8b5780, &["help"])?;
    for (index, text) in menu.strings(0x8b5b5c, 12)?.into_iter().enumerate() {
        labels.insert(format!("blackjack_help_{index}"), caption(&text, false));
    }
    Ok(())
}

// Keep the original line breaks and variable order. The player supplies
// remapped input glyphs, card faces, columns and page numbers at draw time.
fn caption(text: &str, slots: bool) -> String {
    let mut result = String::new();
    for (index, page) in text.split('\x0c').enumerate() {
        if index != 0 {
            result.push_str("{page}");
        }
        let mut page = page.split("<abspos(").next().unwrap().trim_end();
        while let Some((before, tag)) = page.split_once('<') {
            result.push_str(before);
            let Some((tag, rest)) = tag.split_once('>') else {
                break;
            };
            page = rest;
            let Some((kind, args)) = tag.strip_suffix(')').and_then(|tag| tag.split_once('('))
            else {
                continue;
            };
            let value = args.split(',').next().unwrap();
            match (kind, value) {
                ("ofsx", "180" | "210") => result.push_str("{tab}"),
                ("ofsx", "220" | "162" | "208" | "124") => result.push(' '),
                ("speff", "5") => result.push_str("{move}"),
                ("speff", "1") => result.push_str("{stick}"),
                ("speff", "15") => result.push_str("{ok}"),
                ("speff", "9") => result.push_str("{cancel}"),
                ("speff", "11") => result.push_str(if slots { "{max}" } else { "{repeat}" }),
                ("speff", "13") => result.push_str("{spin}"),
                ("speff", "23") => result.push_str("{ten}"),
                ("card", _) => result.push_str(&format!("{{card:{value}}}")),
                ("suuji", _) => result.push_str(&format!("{{{value}}}")),
                _ => {}
            }
        }
        result.push_str(page);
        result.truncate(result.trim_end().len());
    }
    result.replace("SELECT", "{help}").replace('\u{a0}', " ")
}
