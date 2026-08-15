//! Native title growth, localized captions and costume/award bindings.
use crate::{pe, source::Source};
use anyhow::{Context, Result, ensure};
use resonance_content::{
    characters::{self, CharacterBound},
    costumes,
    menu_data::EquipmentRequirement,
    resources::NativeBindings,
    titles::{self, Award, Condition, Entry, Slot, Statistic},
};
use resonance_importer::output;
use std::{
    collections::{BTreeMap, BTreeSet},
    path::Path,
};
use symphonia_constants::{PartyCharacterId, TitleId};

pub(crate) type Bindings = BTreeMap<characters::Key, NativeBindings<Entry>>;

/// The first extra outfit precedes the old titles. The second is appended.
pub(crate) fn insertion(character: PartyCharacterId) -> u8 {
    match character {
        PartyCharacterId::Kratos => 6,
        _ => 8,
    }
}

pub(crate) fn costume_name(owner: u8, variant: u8) -> Result<String> {
    ensure!(
        (1..=9).contains(&owner) && variant < 7,
        "invalid Steam costume"
    );
    if variant >= 5 || (owner, variant) == (9, 4) {
        return Ok(format!("costume-{variant}"));
    }
    Ok(
        resonance_importer::character_models::costume(owner, variant)?
            .name
            .clone(),
    )
}

pub(crate) fn costume_key(character: u32, variant: u8) -> Result<costumes::Key> {
    let id = PartyCharacterId::try_from(character)?;
    let owner = id.resource_name().context("unnamed party member")?;
    let name = costume_name(id.raw(), variant)?;
    costumes::Key::new(format!("costumes/{owner}/{name}"))
}

pub(crate) fn cook(source: &Source, library: &Path) -> Result<Bindings> {
    let menu = source.menu()?;
    let image = menu.image;
    let starts = image.slice(0x8d849c, 9 * 2)?;
    let rows = image.slice(0x8dee50, 177 * 16)?;
    let english = menu.word(0x8b8800 + 4)?;
    let localized = menu.directory(0x8b8800)?;
    let caption = |directory, index| -> Result<Option<String>> {
        let id = menu.word(directory + index * 4)?;
        if id == 0 {
            return Ok(None);
        }
        Ok(Some(menu.bank.menu(id, encoding_rs::WINDOWS_1252)?))
    };
    let mut selected_costumes = costumes(image)?;
    let mut costume_bindings = BTreeMap::new();
    let mut costumes = BTreeMap::new();
    let mut bindings = BTreeMap::new();
    let mut entries = TitleRows::new();
    let mut keys = BTreeSet::new();
    ensure!(pe::half(starts, 0)? == 0, "missing first Steam title");
    for role in PartyCharacterId::ALL {
        let character = role.raw();
        let member = crate::characters::source_key(u32::from(character))?;
        let start = pe::half(starts, usize::from(character - 1) * 2)? as usize;
        let end = if character == 9 {
            177
        } else {
            pe::half(starts, usize::from(character) * 2)? as usize
        };
        ensure!(start < end && end <= 177, "invalid native title range");
        let known: BTreeSet<_> = TitleId::ALL
            .iter()
            .filter(|id| (**id as u16 >> 8) == u16::from(character - 1))
            .filter_map(|id| id.resource_name())
            .collect();
        ensure!(
            end - start == known.len() + 2,
            "unexpected added title count"
        );
        let mut variants = Vec::new();
        for variant in 0..7 {
            let key = costume_key(character.into(), variant)?;
            let costume = costumes::Entry {
                character: member.clone(),
                battle: Some(crate::battle_party_mappings::source_key(
                    image, character, variant,
                )?),
                field: Some(crate::character_models::source_key(character, variant)?),
                world: None,
            };
            ensure!(
                costumes.insert(key.clone(), costume).is_none(),
                "duplicate costume identity for character {character}, selector {variant}"
            );
            variants.push((u32::from(variant), key));
        }
        let variants = NativeBindings::new(variants)?;
        ensure!(
            selected_costumes.get(&(character, u32::from(insertion(role)))) == Some(&5)
                && selected_costumes.get(&(character, (end - start) as u32)) == Some(&6),
            "unexpected native costume title positions for character {character}"
        );
        let owner = role.resource_name().context("unnamed party member")?;
        let mut names = BTreeMap::new();
        for (index, row) in rows[start * 16..end * 16].chunks_exact(16).enumerate() {
            let id = index as u32 + 1;
            // English names keep keys stable across translations. Steam inserts
            // outfit titles into the middle of the local selector table.
            let label_index = pe::word(row, 0)?;
            let name = match caption(english, label_index)? {
                Some(label) => {
                    let slug = label
                        .split(|c: char| !c.is_ascii_alphanumeric())
                        .filter(|s| !s.is_empty())
                        .collect::<Vec<_>>()
                        .join("-")
                        .to_ascii_lowercase();
                    // The shared catalogue disambiguates the two Magic Swordsman titles.
                    let qualified = format!("{owner}-{slug}");
                    if known.contains(qualified.as_str()) {
                        qualified
                    } else if slug.is_empty() {
                        format!("title-{id}")
                    } else {
                        slug
                    }
                }
                None => format!("unused-{owner}-{id}"),
            };
            let key = titles::Key::new(format!("titles/{owner}/{name}"))?;
            ensure!(keys.insert(key.clone()), "duplicate Steam title {key}");
            let costume = selected_costumes
                .remove(&(character, id))
                .map(|variant| variants.target(variant.into()).cloned())
                .transpose()?;
            let growth = Statistic::ALL
                .into_iter()
                .zip(&row[8..15])
                .filter(|(_, amount)| **amount != 0)
                .map(|(stat, &amount)| (stat, f64::from(amount) / stat.scale()))
                .collect();
            let label = caption(localized, label_index)?;
            let description = caption(localized, pe::word(row, 4)?)?;
            let text = label
                .map(|name| {
                    serde_json::json!({
                        "name": name,
                        "description": description.unwrap_or_default(),
                    })
                })
                .unwrap_or_default();
            let entry = Entry {
                character: member.clone(),
                order: id as i32,
                battle_priority: None,
                growth,
                costume,
                text,
                awards: BTreeMap::new(),
            };
            names.insert(id, key.clone());
            entries.insert((character, id as u8), (key, entry));
        }
        costume_bindings.insert(member.clone(), variants);
        bindings.insert(member, NativeBindings::new(names)?);
    }
    ensure!(
        selected_costumes.is_empty(),
        "unknown costume title selector"
    );
    let formations = crate::formations::source_bindings(source)?;
    battle_awards(image, &mut entries, &formations)?;
    awards(image, &mut entries)?;
    output::family(library, costumes)?;
    output::family(library, entries.into_values())?;
    output::json(&library.join(costumes::Entry::BINDINGS), &costume_bindings)?;
    output::json(&library.join(Entry::BINDINGS), &bindings)?;
    Ok(bindings)
}

fn costumes(image: &pe::Image) -> Result<BTreeMap<(u8, u32), u8>> {
    let immediate = |at| -> Result<i16> {
        let bytes = image.slice(at, 5)?;
        ensure!(bytes[0] == 0xba, "unknown costume title immediate");
        Ok(i16::try_from(pe::word(bytes, 1)?)?)
    };
    let mut titles = [
        [immediate(0x528366)?; 9],
        [immediate(0x52838f)?; 9],
        [immediate(0x5283bb)?; 9],
        [immediate(0x5283e7)?; 9],
        [0; 9],
    ];
    titles[1][8] = -1;
    titles[2][8] = -1;
    titles[3][8] = immediate(0x52840c)?;
    for (i, address) in [
        0x528415, 0x528421, 0x52842a, 0x52843b, 0x52843b, 0x528448, 0x528451, 0x528451, 0x528464,
    ]
    .into_iter()
    .enumerate()
    {
        titles[4][i] = immediate(address)?;
    }
    let mut variants = image.slice(0x5284d5, 4)?.to_vec();
    variants.push(image.slice(0x5284dc, 1)?[0]);
    ensure!(variants == [1, 2, 4, 5, 6], "unknown title costume slots");
    let mut result = BTreeMap::new();
    for (row, variant) in titles.into_iter().zip(variants) {
        for (index, title) in row.into_iter().enumerate() {
            if title < 0 {
                continue;
            }
            ensure!(
                title > 0
                    && result
                        .insert((index as u8 + 1, title as u32), variant)
                        .is_none(),
                "invalid or repeated title costume binding"
            );
        }
    }
    Ok(result)
}

fn call(image: &pe::Image, address: u32, target: u32) -> Result<()> {
    let bytes = image.slice(address, 5)?;
    ensure!(
        bytes[0] == 0xe8 && address.wrapping_add(5).wrapping_add(pe::word(bytes, 1)?) == target,
        "Steam title award call changed at {address:#x}"
    );
    Ok(())
}

type TitleRows = BTreeMap<(u8, u8), (titles::Key, Entry)>;
const LIVE: i32 = 20;

/// Title arguments pack a zero-based character byte and one-based title byte.
fn title<'a>(
    image: &pe::Image,
    address: u32,
    rows: &'a mut TitleRows,
) -> Result<(u8, &'a mut Entry, u32)> {
    let bytes = image.slice(address, 5)?;
    let (packed, size) = match bytes[0] {
        0x6a => (u32::from(bytes[1]), 2),
        0x68 => (pe::word(bytes, 1)?, 5),
        _ => anyhow::bail!("Steam title argument changed at {address:#x}"),
    };
    ensure!(
        packed >> 8 < 9 && (1..32).contains(&(packed & 255)),
        "invalid Steam title argument"
    );
    let character = (packed >> 8) as u8 + 1;
    let (_, entry) = rows
        .get_mut(&(character, packed as u8))
        .context("unknown battle title selector")?;
    Ok((character, entry, size))
}

/// Steam keeps one pending award per party slot. Five encounter checks can
/// replace it. Otherwise entry checks precede live events, then results and levels.
fn battle_awards(
    image: &pe::Image,
    rows: &mut TitleRows,
    formations: &NativeBindings<resonance_content::battle_rules::Formation>,
) -> Result<()> {
    use titles::BattleCheck::*;
    let byte = |at| image.byte(at);
    let count = |at| -> Result<u16> { Ok(pe::word(image.slice(at, 4)?, 0)?.try_into()?) };
    let party = |at: u32| -> Result<titles::BattleCheck> {
        call(image, at, 0x462b20)?;
        let characters = [1, 3, 7, 9]
            .into_iter()
            .map(|offset| crate::characters::source_key(byte(at - offset)?.into()))
            .collect::<Result<_>>()?;
        Ok(PartyComposition {
            characters,
            minimum: byte(at - 5)?,
        })
    };
    let chain = NormalChain {
        minimum: byte(0x43fe08)?,
    };
    // These are the packed title arguments. The threshold normally precedes
    // the conditional jump and two boolean arguments by seven bytes. Several
    // result counters share bytes and compare just the upper nibble.
    let mut add = |at: u32, priority: i32, formation: Option<u32>, check| -> Result<()> {
        let (_, entry, size) = title(image, at, rows)?;
        call(
            image,
            at + size + if at == 0x43fe44 { 0 } else { 2 },
            0x462920,
        )?;
        // Oblivious pushes the cleared ECX twice instead of two immediates.
        let manual = if at == 0x484675 {
            ensure!(
                image.slice(at - 2, 2)? == [0x51, 0x51],
                "Steam poison check changed"
            );
            false
        } else {
            ensure!(
                image.slice(at - 4, 3)? == [0x6a, u8::from(formation.is_some()), 0x6a],
                "Steam title overwrite policy changed at {at:#x}"
            );
            byte(at - 1)? != 0
        };
        let formation = formation
            .map(|operand| formations.target(byte(operand)?.into()).cloned())
            .transpose()?;
        entry.battle_priority.get_or_insert(priority);
        let name = if entry.awards.is_empty() {
            "battle".to_owned()
        } else {
            format!("battle-{}", entry.awards.len() + 1)
        };
        entry.awards.insert(
            name,
            Award {
                order: entry.order,
                condition: Condition::Battle {
                    manual,
                    at_entry: (10..LIVE).contains(&priority),
                    formation,
                    check,
                },
            },
        );
        Ok(())
    };
    for (index, (at, operand)) in [
        (0x4843a5, 0x48438e),
        (0x4843c8, 0x4843b8),
        (0x4843eb, 0x4843db),
        (0x484411, 0x484401),
        (0x484434, 0x484424),
    ]
    .into_iter()
    .enumerate()
    {
        let check = match byte(at - 7)? {
            1 => WoodenBladeOnly,
            2 => NoDeath,
            4 => NoEscape,
            8 => NoGel,
            maximum if at == 0x484411 => LevelDifferenceAtMost {
                maximum: maximum as i8,
            },
            _ => anyhow::bail!("unknown Steam challenge flag at {at:#x}"),
        };
        add(at, index as i32, Some(operand), check)?;
    }
    add(
        0x45cba1,
        10,
        None,
        HardVictories {
            minimum: count(0x45cb89)?,
        },
    )?;
    for (index, (at, comparison)) in [
        (0x45cbc9, 0x45cbb9),
        (0x45cbf4, 0x45cbe4),
        (0x45cc1f, 0x45cc0f),
        (0x45cc4a, 0x45cc3a),
        (0x45cc75, 0x45cc65),
        (0x45cce5, 0x45cc90),
        (0x45cce5, 0x45cca7),
        (0x45cce5, 0x45ccbe),
        (0x45cce5, 0x45ccd5),
    ]
    .into_iter()
    .enumerate()
    {
        add(at, 11 + index as i32, None, party(comparison)?)?;
    }
    add(
        0x408b26,
        LIVE,
        None,
        Theft {
            minimum: count(0x408b1c)?,
        },
    )?;
    // The test is strictly greater than the immediate, including the first start.
    add(
        0x43fd96,
        LIVE,
        None,
        RepeatedTechnique {
            minimum: u16::from(byte(0x43fd8f)?) + 1,
        },
    )?;
    for at in [0x43fe26, 0x43fe44, 0x43fe61] {
        add(at, LIVE, None, chain.clone())?;
    }
    add(0x44bc7f, LIVE, None, SoleCommand)?;
    let mut priority = 30;
    let mut result = |at, make: &dyn Fn(u8) -> titles::BattleCheck| -> Result<()> {
        add(at, priority, None, make(byte(at - 7)?))?;
        priority += 1;
        Ok(())
    };
    result(0x484453, &|n| Assists { minimum: n >> 4 })?;
    result(0x484471, &|n| Deaths { minimum: n >> 4 })?;
    let minimum_party = byte(0x484486)?;
    result(0x484498, &|n| Survivor {
        minimum_party,
        maximum_alive: n,
    })?;
    result(0x4844b9, &|minimum| Items { minimum })?;
    result(0x4844d8, &|minimum| Potions { minimum })?;
    result(0x4844f9, &|n| Knockdowns { minimum: n >> 4 })?;
    result(0x484515, &|n| LevelDifferenceAtLeast { minimum: n as i8 })?;
    result(0x484536, &|minimum| WeaponChanges { minimum })?;
    result(0x484552, &|minimum| NullifiedContacts { minimum })?;
    result(0x484571, &|n| GuardBreaks { minimum: n >> 4 })?;
    result(0x48458d, &|minimum| HuntingStreak { minimum })?;
    result(0x4845ae, &|minimum| StrategyOrders { minimum })?;
    result(0x4845ca, &|minimum| Voices { minimum })?;
    result(0x4845eb, &|minimum| UnisonStarts { minimum })?;
    result(0x484607, &|_| NoDamageOutsideUnison)?;
    result(0x484626, &|n| EscapeCancellations { minimum: n >> 4 })?;
    result(0x484642, &|minimum| LedEscapes { minimum })?;
    result(0x484675, &|_| PoisonedAtEntryAndVictory)?;
    result(0x484691, &|_| NoArte)?;
    result(0x4846ad, &|_| NoRunning)?;
    result(0x4846c9, &|_| NoAttackOrHit)?;
    // The engine numbers the spell elements from bit zero.
    add(
        0x4846e7,
        priority,
        None,
        SpellElements {
            mask: byte(0x4846de)?.rotate_right(1),
        },
    )?;
    Ok(())
}

fn awards(image: &pe::Image, rows: &mut TitleRows) -> Result<()> {
    for (order, address) in [0x464665, 0x46467e, 0x464697, 0x4646b0]
        .into_iter()
        .enumerate()
    {
        let bytes = image.slice(address, 13)?;
        ensure!(
            bytes[..6] == [0x83, 0xbb, 0xb4, 2, 0, 0]
                && bytes[7..] == [0x7c, 0x10, 0x6a, 0, 0x6a, 0],
            "Steam combo title condition changed"
        );
        let (character, entry, size) = title(image, address + 13, rows)?;
        ensure!(
            image.slice(address + 13 + size, 2)? == [0xb2, character],
            "Steam combo title recipient changed"
        );
        call(image, address + 15 + size, 0x462920)?;
        let minimum = u16::from(bytes[6]);
        entry.battle_priority = Some(LIVE);
        entry.awards.insert(
            format!("combo-{minimum}"),
            Award {
                order: order as i32,
                condition: Condition::Combo { minimum },
            },
        );
    }
    let mut address = 0x48475c;
    for order in 0..22 {
        let bytes = image.slice(address, 16)?;
        ensure!(
            bytes[0] == 0x6a
                && bytes[2] == 0xb2
                && bytes[9..15] == [0x83, 0xc4, 4, 0x85, 0xc0, 0x74],
            "Steam level title condition changed"
        );
        call(image, address + 4, 0x484a00)?;
        let (character, entry, size) = title(image, address + 16, rows)?;
        ensure!(
            character == bytes[1]
                && image.slice(address + 16 + size, 2)? == [0x6a, character]
                && u32::from(bytes[15]) == size + 10,
            "Steam level title recipient changed"
        );
        call(image, address + 18 + size, 0x4629f0)?;
        let minimum = bytes[3];
        entry.battle_priority = Some(60);
        entry.awards.insert(
            format!("level-{minimum}"),
            Award {
                order,
                condition: Condition::Level { minimum },
            },
        );
        address += size + 26;
    }
    ensure!(
        address == 0x4849fd && image.slice(address, 1)? == [0xc3],
        "Steam level title bounds changed"
    );
    let item = |address, opcode| {
        let bytes = image.slice(address, 5)?;
        ensure!(bytes[0] == opcode, "Steam equipment title item changed");
        crate::items::source_key(u16::try_from(pe::word(bytes, 1)?)?.into())
    };
    call(image, 0x4846f6, 0x461cd0)?; // Select the preferred party leader.
    let (_, entry, size) = title(image, 0x48474d, rows)?;
    call(image, 0x48474d + size + 2, 0x462920)?;
    entry.battle_priority = Some(52);
    let requirements = vec![
        EquipmentRequirement {
            slots: vec![Slot::Weapon],
            items: vec![item(0x4846fd, 0xb9)?],
        },
        EquipmentRequirement {
            slots: vec![Slot::Body],
            items: vec![item(0x484708, 0xba)?],
        },
        EquipmentRequirement {
            slots: vec![Slot::Head],
            items: vec![item(0x484713, 0xb9)?],
        },
        EquipmentRequirement {
            slots: vec![Slot::Accessory1, Slot::Accessory2],
            items: vec![item(0x48471e, 0xba)?],
        },
        EquipmentRequirement {
            slots: vec![Slot::Arm],
            items: vec![item(0x484735, 0xba)?, item(0x48473f, 0xb9)?],
        },
    ];
    entry.awards.insert(
        "equipment".into(),
        Award {
            order: entry.order,
            condition: Condition::Equipment {
                check_leader: true,
                requirements,
            },
        },
    );
    Ok(())
}
