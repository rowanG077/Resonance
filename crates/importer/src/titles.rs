//! Native title growth, localized captions and costume/award bindings.
use crate::prelude::*;
use resonance_content::{
    characters::{self, CharacterBound},
    costumes,
    menu_data::EquipmentRequirement,
    titles::{self, Award, Condition, Entry, Slot, Statistic},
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
    requirements!("invalid Steam costume" => (1..=9).contains(&owner), variant < 7);
    if variant >= 5 || (owner, variant) == (9, 4) {
        return Ok(format!("costume-{variant}"));
    }
    Ok(crate::character_models::costume(owner, variant)?
        .name
        .clone())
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
    let rows = image.rows::<16>(0x8dee50, 177)?;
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
    ensure!(half(starts, 0)? == 0, "missing first Steam title");
    for role in PartyCharacterId::ALL {
        let character = role.raw();
        let member = crate::characters::source_key(u32::from(character))?;
        let start = half(starts, usize::from(character - 1) * 2)? as usize;
        let end = if character == 9 {
            177
        } else {
            half(starts, usize::from(character) * 2)? as usize
        };
        ensure!(start < end && end <= 177, "invalid native title range");
        let known: BTreeSet<_> = TitleId::ALL
            .iter()
            .filter(|id| (**id as u16 >> 8) == u16::from(character - 1))
            .filter_map(|id| id.resource_name())
            .collect();
        requirements!("unexpected added title count" => end - start == known.len() + 2);
        let variants = read_rows(0..7, |variant| {
            let key = costume_key(character.into(), variant)?;
            let costume = costumes::Entry {
                character: member.clone(),
                battle: Some(crate::battle_party_mappings::source_key(
                    image, character, variant,
                )?),
                field: Some(crate::character_models::source_key(character, variant)?),
                world: None,
            };
            declare!(costumes, key.clone() => costume,
                "duplicate costume identity for character {character}, selector {variant}");
            Ok((u32::from(variant), key))
        })?;
        let variants = NativeBindings::new(variants)?;
        requirements!("unexpected native costume title positions for character {character}" =>
            selected_costumes.get(&(character, u32::from(insertion(role)))) == Some(&5),
            selected_costumes.get(&(character, (end - start) as u32)) == Some(&6)
        );
        let owner = role.resource_name().context("unnamed party member")?;
        let mut names = BTreeMap::new();
        for (index, row) in rows[start..end].iter().enumerate() {
            let id = index as u32 + 1;
            // English names keep keys stable across translations. Steam inserts
            // outfit titles into the middle of the local selector table.
            let label_index = word(row, 0)?;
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
            let description = caption(localized, word(row, 4)?)?;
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
    library.save(costumes::Entry::BINDINGS, &costume_bindings)?;
    library.save(Entry::BINDINGS, &bindings)?;
    Ok(bindings)
}

fn costumes(image: &PeImage) -> Result<BTreeMap<(u8, u32), u8>> {
    let immediate = |at| -> Result<i16> {
        instruction!(image, at, "unknown costume title immediate"; [0xba] => title: u32);
        Ok(i16::try_from(title)?)
    };
    let final_slots = [
        0x528415, 0x528421, 0x52842a, 0x52843b, 0x52843b, 0x528448, 0x528451, 0x528451, 0x528464,
    ];
    let mut titles = [
        [immediate(0x528366)?; 9],
        [immediate(0x52838f)?; 9],
        [immediate(0x5283bb)?; 9],
        [immediate(0x5283e7)?; 9],
        read_array(|i| immediate(final_slots[i]))?,
    ];
    titles[1][8] = -1;
    titles[2][8] = -1;
    titles[3][8] = immediate(0x52840c)?;
    let mut variants = image.slice(0x5284d5, 4)?.to_vec();
    variants.push(image.byte(0x5284dc)?);
    ensure!(variants == [1, 2, 4, 5, 6], "unknown title costume slots");
    let mut result = BTreeMap::new();
    for (row, variant) in titles.into_iter().zip(variants) {
        for (index, title) in row.into_iter().enumerate() {
            if title < 0 {
                continue;
            }
            requirements!("invalid or repeated title costume binding" =>
                title > 0,
                result
                    .insert((index as u8 + 1, title as u32), variant)
                    .is_none()
            );
        }
    }
    Ok(result)
}

fn call(image: &PeImage, address: u32, target: u32) -> Result<()> {
    native!(bytes = image.slice(address, 5)? =>
        bytes[0] == 0xe8 && address.wrapping_add(5).wrapping_add(word(bytes, 1)?) == target,
        "Steam title award call changed at {address:#x}");
    Ok(())
}

type TitleRows = BTreeMap<(u8, u8), (titles::Key, Entry)>;
const LIVE: i32 = 20;

/// Title arguments pack a zero-based character byte and one-based title byte.
fn title<'a>(
    image: &PeImage,
    address: u32,
    rows: &'a mut TitleRows,
) -> Result<(u8, &'a mut Entry, u32)> {
    let bytes = image.slice(address, 5)?;
    let (packed, size) = match bytes[0] {
        0x6a => (u32::from(bytes[1]), 2),
        0x68 => (word(bytes, 1)?, 5),
        _ => bail!("Steam title argument changed at {address:#x}"),
    };
    requirements!("invalid Steam title argument" =>
        packed >> 8 < 9, (1..32).contains(&(packed & 255))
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
    image: &PeImage,
    rows: &mut TitleRows,
    formations: &NativeBindings<resonance_content::battle_rules::Formation>,
) -> Result<()> {
    use titles::BattleCheck::*;
    let byte = |at| image.byte(at);
    let party = |at: u32| -> Result<titles::BattleCheck> {
        call(image, at, 0x462b20)?;
        let characters = read_table([1, 3, 7, 9], |offset| {
            crate::characters::source_key(byte(at - offset)?.into())
        })?;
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
        // Oblivious encodes both boolean arguments as zero in two bytes.
        let manual = if at == 0x484675 {
            requirements!("Steam poison check changed" => image.slice(at - 2, 2)? == [0x51, 0x51]);
            false
        } else {
            requirements!("Steam title overwrite policy changed at {at:#x}" =>
                image.slice(at - 4, 3)? == [0x6a, u8::from(formation.is_some()), 0x6a]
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
        let condition = Condition::Battle {
            manual,
            at_entry: (10..LIVE).contains(&priority),
            formation,
            check,
        };
        entry.awards.insert(
            name,
            Award {
                order: entry.order,
                condition,
            },
        );
        Ok(())
    };
    let challenges = [0x4843a5, 0x4843c8, 0x4843eb, 0x484411, 0x484434];
    for (index, at) in challenges.into_iter().enumerate() {
        let operand = at - if index == 0 { 0x17 } else { 0x10 };
        let check = match byte(at - 7)? {
            1 => WoodenBladeOnly,
            2 => NoDeath,
            4 => NoEscape,
            8 => NoGel,
            maximum if at == 0x484411 => LevelDifferenceAtMost {
                maximum: maximum as i8,
            },
            _ => bail!("unknown Steam challenge flag at {at:#x}"),
        };
        add(at, index as i32, Some(operand), check)?;
    }
    let minimum = image.narrow(0x45cb89)?;
    add(0x45cba1, 10, None, HardVictories { minimum })?;
    // Five independent party checks, then four alternative compositions
    // converging on one packed title argument.
    for index in 0..5 {
        let at = 0x45cbc9 + index * 0x2b;
        add(at, 11 + index as i32, None, party(at - 0x10)?)?;
    }
    for index in 0..4 {
        add(
            0x45cce5,
            16 + index as i32,
            None,
            party(0x45cc90 + index * 0x17)?,
        )?;
    }
    let minimum = image.narrow(0x408b1c)?;
    add(0x408b26, LIVE, None, Theft { minimum })?;
    // The use count includes the first start and must exceed the threshold.
    let minimum = u16::from(byte(0x43fd8f)?) + 1;
    add(0x43fd96, LIVE, None, RepeatedTechnique { minimum })?;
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
    let mask = byte(0x4846de)?.rotate_right(1);
    add(0x4846e7, priority, None, SpellElements { mask })?;
    Ok(())
}

fn awards(image: &PeImage, rows: &mut TitleRows) -> Result<()> {
    let grant = |entry: &mut Entry, priority, name, order, condition| {
        entry.battle_priority = Some(priority);
        entry.awards.insert(name, Award { order, condition });
    };
    for order in 0..4 {
        let address = 0x464665 + order * 0x19;
        instruction!(image, address, "Steam combo title condition changed";
            [0x83, 0xbb, 0xb4, 2, 0, 0] => minimum: u8;
            [0x7c, 0x10, 0x6a, 0, 0x6a, 0]);
        let (character, entry, size) = title(image, address + 13, rows)?;
        ensure!(
            image.matches(address + 13 + size, &[0xb2, character])?,
            "Steam combo title recipient changed"
        );
        call(image, address + 15 + size, 0x462920)?;
        let minimum = u16::from(minimum);
        let name = format!("combo-{minimum}");
        grant(
            entry,
            LIVE,
            name,
            order as i32,
            Condition::Combo { minimum },
        );
    }
    let mut address = 0x48475c;
    for order in 0..22 {
        instruction!(image, address, "Steam level title condition changed";
            [0x6a] => recipient: u8, [0xb2] => minimum: u8,
            [] => _: u8, [] => _: u32, [0x83, 0xc4, 4, 0x85, 0xc0, 0x74] => jump: u8);
        call(image, address + 4, 0x484a00)?;
        let (character, entry, size) = title(image, address + 16, rows)?;
        requirements!("Steam level title recipient changed" =>
            character == recipient,
            image.matches(address + 16 + size, &[0x6a, character])?,
            u32::from(jump) == size + 10
        );
        call(image, address + 18 + size, 0x4629f0)?;
        let name = format!("level-{minimum}");
        grant(entry, 60, name, order, Condition::Level { minimum });
        address += size + 26;
    }
    requirements!("Steam level title bounds changed" =>
        address == 0x4849fd, image.matches(address, &[0xc3])?
    );
    let item = |address, opcode| {
        instruction!(image, address, "Steam equipment title item changed"; [opcode] => item: u32);
        crate::items::source_key(u16::try_from(item)?.into())
    };
    call(image, 0x4846f6, 0x461cd0)?; // Select the preferred party leader.
    let (_, entry, size) = title(image, 0x48474d, rows)?;
    call(image, 0x48474d + size + 2, 0x462920)?;
    let order = entry.order;
    let requirement = |slots: Vec<_>, operands: &[(u32, u8)]| -> Result<_> {
        let items = read_rows(operands, |&(address, opcode)| item(address, opcode))?;
        Ok(EquipmentRequirement { slots, items })
    };
    use Slot::*;
    let requirements = vec![
        requirement(vec![Weapon], &[(0x4846fd, 0xb9)])?,
        requirement(vec![Body], &[(0x484708, 0xba)])?,
        requirement(vec![Head], &[(0x484713, 0xb9)])?,
        requirement(vec![Accessory1, Accessory2], &[(0x48471e, 0xba)])?,
        requirement(vec![Arm], &[(0x484735, 0xba), (0x48473f, 0xb9)])?,
    ];
    let condition = Condition::Equipment {
        check_leader: true,
        requirements,
    };
    grant(entry, 52, "equipment".into(), order, condition);
    Ok(())
}
