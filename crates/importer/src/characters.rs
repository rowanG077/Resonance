//! Decode the Steam party tables and localized names into character resources.
use crate::{authoring, output};
use crate::{
    ex_skills::NativeSkills,
    pe::{half, word},
    techniques,
    text::Menu,
    titles,
};
use anyhow::{Context, Result, ensure};
use resonance_content::{
    characters::{self, Direction, Entry, Gain, Gem, Growth, GrowthTable, Initial},
    overworld::PartyCharacter,
    resources::NativeBindings,
    titles::{Slot, Statistic},
};
use std::collections::BTreeMap;
use std::path::Path;
use symphonia_constants::CharacterId;

const CHARACTERS: u32 = 0x8cf128;
const STRIDE: usize = 280;
const EXPERIENCE: u32 = 0x8dffc8;
const GROWTH: u32 = 0x8e03b8;

pub(crate) fn cook(
    library: &Path,
    menu: &Menu<'_>,
    ex: &NativeSkills,
    learning: techniques::Learning,
    titles: &titles::Bindings,
) -> Result<()> {
    let image = menu.image;
    let names = menu.directory(0x8cf10c)?;
    let formats = menu.directory(0x8b87a0)?;
    let growth_rows = image.slice(GROWTH, 9 * 14)?;
    ensure!(
        growth_rows[5 * 14..6 * 14] == growth_rows[8 * 14..],
        "magic swordsmen have different growth"
    );
    let rows = image.slice(CHARACTERS, 11 * STRIDE)?;
    let mut characters = BTreeMap::new();
    for (index, record) in techniques::learning_lists(image)?.enumerate() {
        let (member, allowed) = record?;
        let key = source_key(member.into())?;
        let owner = member.resource_name().context("missing character name")?;
        let row = &rows[index * STRIDE..(index + 1) * STRIDE];
        let title = titles
            .get(&key)
            .context("missing Steam title bindings")?
            .target(1)?;
        let skills = ex
            .get(&member)
            .context("missing native compound bindings")?;
        let format = menu.caption(formats, index as u32)?.replace("%s", "{name}");
        characters.insert(
            key,
            Entry {
                name: menu.caption(names, index as u32)?,
                battle: Some(resonance_content::battle_rules::ProfileKey::new(format!(
                    "battle/profiles/{owner}"
                ))?),
                world: Some(resonance_content::overworld::document::ModelKey::new(
                    format!("world/models/actors/{owner}"),
                )?),
                full_name: format.into(),
                initial: Some(initial(row, allowed, member, skills, title.clone())?),
                growth: Some(Growth::Inline(growth(&growth_rows[index * 14..][..14]))),
                native_role: Some(member),
                native_actor_slot: Some(member.into()),
                title_carry_reset_costume: (member == PartyCharacter::Presea)
                    .then(|| titles::costume_key(member.into(), 3))
                    .transpose()?,
                ex: Some(skills.clone()),
            },
        );
    }
    characters.insert(
        source_key(CharacterId::Noishe.into())?,
        Entry {
            name: image.text(0x87094c)?.to_owned(),
            battle: None,
            world: None,
            full_name: serde_json::Value::Null,
            initial: None,
            growth: None,
            native_role: None,
            native_actor_slot: None,
            title_carry_reset_costume: None,
            ex: None,
        },
    );
    let bindings = authoring::native_bindings::<Entry, CharacterId>()?;
    ensure!(
        characters.len() == bindings.iter().count(),
        "missing character names"
    );
    for (id, character) in &characters {
        ensure!(
            !character.name.is_empty() && !character.name.chars().any(char::is_control),
            "invalid character name {id}"
        );
    }
    let mut experience = vec![0];
    for row in image
        .slice(EXPERIENCE, 252 * 4)?
        .as_chunks::<4>()
        .0
        .iter()
        .skip(1)
    {
        experience.push(word(row, 0)?);
    }
    let fields: NativeBindings<resonance_content::field::document::Definition> =
        authoring::read_json(library, resonance_content::library::FIELDS)?;
    // Both starts run the setup script. The clear-data story flag selects the Grade Shop.
    let setup = fields.target(symphonia_constants::FieldId::NewGameSettings.into())?;
    let initial = resonance_content::session::NewGameDefaults {
        start_field: setup.clone(),
        start_position: [-719., -371., 0.],
        start_heading: 0.,
        start_idle: Some(crate::character_models::source_start_idle()?),
        new_game_plus_field: setup.clone(),
        members: (1..=9).map(source_key).collect::<Result<_>>()?,
        formation: vec![source_key(1)?],
        leader: source_key(1)?,
        chef: source_key(1)?,
        items: Default::default(),
        gald: 0,
        recipes: [authoring::source_key(
            symphonia_constants::RecipeId::Sandwich,
        )?]
        .into(),
    };
    let rules = resonance_content::session::PartyRules {
        experience,
        initial,
        group_item_gate: Some(source_key(1)?),
    };
    let mut lessons = Vec::new();
    for (owner, artes) in learning {
        let learning: characters::Learning = output::ordered(artes)?;
        lessons.push((
            resonance_content::resources::Key::new(owner.as_str())?,
            learning,
        ));
    }
    output::family(library, characters)?;
    output::family(library, lessons)?;
    output::json(&library.join("bindings/characters.jsonc"), &bindings)?;
    output::json(
        &library.join(resonance_content::session::PARTY_RULES),
        &rules,
    )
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
    allowed: &[u8],
    character: PartyCharacter,
    skills: &resonance_content::ex_skills::Character,
    title: resonance_content::titles::Key,
) -> Result<Initial> {
    let base = [0x26, 0x28, 0x2a, 0x2c, 0x34, 0x32, 0x30];
    let mut stats = BTreeMap::new();
    for (stat, offset) in Statistic::ALL.into_iter().zip(base) {
        let value = half(row, offset)?;
        if value != 0 {
            stats.insert(stat, f64::from(value) / stat.scale());
        }
    }
    // Native order: weapon, body, head, shield, accessory 1, accessory 2.
    let mut equipment = BTreeMap::new();
    for (slot, index) in Slot::ALL.into_iter().zip([0, 1, 2, 4, 5, 3]) {
        let id = half(row, 0x4a + index * 2)?;
        if id != 0 {
            equipment.insert(slot, crate::items::source_key(u32::from(id))?);
        }
    }
    let learned = u64::from_le_bytes(row[0x70..0x78].try_into()?);
    let learned_techniques = allowed
        .iter()
        .copied()
        .enumerate()
        .filter(|(slot, _)| learned & (1 << slot) != 0)
        .map(|(_, id)| techniques::source_key(u32::from(id)))
        .collect::<Result<Vec<_>>>()?;
    let mut shortcuts = BTreeMap::new();
    for (index, direction) in Direction::ALL.into_iter().enumerate() {
        let id = half(row, 0xd8 + index * 2)?;
        if id != 0 {
            shortcuts.insert(direction, techniques::source_key(u32::from(id))?);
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
    let compound_names = |at| -> Result<Vec<_>> {
        let bits = word(row, at)?;
        Ok(skills
            .compounds
            .iter()
            .enumerate()
            .filter(|(index, _)| bits & (1 << index) != 0)
            .map(|(_, key)| key.clone())
            .collect())
    };
    Ok(Initial {
        costume: titles::costume_key(character as u32, 0)?,
        titles: std::collections::BTreeSet::from([title.clone()]),
        title,
        stats,
        equipment,
        level: row[0x10],
        luck: (half(row, 0x2e)? / 10).min(255) as u8,
        experience: word(row, 0x18)?,
        affinity: word(row, 0x58)? as i32,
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

pub fn native_bindings() -> Result<NativeBindings<Entry>> {
    crate::authoring::native_bindings::<Entry, symphonia_constants::PartyCharacterId>()
}

pub fn source_key(id: u32) -> Result<characters::Key> {
    crate::authoring::source_key(CharacterId::try_from(u8::try_from(id)?)?)
}
