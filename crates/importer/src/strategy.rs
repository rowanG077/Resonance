//! Native strategy tables directly into gameplay orders and formation choices.
use crate::characters;
use crate::prelude::*;
use resonance_content::{
    items::Characters,
    strategy::{self, Caption, Choice, Document, Lane, Preset, STRATEGY_COUNTS},
};
pub(crate) fn cook(source: &Source, library: &Path) -> Result<()> {
    let menu = source.menu()?;
    let image = menu.image;
    let (default_ids, lanes) = formation(image, 0x52aff5)?;
    requirements!("strategy preview formation rules differ" =>
        (default_ids, lanes) == formation(image, 0x52c3bb)?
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
    native!(keyboard = menu.caption(menu.directory(0x8b871c)?, 0)? =>
        keyboard.chars().count() == 90 && !keyboard.chars().any(char::is_control),
        "unsupported strategy keyboard");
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
    let mut positions = [Lane::Middle; 6];
    for (slot, id) in positions.iter_mut().zip(lanes) {
        *slot = Lane::from_index(id)?;
    }
    let document = Document {
        groups: choices(&menu)?,
        presets: presets(&menu)?,
        positions,
        default_position: Lane::Middle,
        default_positions,
        group_labels: serde_json::to_value(menu.strings(0x8b8704, 3)?)?,
        keyboard: keyboard.into(),
        keys: serde_json::json!([a, b, c, "→", "←", delete, confirm, cancel, initial]),
        labels: serde_json::json!({
            "title": labels[0], "rename": labels[2],
            "default": labels[3], "orders": labels[4],
        }),
    };
    library.save(strategy::PATH, &document)
}

// Both previews store nine selectors followed by six lane values.
fn formation(image: &PeImage, address: u32) -> Result<([u8; 9], [u8; 6])> {
    instruction!(image, address, "unsupported strategy formation initializer";
        [0xc7, 0x44, 0x24, 0x58] => [p1, p2, p3, p4]: [u8; 4],
        [0xc7, 0x44, 0x24, 0x5c] => [p5, p6, p7, p8]: [u8; 4],
        [0xc6, 0x44, 0x24, 0x60] => p9: u8,
        [0xc7, 0x44, 0x24, 0x48] => [l1, l2, l3, l4]: [u8; 4],
        [0x66, 0xc7, 0x44, 0x24, 0x4c] => [l5, l6]: [u8; 2]);
    Ok((
        [p1, p2, p3, p4, p5, p6, p7, p8, p9],
        [l1, l2, l3, l4, l5, l6],
    ))
}

fn choices(menu: &Menu<'_>) -> Result<[Vec<Choice>; 3]> {
    let descriptions = menu.directory(0x8b877c)?;
    let bindings = characters::native_bindings()?;
    let mut groups = std::array::from_fn(|_| Vec::new());
    for (index, options) in groups.iter_mut().enumerate() {
        let expected = STRATEGY_COUNTS[index];
        let index = index as u32;
        native! { reader menu;
            address: u32 @ 0x74ef44 + index * 4;
            count: offset @ 0x74ee04 + index * 4;
            check count == expected, "unexpected strategy choice count";
        }
        for row in menu.image.rows::<16>(address, count)? {
            let caption = |offset| menu.caption(descriptions, word(row, offset)?);
            let mask = u16::from(row[12]);
            // The source shares Zelos's availability bit with Kratos.
            let mask = mask | ((mask & 0x20) << 3);
            ensure!(mask > 0 && mask < 512, "invalid strategy character mask");
            let description = [caption(4)?, caption(8)?]
                .into_iter()
                .filter(|line| !line.is_empty())
                .collect();
            options.push(Choice {
                text: serde_json::to_value(Caption {
                    name: caption(0)?,
                    description,
                })?,
                characters: Characters::from_mask(mask, &bindings)?,
            });
        }
    }
    Ok(groups)
}

fn presets(menu: &Menu<'_>) -> Result<[Preset; 3]> {
    let labels = menu.directory(0x8d8484)?;
    let presets = read_rows(
        menu.image.rows::<60>(0x8debe8, 3)?.iter().enumerate(),
        |(id, record)| {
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
                characters.insert(
                    characters::source_key(index as u32 + 1)?,
                    std::array::from_fn(|i| (row[i] != default[i]).then_some(row[i])),
                );
            }
            Ok(Preset {
                name: menu.caption(labels, id as u32)?.into(),
                default: *default,
                characters,
            })
        },
    )?;
    Ok(presets.try_into().expect("three source presets"))
}
