//! Controlled menu-test inventory, separate from unmodified story fixtures.
use super::*;
use serde_json::{Value, json};
use std::{
    collections::{BTreeMap, BTreeSet},
    num::ParseIntError,
    str::FromStr,
};

const RAM_SIZE: usize = 0x1800000;

/// Original persistent-condition word, shared with the paired observation check.
pub(super) fn conditions(member: &resonance_events::party::Member) -> u32 {
    let ailments = member.ailments;
    (u32::from(ailments.poison.has_mild()) * 0x20)
        | (u32::from(ailments.poison.has_severe()) * 0x40)
        | (u32::from(ailments.paralysis) * 0x80)
        | (u32::from(ailments.petrified) * 0x100)
        | (u32::from(ailments.curse) * 0x200)
        | (u32::from(member.hp == 0) * 0x8000_0000)
}
fn set_conditions(member: &mut resonance_events::party::Member, bits: u32) -> Result<()> {
    use resonance_events::party::{Ailments, Poison};
    ensure!(
        bits & !0x8000_03e0 == 0,
        "unsupported original persistent condition bits"
    );
    member.ailments = Ailments {
        poison: match (bits & 0x20 != 0, bits & 0x40 != 0) {
            (false, false) => Poison::None,
            (true, false) => Poison::Mild,
            (false, true) => Poison::Severe,
            (true, true) => Poison::Both,
        },
        paralysis: bits & 0x80 != 0,
        petrified: bits & 0x100 != 0,
        curse: bits & 0x200 != 0,
    };
    Ok(())
}

#[derive(clap::Args, Default, PartialEq)]
pub(super) struct Changes {
    /// Set saved dialogue volume in both copies; the next spoken line applies it.
    #[arg(long, value_parser = clap::value_parser!(u8).range(0..=127))]
    voice_volume: Option<u8>,
    /// Set the saved dialogue/menu frame style in both checkpoint copies.
    #[arg(long, value_parser = clap::value_parser!(u8).range(0..=2))]
    window_style: Option<u8>,
    /// Set the saved dialogue/menu background pattern in both copies.
    #[arg(long, value_parser = clap::value_parser!(u8).range(0..=5))]
    window_background: Option<u8>,
    /// Change live story progress; apply the reported story_origin after native field initialization.
    #[arg(long)]
    story: Option<i32>,
    /// Set the test party order using one-based character IDs, preserving the field leader.
    #[arg(long, num_args = 1..)]
    formation: Vec<u8>,
    /// Mark skits as already viewed in both test copies, preserving notification settings.
    #[arg(long, num_args = 1.., value_parser = clap::value_parser!(u16).range(1..=860))]
    view_skit: Vec<u16>,
    /// Set synopsis history as ID:VALUE:LEVEL:UNIX_SECONDS in both copies.
    #[arg(long, num_args = 1..)]
    record_synopsis: Vec<String>,
    /// Set CHARACTER:HP:TP:CONDITIONS for a test member (zero-based; conditions may be hex).
    #[arg(long, num_args = 1..)]
    member_vitals: Vec<String>,
    /// Learn a technique as CHARACTER:TECHNIQUE (zero-based character, cooked technique ID).
    #[arg(long, num_args = 1..)]
    learn_technique: Vec<String>,
    /// Learn dishes by their zero-based cooked recipe IDs in both checkpoint copies.
    #[arg(long, num_args = 1..)]
    learn_recipe: Vec<u8>,
    #[arg(long, num_args = 1..)]
    grant_item: Vec<u16>,
    /// Set held quantities as ID:COUNT, within the cooked stack limit; zero removes a held item.
    #[arg(long, num_args = 1..)]
    item_count: Vec<String>,
    /// Catalogue every classified item without adding it to inventory.
    #[arg(long)]
    discover_all: bool,
    /// Mark map locations as visited in both copies, without advancing the story.
    #[arg(long, num_args = 1..)]
    visit_location: Vec<u16>,
    /// Reveal these shops' inventories in both copies' map directory.
    #[arg(long, num_args = 1..)]
    visit_shop: Vec<u8>,
    /// Reveal a monster's base record, scan and item/location information in both copies.
    #[arg(long, num_args = 1..)]
    catalogue_monster: Vec<u8>,
    /// Record an encounter without revealing scanned statistics or items.
    #[arg(long, num_args = 1..)]
    encounter_monster: Vec<u8>,
    /// Reveal a repeat-battle variant as ID:VARIANT (requires cooked monster records).
    #[arg(long, num_args = 1..)]
    monster_variant: Vec<String>,
    /// Learn manual topics by their cooked learned_flag IDs in both checkpoint copies.
    #[arg(long, num_args = 1..)]
    learn_manual_topic: Vec<u16>,
    /// Collect named figurines in both checkpoint copies without advancing the story.
    #[arg(long, num_args = 1..)]
    collect_figurine: Vec<u16>,
    /// Learn a cooked compound recipe as CHARACTER:RECIPE (both zero-based).
    #[arg(long, num_args = 1..)]
    learn_ex_compound: Vec<String>,
    /// Learn a compound and retain its newly learned highlight in both copies.
    #[arg(long, num_args = 1..)]
    new_ex_compound: Vec<String>,
}

fn pair<A, B>(tag: &str, expected: &'static str) -> Result<(A, B)>
where
    A: FromStr<Err = ParseIntError>,
    B: FromStr<Err = ParseIntError>,
{
    let (a, b) = tag.split_once(':').context(expected)?;
    Ok((a.parse()?, b.parse()?))
}

fn fields<T>(
    tag: &str,
    expected: &'static str,
    parse: impl FnMut(&str) -> Result<T, ParseIntError>,
) -> Result<[T; 4]> {
    let fields = tag.split(':').map(parse).collect::<Result<Vec<_>, _>>()?;
    fields.try_into().map_err(|_| anyhow::anyhow!(expected))
}

fn word(bytes: &[u8], at: usize) -> Result<u32> {
    Ok(u32::from_be_bytes(
        bytes
            .get(at..at + 4)
            .context("truncated state word")?
            .try_into()?,
    ))
}

pub(super) fn run(
    source: &Path,
    native: &Path,
    output: &Path,
    changes: &Changes,
    cooked: &Path,
) -> Result<()> {
    ensure!(!output.exists(), "fixture output already exists");
    let Changes {
        voice_volume,
        window_style,
        window_background,
        story,
        formation,
        view_skit,
        record_synopsis,
        member_vitals,
        learn_technique,
        learn_recipe,
        grant_item: grants,
        item_count,
        discover_all,
        visit_location,
        visit_shop,
        catalogue_monster,
        encounter_monster,
        monster_variant,
        learn_manual_topic,
        collect_figurine,
        learn_ex_compound,
        new_ex_compound,
    } = changes;
    ensure!(
        changes != &Changes::default(),
        "fixture needs a story, inventory, knowledge or audio setting change"
    );
    let data = fs::read(source)?;
    let original_native = fs::read(native)?;
    let mut save: resonance_formats::save::Save<resonance_game::Checkpoint> =
        resonance_formats::save::decode(&original_native)?;
    let checkpoint = super::pair::field_checkpoint(&mut save.state)?;
    let metadata_inputs = super::content::inputs(cooked)?;
    let library = resonance_content::library::Library::open(cooked, &[])?;
    let diagnostics = resonance_content::diagnostics::Diagnostics::new(true);
    let mut snapshot = library.snapshot();
    resonance_content::preparation::gameplay(&mut snapshot, &diagnostics, &|| false)?;
    let files = resonance_content::prepared::Files::from_snapshot(snapshot, || false, diagnostics)?;
    let session_rules = resonance_content::session::SessionData::load(&files)?;
    let menu_rules = session_rules
        .rules
        .as_ref()
        .context("missing session menu rules")?;
    let item_bindings = library.document::<resonance_content::resources::NativeBindings<
        resonance_content::items::Entry,
    >>("bindings/items.jsonc")?;
    ensure!(
        grants
            .iter()
            .all(|id| (1..528).contains(id) && item_bindings.find(u32::from(*id)).is_some()),
        "invalid original granted item"
    );
    ensure!(
        data.get(..6) == Some(b"GQSEAF") && data.len() >= 48,
        "expected a GQSEAF state"
    );
    let le32 = |at| -> Result<u32> {
        Ok(u32::from_le_bytes(
            data.get(at..at + 4)
                .context("truncated state header")?
                .try_into()?,
        ))
    };
    ensure!(
        matches!(le32(24)?, value if value == 0xbaad_babe + 191 || value == 0xbaad_babe + 192),
        "expected Dolphin 2606/2609a state version"
    );
    let version_length = le32(28)? as usize;
    ensure!(
        (1..=256).contains(&version_length),
        "invalid Dolphin version length"
    );
    let header = 32 + version_length;
    ensure!(
        le32(header)? == 0x0001_0001 && le32(header + 4)? == 0,
        "expected single-block LZ4 state"
    );
    let size = u64::from_le_bytes(
        data.get(header + 8..header + 16)
            .context("missing state size")?
            .try_into()?,
    );
    ensure!(
        (1..=256 * 1024 * 1024).contains(&size),
        "invalid expanded state size"
    );
    let compressed_at = header + 20;
    let compressed_size = le32(header + 16)? as usize;
    ensure!(
        compressed_at + compressed_size == data.len(),
        "truncated or multi-block state"
    );
    // This development tool uses the Nix shell's codec; no player dependency.
    let codec = unsafe {
        libloading::Library::new("liblz4.so.1")
            .or_else(|_| libloading::Library::new("liblz4.dylib"))?
    };
    type Codec = unsafe extern "C" fn(*const u8, *mut u8, i32, i32) -> i32;
    let decode: libloading::Symbol<'_, Codec> = unsafe { codec.get(b"LZ4_decompress_safe")? };
    let encode: libloading::Symbol<'_, Codec> = unsafe { codec.get(b"LZ4_compress_default")? };
    let mut raw = vec![0; size as usize];
    let decoded = unsafe {
        decode(
            data[compressed_at..].as_ptr(),
            raw.as_mut_ptr(),
            compressed_size.try_into()?,
            raw.len().try_into()?,
        )
    };
    ensure!(decoded == size as i32, "corrupt state compression");
    let candidates: Vec<_> = raw
        .windows(6)
        .enumerate()
        .filter_map(|(at, marker)| {
            (marker == b"GQSEAF"
                && raw.get(at + 0x1c..at + 0x20) == Some(&[0xc2, 0x33, 0x9f, 0x3d])
                && raw.get(at + 0x28..at + 0x2c) == Some(&[1, 0x80, 0, 0])
                && at + RAM_SIZE <= raw.len())
            .then_some(at)
        })
        .collect();
    ensure!(candidates.len() == 1, "cannot uniquely locate main memory");
    let ram_at = candidates[0];
    let ram = &mut raw[ram_at..ram_at + RAM_SIZE];
    let session = word(ram, 0x35a768)?
        .checked_sub(0x8000_0000)
        .context("invalid session pointer")? as usize;
    ensure!(
        session + 0x1f60 <= ram.len() && session.is_multiple_of(4),
        "invalid session extent"
    );
    let mut story_change = Value::Null;
    if let Some(story) = story {
        ensure!(*story >= 0, "negative story threshold");
        let globals = word(ram, 0x35a578)?
            .checked_sub(0x8000_0000)
            .context("invalid script globals pointer")? as usize;
        ensure!(globals.is_multiple_of(4), "unaligned script globals");
        let old = word(ram, globals + 0x40)? as i32;
        ensure!(
            checkpoint.progress.script_globals.get(16) == Some(&old),
            "starting story progress differs"
        );
        ram[globals + 0x40..globals + 0x44].copy_from_slice(&story.to_be_bytes());
        story_change = json!({"from":old,"to":story});
    }
    let mut party = checkpoint.progress.party.clone();
    let member_index = |party: &resonance_events::party::Party, original: usize| -> Result<usize> {
        let key = library
            .native_key::<resonance_content::characters::Entry>(u32::try_from(original + 1)?)?;
        party.member_index(&key).map_err(anyhow::Error::msg)
    };
    let item_key = |id: u16| item_bindings.target(u32::from(id)).cloned();
    if voice_volume.is_some() || window_style.is_some() || window_background.is_some() {
        let preferences = &mut party.settings.preferences;
        if let Some(volume) = voice_volume {
            ensure!(
                preferences.volumes.voice == ram[session + 0x194],
                "starting voice volumes differ"
            );
            ram[session + 0x194] = *volume;
            preferences.volumes.voice = *volume;
        }
        if window_style.is_some() || window_background.is_some() {
            let style = &mut ram[session + 0x197];
            ensure!(
                (*style >> 4) & 3 == preferences.window && *style & 15 == preferences.background,
                "starting window preferences differ"
            );
            preferences.window = window_style.unwrap_or(preferences.window);
            preferences.background = window_background.unwrap_or(preferences.background);
            *style = (*style & 0xc0) | preferences.window << 4 | preferences.background;
        }
    }
    if !learn_recipe.is_empty() {
        let recipes = library.document::<resonance_content::resources::NativeBindings<
            resonance_content::cooking::Recipe,
        >>("bindings/recipes.jsonc")?;
        let mut bits = word(ram, session + 0x1e18)?;
        let known = (0..32u8)
            .filter(|id| bits & (1 << id) != 0)
            .map(|id| recipes.target(id.into()).cloned())
            .collect::<Result<BTreeSet<_>>>()?;
        let selected = |bits: u32| -> Result<_> {
            let id = ram[session + 0x1e1d];
            if id < 32 && bits & (1 << id) != 0 {
                Ok(Some(recipes.target(id.into())?.clone()))
            } else {
                Ok(None)
            }
        };
        ensure!(
            party.cooking.known == known
                && party.cooking.recipe == selected(bits)?
                && party.cooking.chef
                    == library.native_key::<resonance_content::characters::Entry>(
                        u32::from(ram[session + 0x1e1e]) + 1
                    )?
                && party.cooking.full == (ram[session + 0x1e1c] != 0),
            "starting cooking progress differs"
        );
        for &id in learn_recipe {
            ensure!(id < 32, "invalid original recipe selector");
            party
                .cooking
                .known
                .insert(recipes.target(id.into())?.clone());
            bits |= 1 << id;
        }
        party.cooking.recipe = selected(bits)?;
        ram[session + 0x1e18..session + 0x1e1c].copy_from_slice(&bits.to_be_bytes());
    }
    for tag in member_vitals {
        let [character, hp, tp, bits] =
            fields(tag, "expected CHARACTER:HP:TP:CONDITIONS", |value| {
                value
                    .strip_prefix("0x")
                    .map_or_else(|| value.parse(), |hex| u32::from_str_radix(hex, 16))
            })?;
        ensure!(character < 9, "invalid original party member");
        let at = session + 0x2b8 + character as usize * 0x118;
        let index = member_index(&party, character as usize)?;
        let member = &mut party.members[index];
        let half = |offset| u32::from(u16::from_be_bytes([ram[at + offset], ram[at + offset + 1]]));
        ensure!(
            u32::from(member.hp) == half(0x12)
                && u32::from(member.tp) == half(0x14)
                && conditions(member) == word(ram, at + 0x1c)?,
            "starting member vitals differ"
        );
        ensure!(
            hp <= half(0x36) && tp <= half(0x38) && (hp == 0) == (bits & 0x8000_0000 != 0),
            "invalid fixture vitals"
        );
        set_conditions(member, bits)?;
        member.hp = hp as u16;
        member.tp = tp as u16;
        ram[at + 0x12..at + 0x14].copy_from_slice(&member.hp.to_be_bytes());
        ram[at + 0x14..at + 0x16].copy_from_slice(&member.tp.to_be_bytes());
        ram[at + 0x1c..at + 0x20].copy_from_slice(&bits.to_be_bytes());
    }
    if !formation.is_empty() {
        let source_order = &mut ram[session + 0xe9d..session + 0xea5];
        let old = source_order
            .iter()
            .copied()
            .filter(|id| *id != 0)
            .map(|id| library.native_key::<resonance_content::characters::Entry>(id.into()))
            .collect::<Result<Vec<_>>>()?;
        let next = formation
            .iter()
            .map(|&id| {
                ensure!((1..=9).contains(&id), "invalid original formation member");
                library.native_key::<resonance_content::characters::Entry>(id.into())
            })
            .collect::<Result<Vec<_>>>()?;
        ensure!(
            old == party.formation
                && next.len() <= source_order.len()
                && next.iter().collect::<BTreeSet<_>>().len() == next.len()
                && party
                    .field_leader
                    .as_ref()
                    .is_some_and(|leader| next.contains(leader)),
            "starting formation differs or fixture omits leader"
        );
        source_order.fill(0);
        source_order[..formation.len()].copy_from_slice(formation);
        party.formation = next;
    }
    for &id in view_skit {
        let key = library.native_key::<resonance_content::skit::document::Definition>(id.into())?;
        let byte = &mut ram[session + 0xd9d + usize::from(id / 8)];
        let mask = 1 << (id % 8);
        ensure!(
            party.viewed_skits.contains(&key) == (*byte & mask != 0),
            "starting viewed skit differs"
        );
        *byte |= mask;
        party.viewed_skits.insert(key);
    }
    if !learn_technique.is_empty() {
        let bindings = library.document::<resonance_content::resources::NativeBindings<
            resonance_content::arte::document::Entry,
        >>("bindings/artes.jsonc")?;
        for tag in learn_technique {
            let (character, technique): (usize, u16) = pair(tag, "expected CHARACTER:TECHNIQUE")?;
            ensure!(character < 9, "invalid original character");
            let index = member_index(&party, character)?;
            let source = &ram[0x202dc8 + character * 0x29..0x202dc8 + (character + 1) * 0x29];
            ensure!(
                usize::from(source[0]) <= 40,
                "invalid original learning table"
            );
            let allowed = source[1..=usize::from(source[0])]
                .iter()
                .map(|&id| Ok((u16::from(id), bindings.target(id.into())?.clone())))
                .collect::<Result<Vec<_>>>()?;
            let current = session_rules
                .characters
                .get(&party.members[index].character)
                .context("missing session character rules")?
                .allowed_techniques
                .iter()
                .filter(|key| {
                    bindings
                        .iter()
                        .any(|(id, target)| (1..253).contains(&id) && target == *key)
                })
                .collect::<Vec<_>>();
            ensure!(
                current == allowed.iter().map(|(_, key)| key).collect::<Vec<_>>(),
                "current learning order differs from original table"
            );
            let slot = allowed
                .iter()
                .position(|(id, _)| *id == technique)
                .context("technique has no original learned slot for character")?;
            let at = session + 0x2b8 + character * 0x118 + 0x70;
            let bits = u64::from_be_bytes(ram[at..at + 8].try_into()?);
            let enabled = u64::from_be_bytes(ram[at + 8..at + 16].try_into()?);
            let member = &mut party.members[index];
            let observed = allowed
                .iter()
                .enumerate()
                .filter(|(slot, _)| bits & (1 << slot) != 0)
                .map(|(_, (_, key))| key.clone())
                .collect::<BTreeSet<_>>();
            ensure!(
                observed == member.techniques
                    && allowed.iter().enumerate().all(|(slot, (_, key))| !member
                        .techniques
                        .contains(key)
                        || (enabled & (1 << slot) == 0)
                            == member.disabled_techniques.contains(key)),
                "starting learned techniques or AI flags differ"
            );
            ram[at..at + 8].copy_from_slice(&(bits | (1 << slot)).to_be_bytes());
            if !member.disabled_techniques.contains(&allowed[slot].1) {
                ram[at + 8..at + 16].copy_from_slice(&(enabled | (1 << slot)).to_be_bytes());
            }
            member.techniques.insert(allowed[slot].1.clone());
        }
    }
    let source_inventory = (1..528u16)
        .filter_map(|id| {
            let count = ram[session + 0xead + usize::from(id)];
            (count != 0).then(|| Ok((item_key(id)?, count)))
        })
        .collect::<Result<BTreeMap<_, _>>>()?;
    let source_found = (1..528u16)
        .filter(|id| {
            word(ram, session + 0x1124 + usize::from(id / 32) * 4).unwrap() & (1 << (id % 32)) != 0
        })
        .map(item_key)
        .collect::<Result<BTreeSet<_>>>()?;
    let mut recent_ids = ram[session + 0x10e4..session + 0x1124]
        .as_chunks::<2>()
        .0
        .iter()
        .map(|bytes| u16::from_be_bytes(*bytes))
        .take_while(|id| *id != 0)
        .collect::<Vec<_>>();
    let source_recent = recent_ids
        .iter()
        .copied()
        .map(item_key)
        .collect::<Result<Vec<_>>>()?;
    ensure!(
        source_inventory == party.items
            && source_found == party.found_items
            && source_recent == party.recent_items,
        "starting inventories/discoveries/recent items differ"
    );
    let locations = library.document::<resonance_content::resources::NativeBindings<
        resonance_content::overworld::Landmark,
    >>(resonance_content::overworld::document::LOCATIONS)?;
    let shops = library.document::<resonance_content::resources::NativeBindings<
        resonance_content::menu_data::world_map::Shop,
    >>("bindings/shops.jsonc")?;
    let raw_location = u16::from_be_bytes(ram[0x2cb52e..0x2cb530].try_into()?);
    let observed_locations = (0..2u16)
        .flat_map(|world| (0..128u16).map(move |slot| (world, slot)))
        .filter(|(world, slot)| {
            word(
                ram,
                session + 0x1df8 + usize::from(*world) * 16 + usize::from(slot / 32) * 4,
            )
            .unwrap()
                & (1 << (slot % 32))
                != 0
        })
        .map(|(world, slot)| locations.target(u32::from(world * 256 + slot + 1)).cloned())
        .collect::<Result<BTreeSet<_>>>()?;
    let observed_shops = (0..52u8)
        .filter(|id| {
            word(ram, session + 0x1de8 + usize::from(id / 32) * 4).unwrap() & (1 << (id % 32)) != 0
        })
        .map(|id| shops.target(id.into()).cloned())
        .collect::<Result<BTreeSet<_>>>()?;
    let current_location = if raw_location == 0 {
        None
    } else {
        Some(locations.target(raw_location.into())?.clone())
    };
    ensure!(
        party.travel.current_location == current_location
            && party.travel.visited_locations == observed_locations
            && party.travel.visited_shops == observed_shops,
        "starting travel histories differ"
    );
    let observed_travel = json!({"current_location":current_location,"visited_locations":observed_locations,"visited_shops":observed_shops});
    let monsters = library.document::<resonance_content::resources::NativeBindings<
        resonance_content::monster::Monster,
    >>(resonance_content::monster::BINDINGS)?;
    let mut observed_monsters = BTreeMap::new();
    for id in 0..251u8 {
        let flags = ram[session + 0x10 + usize::from(id)];
        if flags & 1 == 0 {
            continue;
        }
        observed_monsters.insert(
            monsters.target(id.into())?.clone(),
            resonance_events::party::MonsterKnowledge {
                seen: true,
                scanned: flags & 2 != 0,
                weakness_known: flags & 64 != 0,
                resistance_known: flags & 128 != 0,
                drops: [flags & 4 != 0, flags & 8 != 0],
                steal: flags & 16 != 0,
                location: flags & 32 != 0,
                variant: (ram[session + 0x110 + usize::from(id / 2)] >> (id % 2 * 4)) & 15,
            },
        );
    }
    ensure!(
        serde_json::to_value(&party.monsters)? == serde_json::to_value(&observed_monsters)?,
        "starting monster knowledge differs"
    );
    for &id in encounter_monster {
        ensure!(id < 251, "invalid original monster selector");
        ram[session + 0x10 + usize::from(id)] |= 1;
        party
            .monsters
            .entry(monsters.target(id.into())?.clone())
            .or_default();
    }
    for &id in catalogue_monster {
        ensure!(id < 251, "invalid original monster selector");
        ram[session + 0x10 + usize::from(id)] |= 63;
        let key = monsters.target(id.into())?.clone();
        let previous = party.monsters.get(&key).cloned().unwrap_or_default();
        party.monsters.insert(
            key,
            resonance_events::party::MonsterKnowledge {
                scanned: true,
                drops: [true; 2],
                steal: true,
                location: true,
                variant: (ram[session + 0x110 + usize::from(id / 2)] >> (id % 2 * 4)) & 15,
                ..previous
            },
        );
    }
    for tag in monster_variant {
        let (id, variant): (u8, u8) = pair(tag, "expected ID:VARIANT")?;
        let key = monsters.target(id.into())?;
        let record = library
            .catalogue::<resonance_content::monster::Monster>()?
            .get(key)?;
        ensure!(
            variant > 0 && usize::from(variant) < record.statistics.len(),
            "monster has no selected variant"
        );
        party
            .monsters
            .get_mut(key)
            .context("encounter or catalogue monster first")?
            .variant = variant;
        let byte = &mut ram[session + 0x110 + usize::from(id / 2)];
        *byte = (*byte & !(15 << (id % 2 * 4))) | variant << (id % 2 * 4);
    }
    for &id in visit_location {
        let key = locations.target(id.into())?;
        let location = library
            .catalogue::<resonance_content::overworld::Landmark>()?
            .get(key)?;
        let physical = if matches!(id, 43 | 44) { 7 } else { id }; // Original native visit-bit alias.
        let selected = location.visit_alias.as_ref().unwrap_or(key);
        ensure!(
            selected == locations.target(physical.into())?,
            "location alias has no matching original visit bit"
        );
        party.travel.visited_locations.insert(selected.clone());
        let at = session
            + 0x1df8
            + usize::from(physical / 256) * 16
            + usize::from((physical % 256 - 1) / 32) * 4;
        let bits = word(ram, at)? | (1 << ((physical % 256 - 1) % 32));
        ram[at..at + 4].copy_from_slice(&bits.to_be_bytes());
    }
    for &id in visit_shop {
        ensure!(id < 52, "invalid original shop selector");
        let key = shops.target(id.into())?;
        let shop = library
            .catalogue::<resonance_content::menu_data::world_map::Shop>()?
            .get(key)?;
        let alias = match id {
            17 => Some(50),
            50 => Some(17),
            18 => Some(40),
            40 => Some(18),
            29 => Some(45),
            45 => Some(29),
            _ => None,
        };
        for physical in [Some(id), alias].into_iter().flatten() {
            let target = shops.target(u32::from(physical))?;
            ensure!(
                target == key || shop.visits.contains(target),
                "shop alias differs from original native visit bits"
            );
            party.travel.visited_shops.insert(target.clone());
            let at = session + 0x1de8 + usize::from(physical / 32) * 4;
            let bits = word(ram, at)? | (1 << (physical % 32));
            ram[at..at + 4].copy_from_slice(&bits.to_be_bytes());
        }
    }
    for &id in grants {
        let key = item_key(id)?;
        let count = *party.items.entry(key.clone()).or_insert(1);
        party.found_items.insert(key.clone());
        party.recent_items.retain(|old| old != &key);
        party.recent_items.insert(0, key);
        party.recent_items.truncate(32);
        recent_ids.retain(|old| *old != id);
        recent_ids.insert(0, id);
        recent_ids.truncate(32);
        ram[session + 0xead + usize::from(id)] = count;
    }
    let mut changed = BTreeSet::new();
    for tag in item_count {
        let (id, count): (u16, u8) = pair(tag, "expected ID:COUNT")?;
        ensure!(
            id > 0 && id < 528 && changed.insert(id),
            "invalid or duplicate original item selector"
        );
        let key = item_key(id)?;
        ensure!(
            count <= session_rules.items[&key].stack_limit,
            "item quantity exceeds current stack limit"
        );
        if count == 0 {
            party.items.remove(&key);
        } else if party.items.insert(key.clone(), count).is_none() {
            party.found_items.insert(key.clone());
            party.recent_items.retain(|old| old != &key);
            party.recent_items.insert(0, key);
            party.recent_items.truncate(32);
            recent_ids.retain(|old| *old != id);
            recent_ids.insert(0, id);
            recent_ids.truncate(32);
        }
        ram[session + 0xead + usize::from(id)] = count;
    }
    if *discover_all {
        party.found_items.extend(
            item_bindings
                .iter()
                .filter(|(id, key)| {
                    (1..528).contains(id)
                        && menu_rules.items[*key].category
                            != resonance_content::items::Category::Unclassified
                })
                .map(|(_, key)| key.clone()),
        );
    }
    for id in 1..528u16 {
        if party.found_items.contains(&item_key(id)?) {
            let at = session + 0x1124 + usize::from(id / 32) * 4;
            let bits = word(ram, at)? | (1 << (id % 32));
            ram[at..at + 4].copy_from_slice(&bits.to_be_bytes());
        }
    }
    for slot in 0..32 {
        let at = session + 0x10e4 + slot * 2;
        ram[at..at + 2].copy_from_slice(&recent_ids.get(slot).copied().unwrap_or(0).to_be_bytes());
    }
    let compounds = library.document::<BTreeMap<
        resonance_content::characters::Key,
        resonance_content::resources::NativeBindings<resonance_content::ex_skills::Skill>,
    >>("bindings/compound-ex-skills.jsonc")?;
    for (tag, recent) in learn_ex_compound
        .iter()
        .map(|tag| (tag, false))
        .chain(new_ex_compound.iter().map(|tag| (tag, true)))
    {
        let (character, recipe): (usize, u8) = pair(tag, "expected CHARACTER:RECIPE")?;
        ensure!(character < 9 && recipe < 24, "invalid original EX selector");
        let index = member_index(&party, character)?;
        let member = &mut party.members[index];
        let bindings = compounds
            .get(&member.character)
            .context("missing compound owner")?;
        let key = bindings.target(recipe.into())?.clone();
        for (offset, known) in [
            (0x110, &mut member.compound_ex_skills),
            (0x114, &mut member.recent_compound_ex_skills),
        ] {
            if offset == 0x114 && !recent {
                continue;
            }
            let at = session + 0x2b8 + character * 0x118 + offset;
            let bits = word(ram, at)?;
            let observed = (0..24u8)
                .filter(|id| bits & (1 << id) != 0)
                .map(|id| bindings.target(id.into()).cloned())
                .collect::<Result<BTreeSet<_>>>()?;
            ensure!(observed == *known, "starting compound EX knowledge differs");
            ram[at..at + 4].copy_from_slice(&(bits | (1 << recipe)).to_be_bytes());
            known.insert(key.clone());
        }
    }
    let figurines = library.document::<resonance_content::resources::NativeBindings<
        resonance_content::figurine::Figurine,
    >>(resonance_content::figurine::BINDINGS)?;
    for &id in collect_figurine {
        ensure!(
            usize::from(id) < resonance_content::figurine::FIGURINE_COUNT,
            "invalid original figurine selector"
        );
        let at = session + 0x1e98 + usize::from(id / 8);
        let bit = 1 << (id % 8);
        let owned = match figurines.find(id.into()) {
            Some(key) => party.figurines.contains(key),
            None => party.figurine_reserved_flags.contains(&id),
        };
        ensure!(
            (ram[at] & bit != 0) == owned,
            "starting figurine collection differs"
        );
        ram[at] |= bit;
        if let Some(key) = figurines.find(id.into()) {
            party.figurines.insert(key.clone());
        } else {
            party.figurine_reserved_flags.insert(id);
        }
    }
    if !learn_manual_topic.is_empty() {
        let manual = library.document::<resonance_content::menu_data::TrainingManual>(
            resonance_content::menu_data::MANUAL_PATH,
        )?;
        let known = manual
            .chapters
            .iter()
            .flat_map(|chapter| &chapter.topics)
            .map(|topic| topic.learned_flag)
            .collect::<BTreeSet<_>>();
        let mut flags = checkpoint.progress.event_flags.clone();
        for &id in learn_manual_topic {
            ensure!(known.contains(&id), "unknown manual topic flag");
            let at = session + 0xc9d + usize::from(id / 8);
            let bit = 1 << (id % 8);
            ensure!(
                (ram[at] & bit != 0) == flags.contains(&id),
                "starting manual knowledge differs"
            );
            ram[at] |= bit;
            flags.insert(id);
        }
        checkpoint.progress.event_flags = flags;
    }
    party.validate(&session_rules)?;
    checkpoint.progress.party = party;
    if !record_synopsis.is_empty() {
        const EPOCH: u64 = 946_684_800;
        let frequency = u64::from(word(ram, 0xf8)? / 4);
        ensure!(frequency != 0, "invalid source calendar clock");
        let tick = checkpoint.progress.tick;
        let records = &mut checkpoint.progress.event_records;
        for tag in record_synopsis {
            let [id, value, level, seconds] = fields(
                tag,
                "expected ID:VALUE:LEVEL:UNIX_SECONDS",
                str::parse::<u64>,
            )?;
            ensure!(
                id < 200 && value <= 3 && (1..=250).contains(&level),
                "invalid synopsis record"
            );
            let ticks = seconds
                .checked_sub(EPOCH)
                .and_then(|s| s.checked_mul(frequency))
                .context("synopsis date is outside the source calendar")?;
            let at = session + 0x1168 + id as usize * 16;
            let old = records.get(&(id as u8));
            let source_ticks = u64::from(word(ram, at + 8)?) << 32 | u64::from(word(ram, at + 12)?);
            ensure!(
                if let Some(old) = old {
                    old.value == ram[at]
                        && old.extra == ram[at + 1]
                        && old.level == Some(ram[at + 2])
                        && old.recorded_at == Some(i64::try_from(EPOCH + source_ticks / frequency)?)
                } else {
                    ram[at] == 0
                },
                "starting synopsis record differs: {id}"
            );
            ram[at] = value as u8;
            ram[at + 2] = level as u8;
            ram[at + 8..at + 16].copy_from_slice(&ticks.to_be_bytes());
            records.insert(
                id as u8,
                resonance_events::EventRecord {
                    value: value as u8,
                    extra: ram[at + 1],
                    level: Some(level as u8),
                    recorded_at: Some(i64::try_from(seconds)?),
                    tick,
                },
            );
        }
    }
    let mut encoded = vec![0; raw.len() + raw.len() / 255 + 16];
    let length = unsafe {
        encode(
            raw.as_ptr(),
            encoded.as_mut_ptr(),
            raw.len().try_into()?,
            encoded.len().try_into()?,
        )
    };
    ensure!(length > 0, "state compression failed");
    encoded.truncate(length as usize);
    let mut state = data[..header + 16].to_vec();
    state.extend_from_slice(&(length as u32).to_le_bytes());
    state.extend(encoded);
    let prefix = fs::read(PathBuf::from(format!("{}.dtm", source.display())))?;
    ensure!(
        super::content::inputs(cooked)? == metadata_inputs,
        "fixture metadata generation changed"
    );
    save.state.validate(&session_rules)?;
    let native_bytes = resonance_formats::save::encode(&save.header, &save.state)?;
    let report = json!({"kind":"controlled_inventory_fixture","content_inputs":metadata_inputs,"story_origin":story_change,"formation":formation,"member_vitals":member_vitals,"learned_techniques":learn_technique,"granted_items":grants,"discover_all":discover_all,
        "observed_travel":observed_travel,"visited_locations":visit_location,"visited_shops":visit_shop,
        "observed_monsters":observed_monsters,"catalogued_monsters":catalogue_monster,
        "encountered_monsters":encounter_monster,"monster_variants":monster_variant,
        "learned_manual_topics":learn_manual_topic,"voice_volume":voice_volume,
        "learned_recipes":learn_recipe,"viewed_skits":view_skit,"synopsis_records":record_synopsis,
        "window_style":window_style,"window_background":window_background,
        "collected_figurines":collect_figurine,
        "item_counts":item_count,
        "learned_ex_compounds":learn_ex_compound,"new_ex_compounds":new_ex_compound,
        "source_state":{"path":source,"sha256":sha256(&data)},"source_native":{"path":native,"sha256":sha256(&original_native)},
        "dolphin_state_sha256":sha256(&state),"native_save_sha256":sha256(&native_bytes),"prefix_sha256":sha256(&prefix)});
    fs::create_dir_all(output)?;
    fs::write(output.join("GQSEAF.s01"), state)?;
    fs::write(output.join("GQSEAF.s01.dtm"), prefix)?;
    fs::write(output.join("native.json"), native_bytes)?;
    fs::write(
        output.join("fixture.json"),
        serde_json::to_vec_pretty(&report)?,
    )?;
    println!("{}", serde_json::to_string_pretty(&report)?);
    Ok(())
}
