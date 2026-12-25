//! Localized item, technique and status captions.
use crate::{menu_labels, output, source::Source};
use anyhow::{Result, ensure};
use serde_json::json;
use std::{collections::BTreeMap, path::Path};

// Language directory, first row, key prefix and consecutive caption names.
// The two party-swap prompts share rows with the equipment and technique pages.
#[rustfmt::skip]
const CAPTIONS: &[(u32, u32, &str, &[&str])] = &[
    (0x8b87e8,  3, "", &[
        "next", "strength", "defense", "slash", "accuracy", "attack", "thrust",
        "evasion", "intelligence", "luck", "element_attack", "element_defense",
        "weak", "absorb", "invalid", "reduce", "status", "growth",
    ]),
    (0x8b87b8,  0, "", &["weapon", "body", "head", "arm", "accessory_1", "accessory_2"]),
    (0x8b87d0,  0, "growth_", &[
        "hp", "tp", "strength", "defense", "intelligence", "evasion", "accuracy",
    ]),
    (0x8b943c, 27, "", &["collectors_book"]),
    (0x8b943c, 29, "", &["discard", "transformed", "discarded", "confirm_discard"]),
    (0x8b943c, 35, "", &["select_item"]),
    (0x8b943c, 37, "", &["select_target"]),
    (0x8b943c, 39, "", &[
        "equip_target", "transform_full", "transform_empty", "holy_aura", "dark_aura",
    ]),
    (0x8bfd2c,  0, "item_", &menu_labels::EQUIPMENT_STATS),
    (0x8bfd5c,  1, "", &[
        "optimal", "remove", "change_order", "optimal_selection", "optimal_slash",
        "optimal_thrust", "item_attack", "stat_arrow",
    ]),
    (0x8bfd5c,  3, "", &["party_swap"]),
    (0x8bfd44,  0, "", &["alphabetical", "parameter"]),
    (0x8b8890,  3, "tech_", &["usage"]),
    (0x8b8890,  5, "tech_", &["remove"]),
    (0x8b8890,  7, "tech_", &[
        "execute", "forget", "auto", "unison", "control", "select", "shortcut",
        "unison_title", "attack", "target",
    ]),
    (0x8b8890, 18, "tech_", &["cannot_forget", "related", "forget_warning", "forget_confirm"]),
    (0x8b8890, 24, "", &["unison_title"]),
    (0x8b8890, 16, "", &["party_swap_target"]),
    (0x8b8860,  0, "tech_", &["manual", "semi_auto", "auto_mode"]),
    (0x8b8878,  0, "tech_", &[
        "strength", "slash", "thrust", "defense", "luck", "accuracy", "evasion", "intelligence",
    ]),
    (0x8b9340,  2, "party_", &["slash", "thrust", "defense", "accuracy", "evasion"]),
    (0x8b9340,  8, "party_", &["luck", "attack"]),
];

pub(crate) fn cook(source: &Source, output: &Path) -> Result<()> {
    let language = source.language;
    let source = source.menu()?;
    let mut labels = BTreeMap::new();
    for &(directory, first, prefix, keys) in CAPTIONS {
        let table = source.directory(directory)?;
        for (index, key) in (first..).zip(keys) {
            let mut text = source.caption(table, index)?;
            // A few translations omit captions required by the shared menu pages.
            if text.is_empty() {
                text = source.caption(source.word(directory + 4)?, index)?;
            }
            ensure!(
                !text.is_empty(),
                "missing menu caption {directory:#x}:{index}"
            );
            labels.insert(format!("{prefix}{key}"), text);
        }
    }
    let techniques = source.directory(0x8b8890)?;
    let player = source.caption(techniques, 25)?;
    ensure!(
        player.matches('1').count() == 1,
        "unrecognized Unison player caption"
    );
    let player = player.replace('1', "%d");
    for index in 2..=4 {
        ensure!(
            source.caption(techniques, 24 + index)? == player.replace("%d", &index.to_string()),
            "inconsistent Unison player captions"
        );
    }
    labels.insert("unison_player".into(), player);
    ensure!(
        labels.len() == 98,
        "incomplete native menu presentation labels"
    );
    labels.extend(menu_labels::engine(language)?.presentation);
    let inventory = source.directory(0x8b943c)?;
    let prompt = source.caption(inventory, 38)?;
    let bottle = source.caption(inventory, 36)?;
    let items = json!({
        "item_categories": source.strings(0x8b7188, 48)?,
        "inventory_categories": source.strings(0x8b71d0, 9)?,
        "item_group_prompt": crate::text::action_prompt(&prompt)?,
        "item_bottle_count": resonance_importer::decode_menu_text(&bottle, 8)?,
    });
    let mut conditions = BTreeMap::new();
    let table = source.directory(0x8b8830)?;
    for (key, index) in [
        ("poison", 5),
        ("severe_poison", 6),
        ("paralysis", 7),
        ("petrified", 8),
        ("curse", 9),
        ("attack_up", 12),
        ("attack_down", 13),
        ("defense_up", 14),
        ("defense_down", 15),
        ("accuracy_up", 16),
        ("accuracy_down", 17),
        ("magic_attack_up", 18),
        ("magic_attack_down", 19),
        ("magic_defense_up", 20),
        ("knockout", 31),
    ] {
        conditions.insert(key, source.caption(table, index)?);
    }
    let ex = source.directory(0x8cb88c)?;
    let status = json!({
        "conditions": conditions,
        "technical_type": source.caption(ex, 16)?,
        "strike_type": source.caption(ex, 15)?,
    });
    output::json(
        &output.join(resonance_content::menu_data::PRESENTATION_PATH),
        &json!({"labels": labels, "items": items, "status": status}),
    )
}
