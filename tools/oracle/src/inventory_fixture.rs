//! Controlled menu-test inventory, separate from unmodified story fixtures.
use super::*;
use resonance_content::{
    arte::document::Entry as Technique,
    characters::Entry as Character,
    cooking::Recipe,
    ex_skills::Skill,
    figurine::{self, Figurine},
    items::{Category, Entry as Item},
    library::Library,
    menu_data::{self, world_map::Shop},
    monster::{self, Monster},
    overworld::{self, Landmark},
    resources::{Key, NativeBindings},
    session::SessionData,
    skit::document::Definition as Skit,
};
use resonance_events::party::{Member, Party};
use serde_json::{Value, json};
use std::{
    collections::{BTreeMap, BTreeSet},
    num::ParseIntError,
    str::FromStr,
};

const RAM_SIZE: usize = 0x1800000;
pub(super) const SYNOPSIS_EPOCH: u64 = 946_684_800;

// The original visits both locations in an alias pair. Fixture writes and
// replay comparisons must project the same physical bits.
pub(super) fn shop_slots(id: u8) -> impl Iterator<Item = u8> {
    let alias = [(17, 50), (18, 40), (29, 45)]
        .into_iter()
        .find_map(|(a, b)| match id {
            x if x == a => Some(b),
            x if x == b => Some(a),
            _ => None,
        });
    std::iter::once(id).chain(alias)
}

/// Original persistent-condition word, shared with the paired observation check.
pub(super) fn conditions(member: &Member) -> u32 {
    let ailments = member.ailments;
    (u32::from(ailments.poison.has_mild()) * 0x20)
        | (u32::from(ailments.poison.has_severe()) * 0x40)
        | (u32::from(ailments.paralysis) * 0x80)
        | (u32::from(ailments.petrified) * 0x100)
        | (u32::from(ailments.curse) * 0x200)
        | (u32::from(member.hp == 0) * 0x8000_0000)
}
fn set_conditions(member: &mut Member, bits: u32) -> Result<()> {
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

fn flag(bytes: &[u8], id: u16) -> bool {
    word(bytes, usize::from(id / 32) * 4).unwrap() & (1 << (id % 32)) != 0
}

fn mark(bytes: &mut [u8], id: u16) -> Result<()> {
    let at = usize::from(id / 32) * 4;
    let bits = word(bytes, at)? | (1 << (id % 32));
    bytes[at..at + 4].copy_from_slice(&bits.to_be_bytes());
    Ok(())
}

// The byte flags describe individually named things. Inserting a new
// native key must turn a previously clear source bit on (and vice versa).
fn mark_byte(bytes: &mut [u8], id: u16, inserted: bool, what: &str) -> Result<()> {
    let byte = &mut bytes[usize::from(id / 8)];
    let mask = 1 << (id % 8);
    ensure!((*byte & mask == 0) == inserted, "starting {what} differs");
    *byte |= mask;
    Ok(())
}

fn member<'a>(library: &Library, party: &'a mut Party, original: usize) -> Result<&'a mut Member> {
    let key = library.native_key::<Character>(u32::try_from(original + 1)?)?;
    let index = party.member_index(&key).map_err(anyhow::Error::msg)?;
    Ok(&mut party.members[index])
}

impl Changes {
    fn settings(&self, party: &mut Party, ram: &mut [u8], library: &Library) -> Result<()> {
        let preferences = &mut party.settings.preferences;
        if let Some(volume) = self.voice_volume {
            let saved = &mut ram[0x194];
            ensure!(
                preferences.volumes.voice == *saved,
                "starting voice volumes differ"
            );
            *saved = volume;
            preferences.volumes.voice = volume;
        }
        if self.window_style.is_some() || self.window_background.is_some() {
            let style = &mut ram[0x197];
            ensure!(
                (*style >> 4) & 3 == preferences.window && *style & 15 == preferences.background,
                "starting window preferences differ"
            );
            preferences.window = self.window_style.unwrap_or(preferences.window);
            preferences.background = self.window_background.unwrap_or(preferences.background);
            *style = (*style & 0xc0) | preferences.window << 4 | preferences.background;
        }
        if self.learn_recipe.is_empty() {
            return Ok(());
        }
        let recipes = library.document::<NativeBindings<Recipe>>("bindings/recipes.jsonc")?;
        let mut bits = word(ram, 0x1e18)?;
        let known = (0..32u8)
            .filter(|id| bits & (1 << id) != 0)
            .map(|id| recipes.target(id.into()).cloned())
            .collect::<Result<BTreeSet<_>>>()?;
        let selected = |bits: u32| -> Result<_> {
            let id = ram[0x1e1d];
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
                    == library.native_key::<Character>(u32::from(ram[0x1e1e]) + 1)?
                && party.cooking.full == (ram[0x1e1c] != 0),
            "starting cooking progress differs"
        );
        for &id in &self.learn_recipe {
            ensure!(id < 32, "invalid original recipe selector");
            party
                .cooking
                .known
                .insert(recipes.target(id.into())?.clone());
            bits |= 1 << id;
        }
        party.cooking.recipe = selected(bits)?;
        ram[0x1e18..0x1e1c].copy_from_slice(&bits.to_be_bytes());
        Ok(())
    }

    fn members(&self, party: &mut Party, ram: &mut [u8], library: &Library) -> Result<()> {
        for tag in &self.member_vitals {
            let [character, hp, tp, bits] =
                fields(tag, "expected CHARACTER:HP:TP:CONDITIONS", |value| {
                    value
                        .strip_prefix("0x")
                        .map_or_else(|| value.parse(), |hex| u32::from_str_radix(hex, 16))
                })?;
            ensure!(character < 9, "invalid original party member");
            let at = 0x2b8 + character as usize * 0x118;
            let member = member(library, party, character as usize)?;

            let half =
                |offset| u32::from(u16::from_be_bytes([ram[at + offset], ram[at + offset + 1]]));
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
        if !self.formation.is_empty() {
            let source_order = &mut ram[0xe9d..0xea5];
            let old = source_order
                .iter()
                .copied()
                .filter(|id| *id != 0)
                .map(|id| library.native_key::<Character>(id.into()))
                .collect::<Result<Vec<_>>>()?;
            let next = self
                .formation
                .iter()
                .map(|&id| {
                    ensure!((1..=9).contains(&id), "invalid original formation member");
                    library.native_key::<Character>(id.into())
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
            source_order[..self.formation.len()].copy_from_slice(&self.formation);
            party.formation = next;
        }
        for &id in &self.view_skit {
            let key = library.native_key::<Skit>(id.into())?;
            mark_byte(
                &mut ram[0xd9d..],
                id,
                party.viewed_skits.insert(key),
                "viewed skit",
            )?;
        }
        Ok(())
    }

    fn techniques(
        &self,
        party: &mut Party,
        ram: &mut [u8],
        library: &Library,
        session: usize,
        session_rules: &SessionData,
    ) -> Result<()> {
        if self.learn_technique.is_empty() {
            return Ok(());
        }
        let bindings = library.document::<NativeBindings<Technique>>("bindings/artes.jsonc")?;
        for tag in &self.learn_technique {
            let (character, technique): (usize, u16) = pair(tag, "expected CHARACTER:TECHNIQUE")?;
            ensure!(character < 9, "invalid original character");
            let member = member(library, party, character)?;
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
                .get(&member.character)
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
        Ok(())
    }

    fn inventory(
        &self,
        party: &mut Party,
        ram: &mut [u8],
        library: &Library,
        session_rules: &SessionData,
    ) -> Result<()> {
        let menu_rules = session_rules
            .rules
            .as_ref()
            .context("missing session menu rules")?;
        let item_bindings = library.document::<NativeBindings<Item>>("bindings/items.jsonc")?;
        ensure!(
            self.grant_item
                .iter()
                .all(|id| (1..528).contains(id) && item_bindings.find(u32::from(*id)).is_some()),
            "invalid original granted item"
        );
        let item_key = |id: u16| item_bindings.target(u32::from(id)).cloned();
        let source_inventory = (1..528u16)
            .filter_map(|id| {
                let count = ram[0xead + usize::from(id)];
                (count != 0).then(|| Ok((item_key(id)?, count)))
            })
            .collect::<Result<BTreeMap<_, _>>>()?;
        let source_found = (1..528u16)
            .filter(|&id| flag(&ram[0x1124..], id))
            .map(item_key)
            .collect::<Result<BTreeSet<_>>>()?;
        let mut recent_ids = ram[0x10e4..0x1124]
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
        let mut changed = BTreeSet::new();
        let counts = self.item_count.iter().map(|tag| {
            let (id, count): (u16, u8) = pair(tag, "expected ID:COUNT")?;
            ensure!(
                (1..528).contains(&id) && changed.insert(id),
                "invalid or duplicate original item selector"
            );
            Ok((id, Some(count)))
        });
        let grants = self.grant_item.iter().map(|&id| Ok((id, None)));
        for change in grants.chain(counts) {
            let (id, count) = change?;
            let key = item_key(id)?;
            let previous = party.items.get(&key).copied();
            let quantity = match count {
                None => previous.unwrap_or(1),
                Some(count) => {
                    ensure!(
                        count <= session_rules.items[&key].stack_limit,
                        "item quantity exceeds current stack limit"
                    );
                    count
                }
            };
            if count == Some(0) {
                party.items.remove(&key);
            } else {
                party.items.insert(key.clone(), quantity);
                if count.is_none() || previous.is_none() {
                    party.found_items.insert(key.clone());
                    party.recent_items.retain(|old| old != &key);
                    party.recent_items.insert(0, key);
                    party.recent_items.truncate(32);
                    recent_ids.retain(|old| *old != id);
                    recent_ids.insert(0, id);
                    recent_ids.truncate(32);
                }
            }
            ram[0xead + usize::from(id)] = quantity;
        }
        if self.discover_all {
            party.found_items.extend(
                item_bindings
                    .iter()
                    .filter(|(id, key)| {
                        (1..528).contains(id)
                            && menu_rules.items[*key].category != Category::Unclassified
                    })
                    .map(|(_, key)| key.clone()),
            );
        }
        for id in 1..528u16 {
            if party.found_items.contains(&item_key(id)?) {
                mark(&mut ram[0x1124..], id)?;
            }
        }
        for slot in 0..32 {
            let at = 0x10e4 + slot * 2;
            ram[at..at + 2]
                .copy_from_slice(&recent_ids.get(slot).copied().unwrap_or(0).to_be_bytes());
        }
        Ok(())
    }

    fn travel(
        &self,
        party: &mut Party,
        ram: &mut [u8],
        library: &Library,
        raw_location: u16,
    ) -> Result<Value> {
        let locations =
            library.document::<NativeBindings<Landmark>>(overworld::document::LOCATIONS)?;
        let shops = library.document::<NativeBindings<Shop>>("bindings/shops.jsonc")?;
        let observed_locations = (0..256u16)
            .filter(|&id| flag(&ram[0x1df8..], id))
            .map(|id| {
                locations
                    .target(u32::from(id / 128 * 256 + id % 128 + 1))
                    .cloned()
            })
            .collect::<Result<BTreeSet<_>>>()?;
        let observed_shops = (0..52u16)
            .filter(|&id| flag(&ram[0x1de8..], id))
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
        for &id in &self.visit_location {
            let key = locations.target(id.into())?;
            let location = library.catalogue::<Landmark>()?.get(key)?;
            let physical = if matches!(id, 43 | 44) { 7 } else { id }; // Original native visit-bit alias.
            let selected = location.visit_alias.as_ref().unwrap_or(key);
            ensure!(
                selected == locations.target(physical.into())?,
                "location alias has no matching original visit bit"
            );
            party.travel.visited_locations.insert(selected.clone());
            mark(
                &mut ram[0x1df8..],
                physical / 256 * 128 + (physical % 256 - 1),
            )?;
        }
        for &id in &self.visit_shop {
            ensure!(id < 52, "invalid original shop selector");
            let key = shops.target(id.into())?;
            let shop = library.catalogue::<Shop>()?.get(key)?;
            for physical in shop_slots(id) {
                let target = shops.target(u32::from(physical))?;
                ensure!(
                    target == key || shop.visits.contains(target),
                    "shop alias differs from original native visit bits"
                );
                party.travel.visited_shops.insert(target.clone());
                mark(&mut ram[0x1de8..], physical.into())?;
            }
        }

        Ok(observed_travel)
    }

    fn monsters(&self, party: &mut Party, ram: &mut [u8], library: &Library) -> Result<Value> {
        let monsters = library.document::<NativeBindings<Monster>>(monster::BINDINGS)?;
        let variant = |ram: &[u8], id: u8| (ram[0x110 + usize::from(id / 2)] >> (id % 2 * 4)) & 15;
        let mut knowledge = BTreeMap::new();
        for id in 0..251u8 {
            let flags = ram[0x10 + usize::from(id)];
            if flags & 1 != 0 {
                knowledge.insert(monsters.target(id.into())?, (flags, variant(ram, id)));
            }
        }
        ensure!(
            knowledge.len() == party.monsters.len()
                && party
                    .monsters
                    .iter()
                    .all(|(key, m)| knowledge.get(key) == Some(&(m.script_flags(), m.variant))),
            "starting monster knowledge differs"
        );
        let observed_monsters = serde_json::to_value(&party.monsters)?;
        for (ids, flags) in [(&self.encounter_monster, 1), (&self.catalogue_monster, 63)] {
            for &id in ids {
                ensure!(id < 251, "invalid original monster selector");
                ram[0x10 + usize::from(id)] |= flags;
                let known = party
                    .monsters
                    .entry(monsters.target(id.into())?.clone())
                    .or_default();
                if flags == 63 {
                    known.scanned = true;
                    known.drops = [true; 2];
                    known.steal = true;
                    known.location = true;
                    known.variant = variant(ram, id);
                }
            }
        }
        for tag in &self.monster_variant {
            let (id, variant): (u8, u8) = pair(tag, "expected ID:VARIANT")?;
            let key = monsters.target(id.into())?;
            let record = library.catalogue::<Monster>()?.get(key)?;
            ensure!(
                variant > 0 && usize::from(variant) < record.statistics.len(),
                "monster has no selected variant"
            );
            party
                .monsters
                .get_mut(key)
                .context("encounter or catalogue monster first")?
                .variant = variant;
            let byte = &mut ram[0x110 + usize::from(id / 2)];
            *byte = (*byte & !(15 << (id % 2 * 4))) | variant << (id % 2 * 4);
        }

        Ok(observed_monsters)
    }

    fn collection(&self, party: &mut Party, ram: &mut [u8], library: &Library) -> Result<()> {
        let compounds = library.document::<BTreeMap<Key<Character>, NativeBindings<Skill>>>(
            "bindings/compound-ex-skills.jsonc",
        )?;
        for (tag, recent) in self
            .learn_ex_compound
            .iter()
            .map(|tag| (tag, false))
            .chain(self.new_ex_compound.iter().map(|tag| (tag, true)))
        {
            let (character, recipe): (usize, u8) = pair(tag, "expected CHARACTER:RECIPE")?;
            ensure!(character < 9 && recipe < 24, "invalid original EX selector");
            let member = member(library, party, character)?;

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
                let at = 0x2b8 + character * 0x118 + offset;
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
        let figurines = library.document::<NativeBindings<Figurine>>(figurine::BINDINGS)?;
        for &id in &self.collect_figurine {
            ensure!(
                usize::from(id) < figurine::FIGURINE_COUNT,
                "invalid original figurine selector"
            );
            let inserted = match figurines.find(id.into()) {
                Some(key) => party.figurines.insert(key.clone()),
                None => party.figurine_reserved_flags.insert(id),
            };
            mark_byte(&mut ram[0x1e98..], id, inserted, "figurine collection")?;
        }
        Ok(())
    }

    fn progress(
        &self,
        ram: &mut [u8],
        library: &Library,
        progress: &mut resonance_events::SavedProgress,
        clock: u32,
    ) -> Result<()> {
        if !self.learn_manual_topic.is_empty() {
            let manual = library.document::<menu_data::TrainingManual>(menu_data::MANUAL_PATH)?;
            let known = manual
                .chapters
                .iter()
                .flat_map(|chapter| &chapter.topics)
                .map(|topic| topic.learned_flag)
                .collect::<BTreeSet<_>>();
            let flags = &mut progress.event_flags;
            for &id in &self.learn_manual_topic {
                ensure!(known.contains(&id), "unknown manual topic flag");
                mark_byte(&mut ram[0xc9d..], id, flags.insert(id), "manual knowledge")?;
            }
        }
        if self.record_synopsis.is_empty() {
            return Ok(());
        }
        let frequency = u64::from(clock / 4);
        ensure!(frequency != 0, "invalid source calendar clock");
        let tick = progress.tick;
        let records = &mut progress.event_records;
        for tag in &self.record_synopsis {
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
                .checked_sub(SYNOPSIS_EPOCH)
                .and_then(|s| s.checked_mul(frequency))
                .context("synopsis date is outside the source calendar")?;
            let at = 0x1168 + id as usize * 16;
            let old = records.get(&(id as u8));
            let source_ticks = u64::from(word(ram, at + 8)?) << 32 | u64::from(word(ram, at + 12)?);
            ensure!(
                if let Some(old) = old {
                    old.value == ram[at]
                        && old.extra == ram[at + 1]
                        && old.level == Some(ram[at + 2])
                        && old.recorded_at
                            == Some(i64::try_from(SYNOPSIS_EPOCH + source_ticks / frequency)?)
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
        Ok(())
    }
}

fn edit_state<T>(
    data: &[u8],
    edit: impl FnOnce(&mut [u8], usize) -> Result<T>,
) -> Result<(Vec<u8>, T)> {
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
    let transform = |symbol: &[u8], input: &[u8], output: &mut [u8]| -> Result<i32> {
        // Both LZ4 routines accept bounded, non-overlapping input and output buffers.
        let operation: libloading::Symbol<'_, Codec> = unsafe { codec.get(symbol)? };
        Ok(unsafe {
            operation(
                input.as_ptr(),
                output.as_mut_ptr(),
                input.len().try_into()?,
                output.len().try_into()?,
            )
        })
    };
    let mut raw = vec![0; size as usize];
    let decoded = transform(b"LZ4_decompress_safe", &data[compressed_at..], &mut raw)?;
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
    let report = edit(ram, session)?;
    let mut encoded = vec![0; raw.len() + raw.len() / 255 + 16];
    let length = transform(b"LZ4_compress_default", &raw, &mut encoded)?;
    ensure!(length > 0, "state compression failed");
    encoded.truncate(length as usize);
    let mut state = data[..header + 16].to_vec();
    state.extend_from_slice(&(length as u32).to_le_bytes());
    state.extend(encoded);
    Ok((state, report))
}

pub(super) fn run(
    source: &Path,
    native: &Path,
    output: &Path,
    changes: &Changes,
    cooked: &Path,
) -> Result<()> {
    ensure!(!output.exists(), "fixture output already exists");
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
    let library = Library::open(cooked, &[])?;
    let diagnostics = resonance_content::diagnostics::Diagnostics::new(true);
    let mut snapshot = library.snapshot();
    resonance_content::preparation::gameplay(&mut snapshot, &diagnostics, &|| false)?;
    let files = resonance_content::prepared::Files::from_snapshot(snapshot, || false, diagnostics)?;
    let session_rules = SessionData::load(&files)?;
    let (state, (story, travel, monsters)) = edit_state(&data, |ram, session| {
        let mut story_change = Value::Null;
        if let Some(story) = changes.story {
            ensure!(story >= 0, "negative story threshold");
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
        let party = &mut checkpoint.progress.party;
        changes.settings(party, &mut ram[session..], &library)?;
        changes.members(party, &mut ram[session..], &library)?;
        changes.techniques(party, ram, &library, session, &session_rules)?;
        let raw_location = u16::from_be_bytes(ram[0x2cb52e..0x2cb530].try_into()?);
        let clock = word(ram, 0xf8)?;
        let ram = &mut ram[session..];
        let travel = changes.travel(party, ram, &library, raw_location)?;
        let monsters = changes.monsters(party, ram, &library)?;
        changes.inventory(party, ram, &library, &session_rules)?;
        changes.collection(party, ram, &library)?;
        party.validate(&session_rules)?;
        changes.progress(ram, &library, &mut checkpoint.progress, clock)?;
        Ok((story_change, travel, monsters))
    })?;
    let prefix = fs::read(PathBuf::from(format!("{}.dtm", source.display())))?;
    ensure!(
        super::content::inputs(cooked)? == metadata_inputs,
        "fixture metadata generation changed"
    );
    save.state.validate(&session_rules)?;
    let native_bytes = resonance_formats::save::encode(&save.header, &save.state)?;
    let report = json!({"kind":"controlled_inventory_fixture", "content_inputs":metadata_inputs,
        "story_origin":story, "observed_travel":travel, "observed_monsters":monsters,
        "formation":changes.formation,"member_vitals":changes.member_vitals,
        "learned_techniques":changes.learn_technique,"granted_items":changes.grant_item,
        "discover_all":changes.discover_all,
        "visited_locations":changes.visit_location,"visited_shops":changes.visit_shop,
        "catalogued_monsters":changes.catalogue_monster,
        "encountered_monsters":changes.encounter_monster,"monster_variants":changes.monster_variant,
        "learned_manual_topics":changes.learn_manual_topic,"voice_volume":changes.voice_volume,
        "learned_recipes":changes.learn_recipe,"viewed_skits":changes.view_skit,"synopsis_records":changes.record_synopsis,
        "window_style":changes.window_style,"window_background":changes.window_background,
        "collected_figurines":changes.collect_figurine,
        "item_counts":changes.item_count,
        "learned_ex_compounds":changes.learn_ex_compound,"new_ex_compounds":changes.new_ex_compound,
        "source_state":{"path":source,"sha256":sha256(&data)},"source_native":{"path":native,"sha256":sha256(&original_native)},
        "dolphin_state_sha256":sha256(&state),"native_save_sha256":sha256(&native_bytes),"prefix_sha256":sha256(&prefix)});
    fs::create_dir_all(output)?;
    fs::write(output.join("GQSEAF.s01"), state)?;
    fs::write(output.join("GQSEAF.s01.dtm"), prefix)?;
    fs::write(output.join("native.json"), native_bytes)?;
    write_report(&output.join("fixture.json"), &report)
}
