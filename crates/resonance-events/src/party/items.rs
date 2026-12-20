//! Atomic inventory operations shared by item and equipment menus.
use super::{ItemKey, Member, Party, PartyData, stats::recover};
use crate::prelude::*;
use anyhow::bail;
use resonance_content::{
    menu_data::{ItemUse, MenuData},
    session::{NARIKIRI_SLOT, SessionData},
};
use symphonia_constants::{EquipmentClass, EquipmentSlot, ServiceCue};

#[derive(Debug)]
pub struct EquipmentInventoryFull;

impl std::fmt::Display for EquipmentInventoryFull {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("There is no room in the inventory for the equipped item.")
    }
}

impl std::error::Error for EquipmentInventoryFull {}

#[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
pub struct EncounterModifier {
    pub rate: u8,
    #[serde(deserialize_with = "super::recovery::number")]
    pub remaining: u16,
}
impl EncounterModifier {
    pub const DURATION: u16 = 3600;
}
impl Member {
    /// Weapon and shield, in model attachment order. A battle form hides these
    /// items but leaves them available for transfers and story scenes.
    pub fn carried_items(&self) -> [Option<&ItemKey>; 2] {
        [EquipmentSlot::Weapon, EquipmentSlot::Arm]
            .map(|slot| self.equipment[slot.index()].as_ref())
    }

    pub fn equipped(&self, slot: usize) -> Option<&ItemKey> {
        if slot == NARIKIRI_SLOT {
            self.doll.as_ref().map(|d| &d.item)
        } else {
            self.equipment.get(slot)?.as_ref()
        }
    }

    pub fn knocked_out(&self) -> bool {
        self.hp == 0
    }
    pub fn has_curable_ailment(&self) -> bool {
        !self.knocked_out() && !self.ailments.is_empty()
    }

    pub(super) fn cure(&mut self) -> bool {
        if !self.has_curable_ailment() {
            return false;
        }
        self.ailments = Default::default();
        true
    }

    pub fn can_lead_field(&self) -> bool {
        !self.knocked_out() && !self.ailments.petrified
    }

    pub(super) fn revive(&mut self, percent: u16) -> bool {
        let maximum = self.maximum_vitals()[0];
        if !self.knocked_out() || maximum == 0 {
            return false;
        }
        self.hp = ((u32::from(maximum) * u32::from(percent) / 100) as u16).max(1);
        self.ailments = Default::default();
        true
    }

    /// Items choose the empty accessory slot first; the Equip page chooses
    /// either accessory explicitly.
    pub fn preferred_equipment_slot(&self, kind: EquipmentClass) -> usize {
        use EquipmentClass::*;
        match kind {
            Narikiri => NARIKIRI_SLOT,
            Weapon => EquipmentSlot::Weapon.index(),
            Body => EquipmentSlot::Body.index(),
            Head => EquipmentSlot::Head.index(),
            Arm => EquipmentSlot::Arm.index(),
            Accessory if self.equipment[EquipmentSlot::Accessory1.index()].is_none() => {
                EquipmentSlot::Accessory1.index()
            }
            Accessory => EquipmentSlot::Accessory2.index(),
        }
    }
}

/// Imported events equip from stock. Authored field scripts may also request
/// a doll currently assigned to a character outside the active formation.
#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum EquipSource {
    Scenario,
    Authored,
    /// Applying stock from Items confirms an already-equipped selection.
    Items,
}

impl PartyData {
    pub fn item_count(&self, id: &ItemKey) -> u8 {
        self.items.get(id).copied().unwrap_or(0)
    }

    pub fn wears_doll(&self, id: &ItemKey) -> bool {
        self.members
            .iter()
            .any(|m| m.equipped(NARIKIRI_SLOT) == Some(id))
    }

    /// Cooking and crafting debit existing stacks without adding recent discoveries.
    pub(super) fn consume(&mut self, id: &ItemKey, amount: u8) -> bool {
        let Some(count) = self.items.get_mut(id) else {
            return false;
        };
        *count -= amount;
        if *count == 0 {
            self.items.remove(id);
        }
        true
    }

    pub fn change_item(
        &mut self,
        data: &SessionData,
        id: &ItemKey,
        delta: i32,
    ) -> Result<bool, String> {
        let item = data.rules.items.get(id).map_err(|_| "unknown item")?;
        let previous = self.item_count(id);
        let limit = self.item_limit(item);
        if delta > 0 && (previous == limit || self.wears_doll(id)) || delta <= 0 && previous == 0 {
            return Ok(false);
        }
        let count = i32::from(previous)
            .saturating_add(delta)
            .clamp(0, i32::from(limit)) as u8;
        if delta <= 0 {
            self.consume(id, previous - count);
        } else {
            self.items.insert(id.clone(), count);
            self.found_items.insert(id.clone());
            self.recent_items.retain(|old| old != id);
            self.recent_items.insert(0, id.clone());
            self.recent_items.truncate(32);
        }
        Ok(true)
    }

    pub fn preview_loadout(
        &self,
        character: usize,
        slot: usize,
        id: Option<&ItemKey>,
    ) -> super::Member {
        let member = &self.members[character];
        if member.equipped(slot) == id {
            return member.clone();
        }
        if slot != NARIKIRI_SLOT {
            return member.with_equipment(slot, id);
        }
        let mut preview = member.clone();
        preview.doll = id.and_then(|key| self.preview_doll(member, key));
        preview
    }

    pub(super) fn contains_member(&self, member: usize) -> bool {
        self.members
            .get(member)
            .is_some_and(|member| self.formation.contains(&member.character))
    }

    /// Group items and spells apply in formation order, including reserves.
    /// Every eligible target gets a turn even after the first success.
    pub(super) fn apply_to_targets(
        &mut self,
        target: usize,
        group: bool,
        mut apply: impl FnMut(&mut Member) -> bool,
    ) -> Result<bool, String> {
        if !group {
            return Ok(apply(&mut self.members[target]));
        }
        let mut changed = false;
        for key in &self.formation {
            let i = self.member_index(key)?;
            changed |= apply(&mut self.members[i]);
        }
        Ok(changed)
    }

    pub fn can_use_group_item(&self, menus: &MenuData, id: &ItemKey) -> bool {
        let action = menus
            .items
            .get(id)
            .ok()
            .and_then(|item| item.field_action());
        let Some(ItemUse::Recover {
            hp,
            tp,
            party: true,
        }) = action
        else {
            return false;
        };
        // Eligibility counts missing vitals even on knocked-out members; applying
        // recovery skips them. Lloyd's condition gates the group action itself.
        let gate = menus.group_item_gate.as_ref();
        gate.is_none_or(|key| self.member(key).is_some_and(|m| !m.knocked_out()))
            && self.formation.iter().any(|id| {
                let member = self.member(id).expect("validated formation");
                let [max_hp, max_tp] = member.vitals_with_rules(Some(menus));
                hp != 0 && member.hp != max_hp || tp != 0 && member.tp != max_tp
            })
    }
}

// Trial swaps, transfers and automatic upgrades stage the same party handle.
// Checks read shared records until the first change to the loadout.
impl Party {
    pub(crate) fn equip(
        &mut self,
        data: &SessionData,
        member: usize,
        id: &ItemKey,
        source: EquipSource,
    ) -> anyhow::Result<bool> {
        let item = data.rules.items.get(id).context("unknown item")?;
        let wearer = self.members.get(member).context("unknown party member")?;
        let Some(kind) = item.equipment_kind() else {
            return Ok(false);
        };
        if source == EquipSource::Scenario && self.item_count(id) == 0 {
            return Ok(false);
        }
        let slot = wearer.preferred_equipment_slot(kind);
        if source == EquipSource::Items && wearer.equipped(slot) == Some(id) {
            return Ok(true);
        }
        self.equip_slot(data, member, slot, Some(id))
    }

    /// Improve weapon and armor by their attack/defense values. Accessories
    /// have situational effects, so automatic selection leaves them alone.
    pub fn optimize_equipment(
        &mut self,
        data: &SessionData,
        member: usize,
        thrust: bool,
    ) -> anyhow::Result<bool> {
        let menus = &data.rules;
        if self
            .members
            .get(member)
            .context("unknown party member")?
            .knocked_out()
        {
            return Ok(false);
        }
        let mut next = self.clone();
        let mut changed = false;
        use EquipmentSlot::*;
        for (selected, stat) in [
            (Weapon, usize::from(thrust)),
            (Body, 2),
            (Head, 2),
            (Arm, 2),
        ] {
            let slot = selected.index();
            let wearer = &next.members[member];
            let value = |key: &ItemKey| menus.items[key].equipment_stats[stat];
            let equipped = wearer.equipment[slot].as_ref().map_or(0, value);
            let upgrade = next
                .items
                .keys()
                .filter(|key| {
                    menus.items[*key].fits_slot(&wearer.character, slot) && value(key) > equipped
                })
                .min_by_key(|key| (std::cmp::Reverse(value(key)), menus.item_priority(key)))
                .cloned();
            if let Some(key) = upgrade {
                changed |= next.replace_equipment(data, member, slot, Some(&key))?;
            }
        }
        if changed {
            *self = next;
        }
        Ok(changed)
    }

    pub fn equip_slot(
        &mut self,
        data: &SessionData,
        member: usize,
        slot: usize,
        id: Option<&ItemKey>,
    ) -> anyhow::Result<bool> {
        let mut next = self.clone();
        let changed = next.replace_equipment(data, member, slot, id)?;
        if changed {
            *self = next;
        }
        Ok(changed)
    }

    /// Apply an exchange to a candidate party. Multi-slot upgrades and doll
    /// transfers share that candidate and commit only after every swap succeeds.
    fn replace_equipment(
        &mut self,
        data: &SessionData,
        member: usize,
        slot: usize,
        id: Option<&ItemKey>,
    ) -> anyhow::Result<bool> {
        let target = self.members.get(member).context("unknown party member")?;
        (slot <= NARIKIRI_SLOT).require("unknown equipment slot")?;
        let old = target.equipped(slot).cloned();
        let transfer = id
            .filter(|_| slot == NARIKIRI_SLOT)
            .and_then(|id| self.absent_doll_wearer(id));
        if old.as_ref() == id {
            return Ok(false);
        }
        if let Some(id) = id {
            let item = data.rules.items.get(id).context("unknown item")?;
            if !item.fits_slot(&target.character, slot)
                || transfer.is_none() && self.item_count(id) == 0
            {
                return Ok(false);
            }
        }
        if let Some(old) = &old {
            let item = data.rules.items.get(old).context("unknown equipped item")?;
            if self.item_count(old) >= self.item_limit(item) {
                bail!(EquipmentInventoryFull);
            }
        }
        if let Some(source) = transfer {
            self.replace_equipment(data, source, slot, None)?;
        }
        if let Some(id) = id
            && !self.change_item(data, id, -1).runtime()?
        {
            bail!("equipped item is no longer in the inventory");
        }
        if slot == NARIKIRI_SLOT {
            self.swap_doll(data, member, id)?;
        } else {
            self.members[member].equipment[slot] = id.cloned();
        }
        if let Some(old) = &old
            && !self.change_item(data, old, 1).runtime()?
        {
            bail!("equipped item cannot be returned to the inventory");
        }
        let character = &mut self.members[member];
        if let Some(rules) = &character.rules {
            for item in character.equipment.iter().flatten() {
                if !rules.items.contains_key(item) {
                    bail!("equipment properties were not prepared for item {item}");
                }
            }
        }
        character.clamp_vitals();
        Ok(true)
    }

    pub fn use_item(
        &mut self,
        data: &SessionData,
        id: &ItemKey,
        member: usize,
    ) -> Result<Option<ServiceCue>, String> {
        let menus = &data.rules;
        if !self.contains_member(member) {
            return Err("item target is not in the party".into());
        }
        if self.item_count(id) == 0 {
            return Ok(None);
        }
        let item = menus.items.get(id).map_err(|_| "unknown inventory item")?;
        if item.view.is_some() {
            return Ok(None);
        }
        let Some(action) = item.field_action() else {
            if self.members[member].knocked_out() {
                return Ok(None);
            }
            return self
                .equip(data, member, id, EquipSource::Items)
                .map(|worn| worn.then_some(ServiceCue::Confirm))
                .script();
        };
        let target = &mut self.members[member];
        let (changed, cue) = match action {
            ItemUse::Recover { hp, tp, party } => {
                if party && !self.can_use_group_item(menus, id) {
                    return Ok(None);
                }
                let changed = self.apply_to_targets(member, party, |m| {
                    if m.knocked_out() {
                        return false;
                    }
                    let [max_hp, max_tp] = m.vitals_with_rules(Some(menus));
                    let healed = recover(&mut m.hp, max_hp, hp.into());
                    recover(&mut m.tp, max_tp, tp.into()) || healed
                })?;
                // Eligible group recovery consumes an item even when the only
                // missing vitals belong to a knocked-out member.
                (party || changed, ServiceCue::Recovery)
            }
            ItemUse::Revive if target.revive(30) => {
                let tp = target.vitals_with_rules(Some(menus))[1];
                recover(&mut target.tp, tp, 15);
                (true, ServiceCue::Remedy)
            }
            ItemUse::Cure => (target.cure(), ServiceCue::Remedy),
            ItemUse::Herb {
                stat,
                amount,
                percent,
            } if !target.knocked_out() => {
                let amount = stat.units(amount, percent);
                let stat = stat as usize;
                let value = &mut target.base_stats[stat];
                let gain = if percent {
                    u32::from(*value) * u32::from(amount) / 100
                } else {
                    u32::from(amount)
                };
                let cap = [9999, 999, 30000, 30000, 9990, 9990, 9990][stat];
                let next = (u32::from(*value) + gain).min(cap) as u16;
                (std::mem::replace(value, next) != next, ServiceCue::Recovery)
            }
            ItemUse::EncounterRate { aura } => {
                self.encounter_modifier = Some(EncounterModifier {
                    rate: aura as u8,
                    remaining: EncounterModifier::DURATION,
                });
                (true, ServiceCue::Remedy)
            }
            _ => return Ok(None),
        };
        if changed {
            self.change_item(data, id, -1)?;
        }
        Ok(changed.then_some(cue))
    }

    pub fn transform_item(
        &mut self,
        data: &SessionData,
        bottle: &ItemKey,
        id: &ItemKey,
    ) -> Result<bool, String> {
        let menus = &data.rules;
        let item = menus.items.get(id).map_err(|_| "unknown item")?;
        let Some(target) = &item.transforms_to else {
            return Ok(false);
        };
        let use_bottle = menus.items.get(bottle).ok().and_then(|i| i.field_action());
        if !matches!(use_bottle, Some(ItemUse::Transform))
            || self.item_count(bottle) == 0
            || self.item_count(id) == 0
            || id == bottle
            || target == bottle
            || target == id
        {
            return Ok(false);
        }
        let result = menus
            .items
            .get(target)
            .map_err(|_| "unknown inventory item")?;
        if self.item_count(target) >= self.item_limit(result) {
            return Ok(false);
        }
        self.change_item(data, bottle, -1)?;
        self.change_item(data, id, -1)?;
        self.change_item(data, target, 1)?;
        Ok(true)
    }
}
