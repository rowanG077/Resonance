//! The controller and painter link these declarations to the same handlers.
//! Each borrows the party for one call. A controller write invalidates the
//! cache, while a painter's sample stays immutable for its whole pass.
use super::*;
use std::collections::{BTreeMap, btree_map::Entry};

const TARGET: Type = variants!("game::equip::Target", Current = 0, Formation(I32) = 1);
const PROJECTION: Type = variants!(
    "game::equip::Projection",
    Current = 0,
    Preview(I32, OPERATION) = 1,
    Draft = 2
);
#[derive(Default)]
pub(in crate::menu::script) struct Cache {
    items: BTreeMap<(usize, usize, bool), Vec<u16>>,
    slots: Option<usize>,
}

impl Cache {
    fn items(
        &mut self,
        page: &equipment::Page<'_>,
        slot: usize,
        by_parameter: bool,
    ) -> anyhow::Result<&[u16]> {
        Ok(
            match self.items.entry((page.character, slot, by_parameter)) {
                Entry::Occupied(entry) => entry.into_mut(),
                Entry::Vacant(entry) => entry.insert(page.items(slot, by_parameter)?),
            },
        )
    }
}

menu_reads! {
    equip::wearer(target: [TARGET]) => |h| {
        let (mut p, cache) = h.equipment(true)?;
        if let [1, position] = target {
            p.character = *position as usize;
        }
        let member = p.current_member().script()?;
        let draft = p.member().script()?;
        let slots = *cache.slots.get_or_insert_with(|| equipment::slot_count(p.session, p.battle.is_some()));
    } -> Wearer {
        position = p.character as i32, slots = slots as i32,
        hp = member.hp, tp = member.tp, doll: Bool = member.narikiri_doll.is_some(),
        eligible: Bool = p.eligible().script()?,
        offers_thrust: Bool = equipment::offers_thrust(p.session, draft).script()?,
        changed: Bool = draft.equipment != member.equipment,
    };
    equip::slot(position: usize, slot: usize) => |h| {
        let (mut p, _) = h.equipment(false)?;
        p.character = position;
        equipment::check_slot(p.session, p.battle.is_some(), slot).script()?;
    } -> Slot {
        equipped = items::optional_id(p.data, p.member().script()?.equipped(slot))?,
        committed = items::optional_id(p.data, p.current_member().script()?.equipped(slot))?,
    };
    equip::item(position: usize, slot: usize, by_parameter: Bool, row: usize) => |h| {
        let (mut p, cache) = h.equipment(true)?;
        p.character = position;
        let items = cache.items(&p, slot, by_parameter).script()?;
        // Row zero always reports the length, even when there are no candidates.
        if items.is_empty() && row == 0 {
            return values(Candidate::default());
        }
        let id = *items.get(row).ok_or("equipment row outside list")?;
        let key = p.data.item_ui_key(id).ok_or("unknown equipment")?;
        // Only transferable dolls can appear in the list outside inventory.
        let quantity = p.party.items.get(key).copied().unwrap_or(1);
    } -> Candidate {
        count = items.len() as i32, id, quantity,
    };
    equip::stats(position: usize, projection: [PROJECTION]) -> gameplay::STATS => |h| {
        // Linked battle screens can inspect committed stats without permission to preview a draft.
        let (mut p, _) = h.equipment(projection[0] != 0)?;
        p.character = position;
        match projection[0] {
            0 => return gameplay::stats(p.current_stats().script()?),
            2 => return gameplay::stats(p.projected_stats(p.member().script()?).script()?),
            _ => {}
        }
        let slot = projection[1] as usize;
        let item = operation(p.data, projection[2], projection[3])?;
        if let Some(key) = item {
            let who = &p.member().script()?.character;
            if !p.session.items.get(key).is_some_and(|rule| rule.fits_slot(who, slot)) {
                return Err(format!("{key} cannot be equipped by {who} in slot {slot}"));
            }
        }
        gameplay::stats(p.preview_item(slot, item).script()?)
    };
}
