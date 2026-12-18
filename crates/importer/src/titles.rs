//! Native title rows, stable names and award rules to one editable document.
use crate::{character_models, dol, output, text};
use anyhow::{Context, Result, ensure};
use resonance_content::characters::CharacterBound;
use resonance_content::{
    overworld::PartyCharacter,
    resources::NativeBindings,
    titles::{self, Award, Condition, Entry, Statistic},
};
use std::{collections::BTreeMap, fs};
use symphonia_constants::TitleId;

pub fn cook(destination: &crate::Destination) -> Result<()> {
    let extracted = destination.extraction()?;
    let exe = fs::read(extracted.join("disc1/sys/main.dol"))?;
    let document = convert(&exe)?;
    let mut costumes = BTreeMap::new();
    let mut costume_bindings = BTreeMap::new();
    for (&owner, variants) in character_models::costumes()? {
        let character = crate::characters::source_key(u32::from(owner))?;
        let mut bindings = Vec::new();
        for &variant in variants.keys() {
            let key = costume_key(u32::from(owner), variant)?;
            bindings.push((u32::from(variant), key.clone()));
            ensure!(
                costumes
                    .insert(
                        key,
                        resonance_content::costumes::Entry {
                            character: character.clone(),
                            battle: Some(crate::battle_party_mappings::source_key(owner, variant)?),
                            field: Some(crate::character_models::source_key(owner, variant)?),
                            world: None,
                        },
                    )
                    .is_none(),
                "duplicate costume identity for character {owner}, selector {variant}"
            );
        }
        costume_bindings.insert(character, NativeBindings::new(bindings)?);
    }
    output::Publication::default()
        .family(costumes)?
        .family(document.titles)?
        .write(
            destination,
            [
                output::json_file(
                    resonance_content::costumes::Entry::BINDINGS,
                    &costume_bindings,
                )?,
                output::json_file(titles::Entry::BINDINGS, &document.bindings)?,
            ],
        )
}

pub(crate) fn source_key(character: u32, title: u32) -> Result<titles::Key> {
    let owner = PartyCharacter::try_from(u8::try_from(character)?)?;
    let title = u8::try_from(title)?;
    let id = TitleId::try_from(((u16::from(owner as u8) - 1) << 8) | u16::from(title))?;
    let name = id.resource_name().context("native title name")?;
    titles::Key::new(format!(
        "titles/{}/{name}",
        crate::characters::source_key(character)?
            .as_str()
            .strip_prefix("characters/")
            .unwrap()
    ))
}
pub(crate) fn costume_key(character: u32, variant: u8) -> Result<resonance_content::costumes::Key> {
    let owner = crate::characters::source_key(character)?;
    resonance_content::costumes::Key::new(format!(
        "costumes/{}/{}",
        owner.as_str().strip_prefix("characters/").unwrap(),
        character_models::costume(character as u8, variant)?.name
    ))
}
struct NativeTitles {
    titles: BTreeMap<titles::Key, Entry>,
    bindings: BTreeMap<resonance_content::characters::Key, NativeBindings<Entry>>,
}
#[derive(serde::Deserialize)]
struct NativeAwards {
    levels: Vec<NativeThreshold>,
    combos: Vec<NativeThreshold>,
    equipment: Vec<NativeEquipment>,
}
#[derive(serde::Deserialize)]
struct NativeThreshold {
    character: u32,
    title: u32,
    minimum: u16,
}
#[derive(serde::Deserialize)]
struct NativeEquipment {
    character: u32,
    title: u32,
    requirements: Vec<NativeRequirement>,
}
#[derive(serde::Deserialize)]
struct NativeRequirement {
    slots: Vec<u8>,
    items: Vec<u32>,
}
fn convert(exe: &[u8]) -> Result<NativeTitles> {
    let awards: NativeAwards = serde_json::from_str(include_str!("title-awards.json"))?;
    let starts = dol::slice(exe, 0x80210920, 9 * 2)?;
    let rows = dol::slice(exe, 0x80210934, 159 * 16)?;
    let ranges = (0..9)
        .map(|index| {
            let start = usize::from(u16::from_be_bytes(
                starts[index * 2..index * 2 + 2].try_into()?,
            ));
            let end = if index == 8 {
                159
            } else {
                usize::from(u16::from_be_bytes(
                    starts[index * 2 + 2..index * 2 + 4].try_into()?,
                ))
            };
            ensure!(
                start < end && end <= 159,
                "invalid title range for character {index}"
            );
            Ok(start..end)
        })
        .collect::<Result<Vec<_>>>()?;
    ensure!(
        ranges[0].start == 0 && ranges.windows(2).all(|pair| pair[0].end == pair[1].start),
        "title ranges do not cover native catalogue"
    );

    let bindings = dol::slice(exe, 0x80199d84, 3 * 9 * 2)?;
    let variants = dol::slice(exe, 0x8035c938, 3)?;
    let mut selected_costumes = BTreeMap::new();
    for (row, &variant) in bindings.as_chunks::<18>().0.iter().zip(variants) {
        ensure!(
            [1, 2, 4].contains(&variant),
            "unknown title costume variant {variant}"
        );
        for (member, bytes) in row.as_chunks::<2>().0.iter().enumerate() {
            let id = i16::from_be_bytes(*bytes);
            if id == -1 {
                continue;
            }
            ensure!(
                (1..32).contains(&id) && (id as usize) <= ranges[member].len(),
                "invalid costume title {id} for character {}",
                member + 1
            );
            let key = costume_key(member as u32 + 1, variant)?;
            ensure!(
                selected_costumes
                    .insert((member, id as usize), key)
                    .is_none(),
                "duplicate costume title {id} for character {}",
                member + 1
            );
        }
    }

    let mut titles = BTreeMap::new();
    let mut title_bindings = BTreeMap::new();
    for (index, range) in ranges.iter().enumerate() {
        let character = crate::characters::source_key(index as u32 + 1)?;
        ensure!(
            TitleId::ALL
                .iter()
                .filter(|id| (**id as usize >> 8) == index)
                .count()
                == range.len(),
            "title names do not cover character {index}"
        );
        let mut selected = Vec::with_capacity(range.len());
        for (offset, source) in rows[range.start * 16..range.end * 16]
            .as_chunks::<16>()
            .0
            .iter()
            .enumerate()
        {
            let id = offset + 1;
            let growth = Statistic::ALL
                .into_iter()
                .zip(&source[8..15])
                .filter(|(_, value)| **value != 0)
                .map(|(stat, &value)| (stat, f64::from(value) / stat.scale()))
                .collect();
            let entry = Entry {
                character: character.clone(),
                order: id as i32,
                growth,
                costume: selected_costumes.get(&(index, id)).cloned(),
                awards: BTreeMap::new(),
                text: serde_json::json!({
                    "name": text::string(exe, dol::u32(source, 0)?)?,
                    "description": text::string(exe, dol::u32(source, 4)?)?,
                }),
            };
            let key = source_key(index as u32 + 1, id as u32)?;
            selected.push((id as u32, key.clone()));
            ensure!(
                titles.insert(key, entry).is_none(),
                "duplicate native title owner"
            );
        }
        title_bindings.insert(character, NativeBindings::new(selected)?);
    }
    for (kind, rows) in [("level", awards.levels), ("combo", awards.combos)] {
        for (order, row) in rows.into_iter().enumerate() {
            let condition = if kind == "level" {
                Condition::Level {
                    minimum: u8::try_from(row.minimum)?,
                }
            } else {
                Condition::Combo {
                    minimum: row.minimum,
                }
            };
            titles
                .get_mut(&source_key(row.character, row.title)?)
                .context("award title")?
                .awards
                .insert(
                    format!("{kind}-{}", row.minimum),
                    Award {
                        order: order as i32,
                        condition,
                    },
                );
        }
    }
    for (order, row) in awards.equipment.into_iter().enumerate() {
        let requirements = row
            .requirements
            .into_iter()
            .map(|r| {
                Ok(resonance_content::menu_data::EquipmentRequirement {
                    slots: r.slots.into_iter().map(|slot| {
                        resonance_content::titles::Slot::ALL.get(usize::from(slot)).copied()
                            .context("native title award equipment slot is outside the six physical slots")
                    }).collect::<Result<_>>()?,
                    items: r
                        .items
                        .into_iter()
                        .map(crate::items::source_key)
                        .collect::<Result<_>>()?,
                })
            })
            .collect::<Result<_>>()?;
        titles
            .get_mut(&source_key(row.character, row.title)?)
            .context("equipment award title")?
            .awards
            .insert(
                "equipment".into(),
                Award {
                    order: order as i32,
                    condition: Condition::Equipment { requirements },
                },
            );
    }
    Ok(NativeTitles {
        titles,
        bindings: title_bindings,
    })
}

#[test]
fn native_titles_keep_local_selectors_within_their_character() -> Result<()> {
    assert_eq!(source_key(1, 1)?.as_str(), "titles/lloyd/swordsman");
    assert_eq!(
        source_key(2, 1)?.as_str(),
        "titles/colette/fledgling-chosen"
    );
    for (owner, local) in [
        (0, 1),
        (10, 1),
        (257, 1),
        (1, 0),
        (1, 29),
        (1, 257),
        (1, u32::MAX),
    ] {
        assert!(source_key(owner, local).is_err(), "{owner}/{local}");
    }
    Ok(())
}
