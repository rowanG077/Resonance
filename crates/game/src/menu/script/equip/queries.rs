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
const WEARER: Type = record! {
    "game::equip::Wearer", position, slots, hp, tp, doll: Bool, eligible: Bool, offers_thrust: Bool, changed: Bool,
};
const SLOT: Type = record!("game::equip::Slot", equipped, committed);
const CANDIDATE: Type = record!("game::equip::Candidate", count, id, quantity);

#[derive(Default)]
pub(in crate::menu::script) struct Cache {
    items: BTreeMap<(usize, usize, bool), Vec<u16>>,
    slots: Option<usize>,
}

fn query(
    h: &mut impl read::Read,
    position: Option<i32>,
    require_access: bool,
    read: impl FnOnce(equipment::Page<'_>, &mut Cache) -> anyhow::Result<NativeResult>,
) -> Reply {
    let (mut page, cache) = h.equipment(require_access)?;
    if let Some(position) = position {
        page.character = position as usize;
    }
    read(page, cache).map_err(|error| error.to_string())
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
    equip::wearer(target: TARGET) -> WEARER => |h, a| {
        query(h, (a[0] == 1).then_some(a[1]), true, |p, cache| {
            let member = p.current_member()?;
            let draft = p.member()?;
            let slots = *cache.slots.get_or_insert_with(|| equipment::slot_count(p.session, p.battle.is_some()));
            Ok(NativeResult::Values(vec![
                p.character as i32, slots as i32,
                member.hp.into(), member.tp.into(), member.narikiri_doll.is_some().into(),
                p.eligible()?.into(), equipment::offers_thrust(p.session, draft)?.into(),
                (draft.equipment != member.equipment).into(),
            ]))
        })
    };
    equip::slot(position, slot) -> SLOT => |h, a| {
        query(h, Some(a[0]), false, |p, _| {
            let slot = a[1] as usize;
            equipment::check_slot(p.session, p.battle.is_some(), slot)?;
            let equipped = |m: &resonance_events::party::Member| {
                items::optional_id(p.data, m.equipped(slot)).map_err(anyhow::Error::msg)
            };
            Ok(NativeResult::Values(vec![equipped(p.member()?)?, equipped(p.current_member()?)?]))
        })
    };
    equip::item(position, slot, by_parameter: Bool, row) -> CANDIDATE => |h, a| {
        query(h, Some(a[0]), true, |p, cache| {
            let items = cache.items(&p, a[1] as usize, a[2] != 0)?;
            // Row zero always reports the length, even when there are no candidates.
            if items.is_empty() && a[3] == 0 {
                return Ok(NativeResult::Values(vec![0, 0, 0]));
            }
            let id = *items.get(a[3] as usize).context("equipment row outside list")?;
            let key = p.data.item_ui_key(id).context("unknown equipment")?;
            // Only transferable dolls can appear in the list outside inventory.
            let quantity = p.party.items.get(key).copied().unwrap_or(1);
            Ok(NativeResult::Values(vec![items.len() as i32, id.into(), quantity.into()]))
        })
    };
    equip::stats(position, projection: PROJECTION) -> gameplay::STATS => |h, a| {
        // Linked battle screens can inspect committed stats without permission to preview a draft.
        query(h, Some(a[0]), a[1] != 0, |p, _| {
            match a[1] {
                0 => return Ok(gameplay::stats(p.current_stats()?)),
                2 => return Ok(gameplay::stats(p.projected_stats(p.member()?)?)),
                _ => {}
            }
            let slot = a[2] as usize;
            let item = operation(p.data, a[3], a[4]).map_err(anyhow::Error::msg)?;
            if let Some(key) = item {
                let who = &p.member()?.character;
                anyhow::ensure!(
                    p.session.items.get(key).is_some_and(|rule| rule.fits_slot(who, slot)),
                    "{key} cannot be equipped by {who} in slot {slot}"
                );
            }
            Ok(gameplay::stats(p.preview_item(slot, item)?))
        })
    };
}
