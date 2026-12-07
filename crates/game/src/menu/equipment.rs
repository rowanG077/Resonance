use super::{Roster, stats::equipped_stats};
use anyhow::{Context, Result, ensure};
use resonance_battle::Actor;
use resonance_content::items::Key as ItemKey;
use resonance_content::menu_data::{self, MenuData};
use resonance_content::session::{NARIKIRI_SLOT, SessionData};
use resonance_events::ScriptResult;
use resonance_events::party::{Member, Party, Stats};
use symphonia_constants::EquipmentSlot;

pub fn has_battle_forms(session: &SessionData) -> bool {
    session
        .rules
        .items
        .values()
        .any(|item| item.properties.battle_form.is_some())
}

pub fn has_distinct_thrust(item: &menu_data::Item) -> bool {
    let [slash, thrust, ..] = item.equipment_stats;
    thrust != 0 && thrust != slash
}

/// The two optimization choices only apply to the dual-sword role. A mod
/// can replace the character's key while keeping the original role.
pub fn offers_thrust(session: &SessionData, member: &Member) -> Result<bool> {
    let library = &session.namespace;
    let role = library
        .catalogue::<resonance_content::characters::Entry>()?
        .get(&member.character)?
        .native_role;
    Ok(role == Some(resonance_content::overworld::PartyCharacter::Lloyd))
}

/// The field menu can change forms. A prepared encounter keeps its original form.
pub fn slot_count(session: &SessionData, battle: bool) -> usize {
    NARIKIRI_SLOT + usize::from(!battle && has_battle_forms(session))
}

pub(super) fn check_slot(session: &SessionData, battle: bool, slot: usize) -> Result<()> {
    // Ordinary slots never need to scan the item catalogue for battle forms.
    ensure!(
        slot < NARIKIRI_SLOT || slot < slot_count(session, battle),
        "unavailable equipment slot"
    );
    Ok(())
}

pub(super) fn selected_member(party: &Party, character: usize) -> Result<usize> {
    let owner = party
        .formation
        .get(character)
        .context("equipment page character is absent")?;
    party.member_index(owner).runtime()
}

impl<'a> Roster<'a> {
    fn equipped_actor(self, member: &Member) -> Option<(&'a Party, &'a Actor)> {
        let combat = self.combat?;
        let actor = combat.actor(&member.character)?;
        Some((combat.committed, combat.battle.actors().get(actor.index())?))
    }

    pub fn member(&self) -> Result<&'a Member> {
        Ok(&self.party.members[self.equipment_member_index()?])
    }

    pub(super) fn eligible(&self) -> Result<bool> {
        let member = self.member()?;
        Ok(!member.knocked_out() && (!self.battle() || self.equipped_actor(member).is_some()))
    }

    pub fn current_member(&self) -> Result<&'a Member> {
        let member = self.member()?;
        if let Some((committed, _)) = self.equipped_actor(member) {
            return committed
                .member(&member.character)
                .context("missing committed equipment owner");
        }
        Ok(member)
    }

    pub fn current_stats(&self) -> Result<Stats> {
        let member = self.current_member()?;
        Ok(match self.equipped_actor(member) {
            Some((_, actor)) => equipped_stats(self.data(), member, &actor.equipment),
            None => self.stats().member(self.data(), member),
        })
    }

    pub fn preview_stats(&self, slot: usize, item: u16) -> Result<Stats> {
        let item = match item {
            0 => None,
            id => {
                let key = self.data().item_ui_key(id);
                Some(key.context("selected equipment is unavailable")?)
            }
        };
        self.preview_item(slot, item)
    }

    pub(super) fn preview_item(&self, slot: usize, item: Option<&ItemKey>) -> Result<Stats> {
        check_slot(self.session, self.battle(), slot)?;
        let preview = self
            .party
            .preview_loadout(self.equipment_member_index()?, slot, item);
        self.projected_stats(&preview)
    }

    pub(super) fn projected_stats(&self, member: &Member) -> Result<Stats> {
        match self.equipped_actor(member) {
            Some((committed, _)) => {
                let loadout =
                    self.stats()
                        .battle_loadout(self.session, member, &committed.formation)?;
                Ok(equipped_stats(self.data(), member, &loadout.attributes))
            }
            _ => Ok(self.stats().member(self.data(), member)),
        }
    }

    pub fn equipment_member_index(&self) -> Result<usize> {
        selected_member(self.party, self.character)
    }

    pub fn items(&self, slot: usize, by_parameter: bool) -> Result<Vec<u16>> {
        check_slot(self.session, self.battle(), slot)?;
        let member = self.equipment_member_index()?;
        Ok(equipment_items_for(
            self.party,
            self.data(),
            member,
            slot,
            by_parameter,
        ))
    }
}

pub fn equipment_items_for(
    party: &Party,
    data: &MenuData,
    member: usize,
    slot: usize,
    by_parameter: bool,
) -> Vec<u16> {
    let Some(wearer) = party.members.get(member) else {
        return Vec::new();
    };
    let dolls = party.transferable_dolls().map(|(key, _)| key);
    let candidates = party.items.keys().chain(dolls);
    let mut items: Vec<_> = candidates
        .filter_map(|key| {
            let rule = data.items.get(key)?;
            rule.fits_slot(&wearer.character, slot)
                .then(|| data.item_ui_handle(key).ok())?
        })
        .collect();
    let stat = if slot == EquipmentSlot::Weapon.index() {
        0
    } else {
        2
    };
    super::items::sort(data, &mut items, "listed equipment", |item| {
        let bonus = std::cmp::Reverse(item.equipment_stats[stat]);
        (
            by_parameter.then_some(bonus),
            (!by_parameter).then_some(item.category),
        )
    });
    items
}
