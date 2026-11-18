//! Atomic inventory operations shared by item and equipment menus.
use super::{ItemKey, Party, stats::recover};
use resonance_content::{
    menu_data::{ItemUse, MenuData},
    session::SessionData,
};
use symphonia_constants::EquipmentClass;
use symphonia_constants::EquipmentSlot;
use symphonia_constants::ServiceCue;

#[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
pub struct EncounterModifier {
    pub rate: u8,
    #[serde(deserialize_with = "super::recovery::number")]
    pub remaining: u16,
}
impl EncounterModifier {
    pub const DURATION: u16 = 3600;
}
impl super::Member {
    pub fn knocked_out(&self) -> bool {
        self.hp == 0
    }
    pub fn has_curable_ailment(&self) -> bool {
        !self.knocked_out() && !self.ailments.is_empty()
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
        match kind {
            EquipmentClass::Weapon => EquipmentSlot::Weapon.index(),
            EquipmentClass::Body => EquipmentSlot::Body.index(),
            EquipmentClass::Head => EquipmentSlot::Head.index(),
            EquipmentClass::Arm => EquipmentSlot::Arm.index(),
            EquipmentClass::Accessory => {
                if self.equipment[EquipmentSlot::Accessory1.index()].is_none() {
                    EquipmentSlot::Accessory1.index()
                } else {
                    EquipmentSlot::Accessory2.index()
                }
            }
        }
    }
}

impl Party {
    pub(super) fn contains_member(&self, member: usize) -> bool {
        self.members
            .get(member)
            .is_some_and(|member| self.formation.contains(&member.character))
    }

    /// Improve weapon and armor by their attack/defense values. Accessories
    /// have situational effects, so automatic selection leaves them alone.
    pub fn optimize_equipment(
        &mut self,
        data: &SessionData,
        menus: &MenuData,
        member: usize,
        thrust: bool,
    ) -> Result<bool, String> {
        if self
            .members
            .get(member)
            .ok_or("unknown party member")?
            .knocked_out()
        {
            return Ok(false);
        }
        let mut next = self.clone();
        let mut changed = false;
        for selected in [
            EquipmentSlot::Weapon,
            EquipmentSlot::Body,
            EquipmentSlot::Head,
            EquipmentSlot::Arm,
        ] {
            let slot = selected.index();
            let stat = if selected == EquipmentSlot::Weapon {
                usize::from(thrust)
            } else {
                2
            };
            let wearer = &next.members[member];
            let equipped = wearer.equipment[slot]
                .as_ref()
                .map_or(0, |key| menus.items[key].equipment_stats[stat]);
            let upgrade = next
                .items
                .keys()
                .filter(|key| {
                    data.items[*key].fits_slot(&wearer.character, slot)
                        && menus.items[*key].equipment_stats[stat] > equipped
                })
                .min_by_key(|key| {
                    (
                        std::cmp::Reverse(menus.items[*key].equipment_stats[stat]),
                        menus.items[*key].sort_priority(),
                    )
                })
                .cloned();
            if let Some(key) = upgrade {
                changed |= next.equip_slot(data, member, slot, Some(&key))?;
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
    ) -> Result<bool, String> {
        let target = self.members.get(member).ok_or("unknown party member")?;
        let old = target
            .equipment
            .get(slot)
            .ok_or("unknown equipment slot")?
            .clone();
        if old.as_ref() == id {
            return Ok(false);
        }
        if let Some(id) = id {
            let item = data.items.get(id).ok_or("unknown item")?;
            if !item.fits_slot(&target.character, slot)
                || self.items.get(id).copied().unwrap_or(0) == 0
            {
                return Ok(false);
            }
        }
        if let Some(old) = &old {
            let item = data.items.get(old).ok_or("unknown equipped item")?;
            if self.items.get(old).copied().unwrap_or(0) >= self.item_limit(item) {
                return Err("There is no room in the inventory for the equipped item.".into());
            }
        }
        let mut next = self.clone();
        if let Some(id) = id {
            if !next.change_item(data, id, -1)? {
                return Err("equipped item is no longer in the inventory".into());
            }
        }
        if let Some(old) = &old {
            if !next.change_item(data, old, 1)? {
                return Err("equipped item cannot be returned to the inventory".into());
            }
        }
        let character = &mut next.members[member];
        character.equipment[slot] = id.cloned();
        if let Some(rules) = &character.rules {
            for item in character.equipment.iter().flatten() {
                if !rules.items.contains_key(item) {
                    return Err(format!(
                        "equipment properties were not prepared for item {item}"
                    ));
                }
            }
        }
        character.clamp_vitals();
        *self = next;
        Ok(true)
    }

    /// Native script writes retain retail inventory order; menu swaps remain atomic.
    pub(crate) fn equip_from_script(
        &mut self,
        data: &SessionData,
        member: usize,
        id: &ItemKey,
    ) -> Result<(), String> {
        let item = data.items.get(id).ok_or("unknown item")?;
        let character = self.members.get(member).ok_or("unknown party member")?;
        if self.items.get(id).copied().unwrap_or(0) == 0
            || !item.allowed_characters.contains(&character.character)
        {
            return Ok(());
        }
        let Some(slot) = item
            .equipment_kind
            .map(|kind| character.preferred_equipment_slot(kind))
        else {
            return Ok(());
        };
        let old = character.equipment[slot].clone();
        if item.equipment_kind == Some(EquipmentClass::Accessory) {
            self.change_item(data, id, -1)?;
            if let Some(old) = &old {
                self.change_item(data, old, 1)?;
            }
        } else {
            if old.is_some() {
                self.change_item(data, id, 1)?;
            }
            self.change_item(data, id, -1)?;
        }
        self.members[member].equipment[slot] = Some(id.clone());
        self.members[member].clamp_vitals();
        Ok(())
    }
    pub(crate) fn unequip_from_script(
        &mut self,
        data: &SessionData,
        member: usize,
        slot: usize,
    ) -> Result<(), String> {
        let old = self
            .members
            .get(member)
            .and_then(|m| m.equipment.get(slot))
            .ok_or("unknown equipment slot")?
            .clone();
        if let Some(old) = &old {
            self.change_item(data, old, 1)?;
        }
        self.members[member].equipment[slot] = None;
        self.members[member].clamp_vitals();
        Ok(())
    }

    pub fn can_use_group_item(&self, menus: &MenuData, id: &ItemKey) -> bool {
        let Some(ItemUse::Recover {
            hp,
            tp,
            party: true,
        }) = menus.items.get(id).and_then(|item| item.field_use)
        else {
            return false;
        };
        // Eligibility counts missing vitals even on knocked-out members; applying
        // recovery skips them. Lloyd's condition gates the group action itself.
        menus
            .group_item_gate
            .as_ref()
            .is_none_or(|key| self.member(key).is_some_and(|member| !member.knocked_out()))
            && self.formation.iter().any(|id| {
                let member = self.member(id).expect("validated formation");
                let stats = member.stats(menus);
                hp != 0 && member.hp != stats.hp || tp != 0 && member.tp != stats.tp
            })
    }

    pub fn use_item(
        &mut self,
        data: &SessionData,
        menus: &MenuData,
        id: &ItemKey,
        member: usize,
    ) -> Result<Option<ServiceCue>, String> {
        if !self.contains_member(member) {
            return Err("item target is not in the party".into());
        }
        if self.items.get(id).copied().unwrap_or(0) == 0 {
            return Ok(None);
        }
        data.items.get(id).ok_or("unknown inventory item")?;
        let Some(action) = menus.items.get(id).ok_or("unknown item")?.field_use else {
            return Ok(None);
        };
        let group = matches!(action, ItemUse::Recover { party: true, .. });
        if group && !self.can_use_group_item(menus, id) {
            return Ok(None);
        }
        let targets = match action {
            ItemUse::Recover { party: true, .. } => self
                .formation
                .iter()
                .map(|id| self.member_index(id).expect("validated formation"))
                .collect(),
            _ => vec![member],
        };
        let mut changed = group;
        let mut cue = ServiceCue::Recovery;
        if let ItemUse::EncounterRate { rate } = action {
            self.encounter_modifier = Some(EncounterModifier {
                rate,
                remaining: EncounterModifier::DURATION,
            });
            changed = true;
            cue = ServiceCue::Remedy;
        }
        for index in targets {
            let member = &mut self.members[index];
            let stats = member.stats(menus);
            let dead = member.knocked_out();
            match action {
                ItemUse::Recover { hp, tp, .. } if !dead => {
                    changed |= recover(&mut member.hp, stats.hp, hp.into());
                    changed |= recover(&mut member.tp, stats.tp, tp.into());
                }
                ItemUse::Revive if member.revive(30) => {
                    recover(&mut member.tp, stats.tp, 15);
                    changed = true;
                    cue = ServiceCue::Remedy;
                }
                ItemUse::Cure if member.has_curable_ailment() => {
                    member.ailments = Default::default();
                    changed = true;
                    cue = ServiceCue::Remedy;
                }
                ItemUse::Herb {
                    stat,
                    amount,
                    percent,
                } if !dead => {
                    let value = member
                        .base_stats
                        .get_mut(stat)
                        .ok_or("unknown growth statistic")?;
                    let gain = if percent {
                        u32::from(*value) * u32::from(amount) / 100
                    } else {
                        u32::from(amount)
                    };
                    let next = (u32::from(*value) + gain).min(match stat {
                        0 => 9999,
                        1 => 999,
                        2 | 3 => 30000,
                        _ => 9990,
                    }) as u16;
                    changed |= next != *value;
                    *value = next;
                }
                _ => {}
            }
        }
        if changed {
            self.change_item(data, id, -1)?;
        }
        Ok(changed.then_some(cue))
    }

    pub fn transform_item(
        &mut self,
        data: &SessionData,
        menus: &MenuData,
        bottle: &ItemKey,
        id: &ItemKey,
    ) -> Result<bool, String> {
        let target = menus
            .items
            .get(id)
            .ok_or("unknown item")?
            .transforms_to
            .as_ref();
        let Some(target) = target else {
            return Ok(false);
        };
        if !matches!(
            menus.items.get(bottle).and_then(|i| i.field_use),
            Some(ItemUse::Transform)
        ) || self.items.get(bottle).copied().unwrap_or(0) == 0
            || self.items.get(id).copied().unwrap_or(0) == 0
        {
            return Ok(false);
        }
        if id == bottle || target == bottle || target == id {
            return Ok(false);
        }
        for item in [bottle, id, target] {
            data.items.get(item).ok_or("unknown inventory item")?;
        }
        if self.items.get(target).copied().unwrap_or(0) >= self.item_limit(&data.items[target]) {
            return Ok(false);
        }
        self.change_item(data, bottle, -1)?;
        self.change_item(data, id, -1)?;
        self.change_item(data, target, 1)?;
        Ok(true)
    }
}
