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
fn operation(data: &MenuData, tag: i32, id: i32) -> Result<Option<&ItemKey>, String> {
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

fn wearer(menu: &Menu, position: usize) -> Result<usize, String> {
    equipment::selected_member(menu.party(), position).map_err(|error| error.to_string())
}

menu_api! {
    equip::apply(position, slot, operation: OPERATION) -> Bool => |h, a| {
        h.require_edit()?;
        h.apply_equipment(a, true)
    };
    equip::can_apply(position, slot, operation: OPERATION) -> Bool => |h, a| {
        h.apply_equipment(a, false)
    };
    equip::optimize(position, thrust: Bool) -> OPTIMIZATION => |h, a| {
        h.require_service(Service::Equip)?;
        let member = wearer(h.menu, a[0] as usize)?;
        h.require_equipment_wearer(&h.menu.party().members[member])?;
        let thrust = a[1] != 0;
        let resources = h.menu.resources.as_ref().unwrap().clone();
        if thrust
            && !equipment::offers_thrust(
                &resources.session,
                &h.menu.party().members[member],
            )
            .map_err(|error| error.to_string())?
        {
            return Err("unavailable equipment optimization".into());
        }
        h.stage_service(Service::Equip)?;
        let result = h.menu.party_mut().optimize_equipment(
            &resources.session,
            &resources.data,
            member,
            thrust,
        );
        match result {
            Ok(changed) => {
                h.menu.party_changed |= changed;
                scalar(changed)
            }
            Err(error) => {
                h.equipment_failure(error)?;
                scalar(2)
            }
        }
    };
}

impl Host<'_> {
    fn require_equipment_wearer(
        &self,
        member: &resonance_events::party::Member,
    ) -> Result<(), String> {
        if let Some(crate::menu::techniques::Context::Battle { actors, .. }) = self.combat
            && !actors.iter().any(|(_, key)| key == &member.character)
        {
            return Err("equipment wearer is not in this battle".into());
        }
        Ok(())
    }

    fn equipment_failure(&mut self, error: anyhow::Error) -> Result<(), String> {
        // A full stack refuses the edit without opening a field popup in
        // battle. Invalid encounter data still fails the transaction.
        if !self.menu.in_battle() {
            self.menu.notice = Some(error.to_string());
        } else if !error.is::<EquipmentInventoryFull>() {
            return Err(error.to_string());
        }
        Ok(())
    }

    fn apply_equipment(&mut self, args: &[i32], commit: bool) -> Reply {
        self.require_service(Service::Equip)?;
        let resources = self.menu.resources.as_ref().unwrap().clone();
        let slot = args[1] as usize;
        equipment::check_slot(&resources.session, self.menu.in_battle(), slot)
            .map_err(|error| error.to_string())?;
        let member = wearer(self.menu, args[0] as usize)?;
        let party = self.menu.party();
        let target = &party.members[member];
        self.require_equipment_wearer(target)?;
        if target.knocked_out() {
            return scalar(false);
        }
        let item = operation(&resources.data, args[2], args[3])?;
        if item.is_none() && slot == EquipmentSlot::Weapon.index() {
            return scalar(false);
        }
        if item == target.equipped(slot) {
            // Confirming a spare copy succeeds without changing the party.
            return scalar(item.is_some_and(|key| party.items.get(key).is_some_and(|n| *n > 0)));
        }
        // A trial uses the same inventory limits and doll transfers without
        // staging a write or spending the encounter's transaction.
        let mut trial;
        let party = if commit {
            self.stage_service(Service::Equip)?;
            self.menu.party_mut()
        } else {
            trial = party.clone();
            &mut trial
        };
        match party.equip_slot(&resources.session, member, slot, item) {
            Ok(changed) => {
                self.menu.party_changed |= commit && changed;
                scalar(changed)
            }
            Err(error) if !commit && error.is::<EquipmentInventoryFull>() => scalar(false),
            Err(error) if !commit => Err(error.to_string()),
            Err(error) => {
                self.equipment_failure(error)?;
                scalar(false)
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::menu_fixture::{fixture, item};
    use resonance_events::input::Button::{Accept, Down};

    fn modified_menu(from: &str, to: &str) -> anyhow::Result<Menu> {
        let catalog = super::super::catalog::tests::controller("equip", from, to)?;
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
