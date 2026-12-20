//! Equipment queries and transactions for the field party or the encounter's draft.
use super::*;
use crate::menu::equipment;
use resonance_content::{items::Key as ItemKey, menu_data::MenuData};
use resonance_events::party::EquipmentInventoryFull;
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

menu_api! {
    equip::apply(position: usize, slot: usize, operation: [OPERATION]) -> Bool => |h = editing()| {
        h.wear(position, slot, operation, true)
    };
    equip::can_apply(position: usize, slot: usize, operation: [OPERATION]) -> Bool => |h| {
        h.wear(position, slot, operation, false)
    };
    equip::optimize(position: usize, thrust: Bool) -> OPTIMIZATION => |h| {
        h.require_service(Service::Equip)?;
        let member = h.wearer(position)?;
        let session = h.menu.resources.as_ref().unwrap().session.clone();
        let target = &h.menu.party().members[member];
        reject!(thrust && !equipment::offers_thrust(&session, target).script()?,
            "unavailable equipment optimization");
        let party = h.stage_service(Service::Equip)?.party_mut();
        let result = party.optimize_equipment(&session, member, thrust);
        h.equipment_result(result, true, 2)
    };
}

impl Host<'_> {
    fn wearer(&self, position: usize) -> Reply<usize> {
        let party = self.menu.party();
        let member = equipment::selected_member(party, position).script()?;
        if let Some(combat) = self.combat
            && combat.actor(&party.members[member].character).is_none()
        {
            return Err("equipment wearer is not in this battle".into());
        }
        Ok(member)
    }

    // Trials check the same inventory limits and doll transfers as commits
    // without consuming the pending battle edit or publishing a notice.
    fn wear(&mut self, position: usize, slot: usize, op: &[i32], commit: bool) -> Reply {
        self.require_service(Service::Equip)?;
        let session = self.menu.resources.as_ref().unwrap().session.clone();
        equipment::check_slot(&session, self.menu.in_battle(), slot).script()?;
        let member = self.wearer(position)?;
        let party = self.menu.party();
        let target = &party.members[member];
        reject!(target.knocked_out());
        let item = operation(&session.rules, op[0], op[1])?;
        reject!(item.is_none() && slot == EquipmentSlot::Weapon.index());
        if item == target.equipped(slot) {
            // Confirming a spare copy succeeds without changing the party.
            return scalar(item.is_some_and(|key| party.item_count(key) != 0));
        }
        let mut trial;
        let party = if commit {
            self.stage_service(Service::Equip)?.party_mut()
        } else {
            trial = party.clone();
            &mut trial
        };
        let result = party.equip_slot(&session, member, slot, item);
        self.equipment_result(result, commit, 0)
    }

    fn equipment_result(
        &mut self,
        result: anyhow::Result<bool>,
        commit: bool,
        rejected: i32,
    ) -> Reply {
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

    #[test]
    fn failed_layout_after_an_equipment_change_restores_the_original_party() -> anyhow::Result<()> {
        // Only the layout after a successful Confirm returns to slot selection.
        let catalog = test_controller(
            "equip",
            "page::paint();",
            r#"page::paint();
            if ui::context().tick > 0 && equip_state::focus == Focus::Slots {
                game::paint::frame(0.0, 0.0, -1.0, 32.0, false, false, game::paint::WindowStyle::Normal);
            }"#,
        )?;
        let (mut session, mut party) = fixture();
        let data = crate::menu_fixture::rules_mut(&mut session);
        // Sort by attack reverses the alphabetical list and changes the preview.
        data.items.get_mut(&item(2)).unwrap().equipment_stats[0] = 77;
        party.members[1].hp = 0;
        party.items = [(item(1), 1), (item(2), 1)].into();
        let mut menu = field_menu(Page::Equip, (session, party), Some(Arc::new(catalog)));
        menu.prime_page()?;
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
