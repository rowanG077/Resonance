//! Equipment queries and transactions for the field party or the encounter's draft.
use super::*;
use crate::menu::equipment;
use resonance_content::{items::Key as ItemKey, menu_data::MenuData};
use resonance_events::party::{EquipmentInventoryFull, Party};
use symphonia_constants::EquipmentSlot;

mod queries;
pub(super) use queries::{Cache, reads};

const OPERATION: Type = variants!("game::equip::Operation", Wear(I32) = 0, Remove = 1);

// The VM checks the variant and its padding. Resolve the item against this
// call's catalogue so a stale or empty handle cannot request removal.
fn operation(data: &MenuData, tag: i32, id: i32) -> Reply<Option<&ItemKey>> {
    match tag {
        0 => items::item_key(data, id).map(Some),
        1 => Ok(None),
        _ => Err("invalid equipment operation".into()),
    }
}

const OPTIMIZATION: Type = variants! {
    "game::equip::Optimization",
    Unchanged = 0, Changed = 1, Rejected = 2,
};

enum Change<'a> {
    Wear {
        slot: usize,
        operation: &'a [i32],
        commit: bool,
    },
    Optimize(bool),
}

menu_api! {
    equip::apply(position: usize, slot: usize, operation: [OPERATION]) -> Bool => |h| {
        h.require_edit()?;
        h.equipment_change(position, Change::Wear { slot, operation, commit: true })
    };
    equip::can_apply(position: usize, slot: usize, operation: [OPERATION]) -> Bool => |h| {
        h.equipment_change(position, Change::Wear { slot, operation, commit: false })
    };
    equip::optimize(position: usize, thrust: Bool) -> OPTIMIZATION => |h| {
        h.equipment_change(position, Change::Optimize(thrust))
    };
}

impl Host<'_> {
    // All operations validate the live wearer and consume the same draft
    // transaction. A trial works on a private copy and never spends it.
    fn equipment_change(&mut self, position: usize, change: Change<'_>) -> Reply {
        self.require_service(Service::Equip)?;
        let resources = self.menu.resources.as_ref().unwrap().clone();
        let data = &resources.data;
        let session = &resources.session;
        if let Change::Wear { slot, .. } = change {
            equipment::check_slot(session, self.menu.in_battle(), slot).script()?;
        }
        let party = self.menu.party();
        let member = equipment::selected_member(party, position).script()?;
        let target = &party.members[member];
        if let Some(crate::menu::techniques::Context::Battle { actors, .. }) = self.combat
            && !actors.iter().any(|(_, key)| key == &target.character)
        {
            return Err("equipment wearer is not in this battle".into());
        }
        let commit = !matches!(change, Change::Wear { commit: false, .. });
        let rejected = match change {
            Change::Optimize(_) => 2,
            Change::Wear { .. } => 0,
        };
        let result = match change {
            Change::Optimize(thrust) => {
                let allowed = !thrust || equipment::offers_thrust(session, target).script()?;
                reject!(!allowed, "unavailable equipment optimization");
                let menu = self.stage_service(Service::Equip)?;
                menu.party_mut()
                    .optimize_equipment(session, data, member, thrust)
            }
            Change::Wear {
                slot,
                operation: op,
                ..
            } => {
                reject!(target.knocked_out());
                let item = operation(data, op[0], op[1])?;
                reject!(item.is_none() && slot == EquipmentSlot::Weapon.index());
                if item == target.equipped(slot) {
                    // Confirming a spare copy succeeds without changing the party.
                    let spare = item.and_then(|k| party.items.get(k));
                    return scalar(spare.is_some_and(|n| *n > 0));
                }
                // Trials use the same inventory limits and doll transfers.
                let mut trial: Party;
                let candidate = if commit {
                    self.stage_service(Service::Equip)?.party_mut()
                } else {
                    trial = party.clone();
                    &mut trial
                };
                candidate.equip_slot(session, member, slot, item)
            }
        };
        match result {
            Ok(changed) => {
                self.menu.party_changed |= commit && changed;
                scalar(changed)
            }
            // A full stack refuses the edit without opening a field popup in
            // battle. Invalid encounter data still fails the transaction.
            Err(error) if commit && !self.menu.in_battle() => {
                self.menu.notice = Some(error.to_string());
                scalar(rejected)
            }
            Err(error) if error.is::<EquipmentInventoryFull>() => scalar(rejected),
            Err(error) => Err(error.to_string()),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::menu_fixture::{fixture, item};
    use resonance_events::input::Button::{Accept, Down};

    fn modified_menu(from: &str, to: &str) -> anyhow::Result<Menu> {
        let catalog = test_controller("equip", from, to)?;
        equip_menu(Arc::new(catalog))
    }

    fn equip_menu(catalog: Arc<Catalog>) -> anyhow::Result<Menu> {
        let (session, mut data, mut party) = fixture();
        // Sort by attack reverses the alphabetical list and changes the preview.
        data.items.get_mut(&item(2)).unwrap().equipment_stats[0] = 77;
        party.members[1].hp = 0;
        party.items = [(item(1), 1), (item(2), 1)].into();
        let mut menu = field_menu(Page::Equip, (session, data, party), Some(catalog));
        menu.prime_page()?;
        Ok(menu)
    }

    #[test]
    fn failed_layout_after_an_equipment_change_restores_the_original_party() -> anyhow::Result<()> {
        // Only the layout after a successful Confirm returns to slot selection.
        let mut menu = modified_menu(
            "page::paint();",
            r#"page::paint();
            if ui::context().tick > 0 && equip_state::focus == Focus::Slots {
                game::paint::frame(0.0, 0.0, -1.0, 32.0, false, false, game::paint::WindowStyle::Normal);
            }"#,
        )?;
        let original = serde_json::to_value(menu.party())?;
        assert_eq!(menu.step(press(Accept)), Some(ServiceCue::Confirm.raw()));
        assert_eq!(menu.step(press(Down)), Some(ServiceCue::Navigate.raw()));
        assert_eq!(menu.step(press(Accept)), Some(ServiceCue::Error.raw()));
        assert!(menu.take_failure().is_some());
        assert_eq!(serde_json::to_value(menu.party())?, original);
        assert!(!menu.party_changed);
        Ok(())
    }
}
