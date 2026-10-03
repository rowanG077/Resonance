//! Native strategy tables directly into named orders and formation choices.
use crate::{Language, characters, output, pe, source::Source, text::Menu};
use anyhow::{Context, Result, ensure};
use resonance_content::{
    items::Characters,
    strategy::{
        self, Actions, Caption, Choice, Choices, Document, Group, Keyboard, Lane, Orders,
        Overrides, Preset,
    },
};
use std::{collections::BTreeMap, path::Path};

pub(crate) fn cook(source: &Source, library: &Path) -> Result<()> {
    let menu = source.menu()?;
    let image = menu.image;
    let (default_ids, lanes) = formation(image, 0x52aff5)?;
    ensure!(
        (default_ids, lanes) == formation(image, 0x52c3bb)?,
        "strategy preview formation rules differ"
    );
    let mut default_positions = BTreeMap::new();
    for (index, id) in default_ids.into_iter().enumerate() {
        ensure!(
            (1..=6).contains(&id),
            "invalid default strategy position {id}"
        );
        default_positions.insert(
            characters::source_key(index as u32 + 1)?,
            Lane::from_index(lanes[usize::from(id - 1)])?,
        );
    }
    let keyboard = menu.caption(menu.directory(0x8b871c)?, 0)?;
    ensure!(
        keyboard.chars().count() == 90 && !keyboard.chars().any(char::is_control),
        "unsupported strategy keyboard"
    );
    let [a, b, c, _, _, delete, confirm, cancel, mut initial]: [String; 9] =
        menu.strings(0x8b8734, 9)?.try_into().unwrap();
    // French puts Delete in the Cancel slot and leaves symbols in the other two.
    let (delete, confirm, cancel) = if source.language == Language::French {
        (cancel, "Confirmer".into(), "Annuler".into())
    } else {
        (delete, confirm, cancel)
    };
    let labels = menu.strings(0x8b874c, 5)?;
    // The Western port leaves the restore caption blank.
    if initial.is_empty() {
        initial = labels[3].clone();
    }
    let mut cells = keyboard.chars();
    let rows = std::array::from_fn(|_| cells.by_ref().take(10).collect());
    let document = Document {
        groups: choices(&menu, &lanes)?,
        presets: presets(&menu)?,
        default_position: Lane::Middle,
        default_positions,
        keyboard: serde_json::to_value(Keyboard {
            rows,
            actions: Actions {
                move_right: "→".into(),
                move_left: "←".into(),
                delete,
                confirm,
                cancel,
                initial,
            },
            mode_labels: [a, b, c],
        })?,
        labels: serde_json::json!({
            "title": labels[0], "rename": labels[2],
            "default": labels[3], "orders": labels[4],
        }),
    };
    output::json(&library.join(strategy::PATH), &document)
}

// Both native previews build these selector/lane arrays with x86 immediates.
fn formation(image: &pe::Image, address: u32) -> Result<([u8; 9], [u8; 6])> {
    let b = image.slice(address, 36)?;
    ensure!(
        b[..4] == [0xc7, 0x44, 0x24, 0x58]
            && b[8..12] == [0xc7, 0x44, 0x24, 0x5c]
            && b[16..20] == [0xc6, 0x44, 0x24, 0x60]
            && b[21..25] == [0xc7, 0x44, 0x24, 0x48]
            && b[29..34] == [0x66, 0xc7, 0x44, 0x24, 0x4c],
        "unsupported strategy formation initializer"
    );
    Ok((
        [&b[4..8], &b[12..16], &b[20..21]]
            .concat()
            .try_into()
            .unwrap(),
        [&b[25..29], &b[34..36]].concat().try_into().unwrap(),
    ))
}

fn names(group: Group) -> &'static [&'static str] {
    match group {
        Group::Action => &[
            "attack-freely",
            "attack-close",
            "attack-far",
            "attack-same",
            "scatter",
            "aim-high",
            "block-magic",
            "reduce",
            "protect-friend",
        ],
        Group::SkillMagic => &[
            "use-skills-freely",
            "at-once",
            "keep-reserve",
            "retain",
            "save",
            "do-not-use",
            "moderation",
            "heal",
            "support",
        ],
        Group::Position => &[
            "move-freely",
            "frontlines",
            "don-t-pursue",
            "hold-position",
            "l-range-skills",
            "l-range-magic",
            "skills-magic",
        ],
    }
}

fn choices(menu: &Menu<'_>, lanes: &[u8; 6]) -> Result<BTreeMap<Group, Choices>> {
    let descriptions = menu.directory(0x8b877c)?;
    let group_labels = menu.directory(0x8b8704)?;
    let bindings = characters::native_bindings()?;
    let mut groups = BTreeMap::new();
    for group in Group::ALL {
        let index = group.index() as u32;
        let address = menu.word(0x74ef44 + index * 4)?;
        let count = menu.word(0x74ee04 + index * 4)? as usize;
        ensure!(
            count == names(group).len(),
            "unexpected strategy choice count"
        );
        let mut options = Vec::with_capacity(count);
        for (id, row) in menu
            .image
            .slice(address, count * 16)?
            .as_chunks::<16>()
            .0
            .iter()
            .enumerate()
        {
            let caption = |offset| menu.caption(descriptions, pe::word(row, offset)?);
            let mask = u16::from(row[12]);
            // The source shares Zelos's availability bit with Kratos.
            let mask = mask | ((mask & 0x20) << 3);
            ensure!(mask > 0 && mask < 512, "invalid strategy character mask");
            let description = [caption(4)?, caption(8)?]
                .into_iter()
                .filter(|line| !line.is_empty())
                .collect();
            options.push(Choice {
                name: names(group)[id].into(),
                text: serde_json::to_value(Caption {
                    name: caption(0)?,
                    description,
                })?,
                characters: Characters::from_mask(mask, &bindings)?,
                lane: if group == Group::Position && id > 0 {
                    Some(Lane::from_index(lanes[id - 1])?)
                } else {
                    None
                },
            });
        }
        groups.insert(
            group,
            Choices {
                name: menu.caption(group_labels, index)?.into(),
                options,
            },
        );
    }
    Ok(groups)
}

fn presets(menu: &Menu<'_>) -> Result<Vec<Preset>> {
    let labels = menu.directory(0x8d8484)?;
    let choice = |group, id: u8| {
        names(group)
            .get(usize::from(id))
            .with_context(|| format!("unknown {group:?} strategy choice {id}"))
            .map(|&name| name.to_owned())
    };
    let mut presets = Vec::new();
    for (id, record) in menu
        .image
        .slice(0x8debe8, 3 * 60)?
        .as_chunks::<60>()
        .0
        .iter()
        .enumerate()
    {
        // Nine triples follow the original 32-byte name. Use the most
        // common triple as default, keeping the first in case of ties.
        let members = record[32..59].as_chunks::<3>().0;
        let default = members
            .iter()
            .rev()
            .max_by_key(|row| members.iter().filter(|other| other == row).count())
            .unwrap();
        let mut characters = BTreeMap::new();
        for (index, row) in members
            .iter()
            .enumerate()
            .filter(|(_, row)| *row != default)
        {
            let changed = |group: Group| {
                let i = group.index();
                (row[i] != default[i])
                    .then(|| choice(group, row[i]))
                    .transpose()
            };
            characters.insert(
                characters::source_key(index as u32 + 1)?,
                Overrides {
                    action: changed(Group::Action)?,
                    skill_magic: changed(Group::SkillMagic)?,
                    position: changed(Group::Position)?,
                },
            );
        }
        presets.push(Preset {
            name: menu.caption(labels, id as u32)?.into(),
            default: Orders {
                action: choice(Group::Action, default[0])?,
                skill_magic: choice(Group::SkillMagic, default[1])?,
                position: choice(Group::Position, default[2])?,
            },
            characters,
        });
    }
    Ok(presets)
}
