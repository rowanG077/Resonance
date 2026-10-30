//! Native party defaults directly into named characters and shared growth.
use crate::{dol, ex_skills, output, text};
use anyhow::{Context, Result, ensure};
use resonance_content::{
    characters::{self, Direction, Entry, Gain, Gem, Growth, GrowthTable, Initial},
    overworld::PartyCharacter,
    titles::{Slot, Statistic},
};
use std::{collections::BTreeMap, fs};
use symphonia_constants::CharacterId;

pub(crate) fn native_bindings()
-> Result<resonance_content::resources::NativeBindings<characters::Entry>> {
    crate::authoring::native_bindings::<Entry, symphonia_constants::PartyCharacterId>()
}

const CHARACTERS: u32 = 0x801f9fc8;
pub(crate) fn source_key(id: u32) -> Result<characters::Key> {
    crate::authoring::source_key(CharacterId::try_from(u8::try_from(id)?)?)
}
const STRIDE: usize = 280;
const EXPERIENCE: u32 = 0x80202958;
const GROWTH: u32 = 0x80202d48;

pub fn cook(destination: &crate::Destination) -> Result<()> {
    let extracted = destination.extraction()?;
    let exe = fs::read(extracted.join("disc1/sys/main.dol"))?;
    let document = convert(&exe)?;
    let bindings = crate::authoring::native_bindings::<Entry, CharacterId>()?;
    let learning = crate::techniques::convert(&exe)?.learning;
    let fields: resonance_content::resources::NativeBindings<
        resonance_content::field::document::Definition,
    > = crate::authoring::read_json(destination.path(), "bindings/fields.jsonc")?;
    let initial = resonance_content::session::NewGameDefaults {
        start_field: fields.target(5)?.clone(),
        start_position: [-719., -371., 0.],
        start_heading: 0.,
        start_idle: Some(crate::character_models::source_start_idle(extracted)?),
        new_game_plus_field: fields.target(340)?.clone(),
        members: (1..=9).map(source_key).collect::<Result<_>>()?,
        formation: vec![source_key(1)?],
        leader: source_key(1)?,
        chef: source_key(1)?,
        items: Default::default(),
        gald: 0,
        recipes: [crate::authoring::source_key(
            symphonia_constants::RecipeId::Sandwich,
        )?]
        .into(),
    };
    let rules = resonance_content::session::PartyRules {
        experience: document.experience,
        initial,
        group_item_gate: Some(source_key(1)?),
    };
    let mut lessons = Vec::new();
    for (owner, artes) in learning {
        let learning: characters::Learning = artes
            .into_iter()
            .enumerate()
            .map(|(order, arte)| {
                let local = arte.as_str().rsplit('/').next().unwrap().to_owned();
                (
                    local,
                    characters::Learnable {
                        arte,
                        order: order as i32,
                    },
                )
            })
            .collect();
        lessons.push((
            resonance_content::resources::Key::new(owner.as_str())?,
            learning,
        ));
    }
    output::Publication::default()
        .family(document.characters)?
        .family(lessons)?
        .write(
            destination,
            [
                output::json_file("bindings/characters.jsonc", &bindings)?,
                output::json_file(resonance_content::session::PARTY_RULES, &rules)?,
            ],
        )
}

fn signed(row: &[u8], at: usize) -> Result<i16> {
    Ok(dol::u16(row, at)? as i16)
}
fn source_name(row: &[u8]) -> Result<String> {
    let end = row[..13]
        .iter()
        .position(|&byte| byte == 0)
        .context("unterminated character name")?;
    let bytes = &row[..end];
    let (name, _, invalid) = encoding_rs::SHIFT_JIS.decode(bytes);
    ensure!(!invalid, "invalid character name encoding");
    let (encoded, _, invalid) = encoding_rs::SHIFT_JIS.encode(&name);
    ensure!(
        !invalid && encoded.as_ref() == bytes,
        "non-roundtrippable character name"
    );
    Ok(name.into_owned())
}

struct NativeCharacters {
    characters: BTreeMap<characters::Key, Entry>,
    experience: Vec<u32>,
}
fn convert(exe: &[u8]) -> Result<NativeCharacters> {
    ensure!(
        CharacterId::ALL
            .iter()
            .filter(|id| id.resource_name().is_some())
            .count()
            == 10,
        "missing character names"
    );
    let ex = ex_skills::convert(exe)?;
    let rows = dol::slice(exe, CHARACTERS, 11 * STRIDE)?;
    let learning = dol::slice(exe, 0x80202dc8, 11 * 41)?;
    let growth_rows = dol::slice(exe, GROWTH, 9 * 14)?;
    let full_name_formats = dol::slice(exe, 0x80211fb8, 9 * 4)?;
    let mut characters = BTreeMap::new();
    for id in 1..=10usize {
        let key = source_key(id as u32)?;
        let owner = key.as_str().strip_prefix("characters/").unwrap();
        let (name, full_name, initial, growth) = if id == 10 {
            (
                text::string(exe, 0x8035bb80)?,
                serde_json::Value::Null,
                None,
                None,
            )
        } else {
            let index = id - 1;
            let row = &rows[index * STRIDE..(index + 1) * STRIDE];
            let name = source_name(row)?;
            let format =
                text::string(exe, dol::u32(full_name_formats, index * 4)?)?.replace("%s", "{name}");
            let member = PartyCharacter::try_from(id as u8)?;
            let initial = initial(row, &learning[index * 41..(index + 1) * 41], member, &ex)?;
            let growth = growth(&growth_rows[index * 14..(index + 1) * 14]);
            (
                name,
                format.into(),
                Some(initial),
                Some(Growth::Inline(growth)),
            )
        };
        ensure!(
            !name.is_empty() && !name.chars().any(char::is_control),
            "invalid character name {id}"
        );
        characters.insert(
            key.clone(),
            Entry {
                name,
                battle: if id <= 9 {
                    Some(resonance_content::battle_rules::ProfileKey::new(format!(
                        "battle/profiles/{owner}"
                    ))?)
                } else {
                    None
                },
                world: if id <= 9 {
                    Some(resonance_content::overworld::document::ModelKey::new(
                        format!("world/models/actors/{owner}"),
                    )?)
                } else {
                    None
                },
                full_name,
                initial,
                growth,
                native_role: if id <= 9 {
                    Some(PartyCharacter::try_from(id as u8)?)
                } else {
                    None
                },
                native_actor_slot: if id <= 9 { Some(id as i32) } else { None },
                title_carry_reset_costume: if id == usize::from(u8::from(PartyCharacter::Presea)) {
                    Some(crate::titles::costume_key(id as u32, 3)?)
                } else {
                    None
                },
                ex: if id <= 9 {
                    ex.characters
                        .get(&PartyCharacter::try_from(id as u8)?)
                        .cloned()
                } else {
                    None
                },
            },
        );
    }
    let experience = dol::slice(exe, EXPERIENCE, 252 * 4)?
        .chunks_exact(4)
        .enumerate()
        .skip(1)
        .map(|(_, row)| dol::u32(row, 0))
        .collect::<Result<Vec<_>>>()?;
    let mut experience = experience;
    experience.insert(0, 0);
    Ok(NativeCharacters {
        characters,
        experience,
    })
}

fn growth(row: &[u8]) -> GrowthTable {
    Statistic::ALL
        .into_iter()
        .enumerate()
        .filter_map(|(index, stat)| {
            let base = row[index * 2];
            let random = row[index * 2 + 1];
            if base == 0 && random == 0 {
                return None;
            }
            Some((stat, Gain::from_parts(stat, base, random)))
        })
        .collect()
}

fn initial(
    row: &[u8],
    learning: &[u8],
    character: PartyCharacter,
    ex: &ex_skills::NativeSkills,
) -> Result<Initial> {
    let base = [0x26, 0x28, 0x2a, 0x2c, 0x34, 0x32, 0x30];
    let stats = Statistic::ALL
        .into_iter()
        .zip(base)
        .map(|(stat, offset)| Ok((stat, signed(row, offset)? as u16)))
        .collect::<Result<Vec<_>>>()?
        .into_iter()
        .filter(|(_, value)| *value != 0)
        .map(|(stat, value)| (stat, f64::from(value) / stat.scale()))
        .collect();
    // Native order: weapon, body, head, shield, accessory 1, accessory 2.
    let mut equipment = BTreeMap::new();
    for (slot, index) in Slot::ALL.into_iter().zip([0, 1, 2, 4, 5, 3]) {
        let id = signed(row, 0x4a + index * 2)? as u16;
        if id != 0 {
            equipment.insert(slot, crate::items::source_key(u32::from(id))?);
        }
    }
    let allowed = learning
        .get(1..1 + usize::from(learning[0]))
        .context("character learning list exceeds native capacity")?;
    let learned = u64::from_be_bytes(row[0x70..0x78].try_into()?);
    ensure!(
        allowed.len() <= 64,
        "character learning mask exceeds 64 bits"
    );
    let learned_techniques = allowed
        .iter()
        .copied()
        .enumerate()
        .filter_map(|(slot, id)| {
            (learned & (1 << slot) != 0).then(|| Ok(crate::techniques::source_key(u32::from(id))?))
        })
        .collect::<Result<Vec<_>>>()?;
    let mut shortcuts = BTreeMap::new();
    for (index, direction) in Direction::ALL.into_iter().enumerate() {
        let id = signed(row, 0xd8 + index * 2)? as u16;
        if id != 0 {
            shortcuts.insert(direction, crate::techniques::source_key(u32::from(id))?);
        }
    }
    let cooking = row[0xf4..0x10c]
        .iter()
        .copied()
        .enumerate()
        .filter(|(_, mastery)| *mastery != 0)
        .map(|(id, mastery)| Ok((crate::cooking::source_key(id as u32)?, mastery)))
        .collect::<Result<BTreeMap<_, _>>>()?;
    let mut ex_gems = BTreeMap::new();
    for slot in 0..4 {
        let level = row[0xea + slot];
        let skill = row[0xee + slot];
        if level == 0 && skill == 0 {
            continue;
        }
        ex_gems.insert(
            slot as u8 + 1,
            Gem {
                level,
                skill: (skill != 0)
                    .then(|| crate::ex_skills::source_key(u32::from(skill)))
                    .transpose()?,
            },
        );
    }
    let compound = ex.compounds(character)?;
    let compound_names = |at| -> Result<Vec<resonance_content::ex_skills::Key>> {
        let bits = dol::u32(row, at)?;
        (0..24)
            .filter(|&id| bits & (1 << id) != 0)
            .map(|id| Ok(compound.target(id)?.to_owned()))
            .collect()
    };
    Ok(Initial {
        costume: crate::titles::costume_key(character as u32, 0)?,
        title: crate::titles::source_key(character as u32, 1)?,
        titles: std::collections::BTreeSet::from([crate::titles::source_key(character as u32, 1)?]),
        stats,
        equipment,
        level: row[0x10],
        luck: (signed(row, 0x2e)? as u16 / 10).min(255) as u8,
        experience: dol::u32(row, 0x18)?,
        affinity: dol::u32(row, 0x58)? as i32,
        overlimit: row[0x56],
        technique_balance: row[0x10c] as i8,
        techniques: learned_techniques,
        shortcuts,
        cooking,
        ex_gems,
        compound_ex_skills: compound_names(0x110)?,
        recent_compound_ex_skills: compound_names(0x114)?,
    })
}
