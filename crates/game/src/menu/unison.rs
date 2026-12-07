//! Unison roster and eligible artes for the shared field and battle editor.
use super::{Roster, VISIBLE_PARTY, techniques::ArteRow};
use anyhow::{Result, ensure};
use resonance_events::party::Party;
use symphonia_constants::{GlobalId, StoryStage};
use symphonia_script::scenario::known_global_address;

pub const UNLOCK_STORY: i32 = StoryStage::UnisonAttackTutorialComplete.raw() as i32;

pub fn validate_formation(party: &Party) -> Result<()> {
    let mut active = party.formation.iter().take(VISIBLE_PARTY);
    ensure!(
        !party.formation.is_empty() && active.all(|id| party.member(id).is_some()),
        "invalid Unison formation"
    );
    Ok(())
}

impl<'a> Roster<'a> {
    pub fn unison_count(self) -> usize {
        self.party.formation.len().min(VISIBLE_PARTY)
    }
    pub fn unison_member(self, slot: usize) -> Option<usize> {
        if slot >= self.unison_count() {
            return None;
        }
        self.party
            .member_index(self.party.formation.get(slot)?)
            .ok()
    }
    pub fn editable_unison_member(self, slot: usize) -> Option<usize> {
        let i = self.unison_member(slot)?;
        let member = &self.party.members[i];
        let available = member
            .battle_form()
            .is_none_or(|f| !f.unison_artes.is_empty());
        (available && self.data().unison_members.contains(&member.character)).then_some(i)
    }
    pub(super) fn unison_rows(self, index: usize) -> impl Iterator<Item = ArteRow<'a>> {
        let member = &self.party.members[index];
        self.session
            .characters
            .get(&member.character)
            .filter(|_| self.data().unison_members.contains(&member.character))
            .into_iter()
            .flat_map(move |c| {
                member
                    .battle_form()
                    .map_or(&c.allowed_techniques, |f| &f.unison_artes)
            })
            .filter(move |key| member.can_assign_unison(key))
            .filter_map(move |key| ArteRow::get(self.data(), key))
            .filter(|row| row.tech.unison_usable)
    }
    pub fn unison_artes(self, slot: usize) -> impl Iterator<Item = u16> {
        self.unison_member(slot)
            .into_iter()
            .flat_map(move |index| self.unison_rows(index))
            .map(|row| row.id)
    }
}

impl super::Menu {
    pub fn has_unison(&self) -> bool {
        let index = usize::from(known_global_address(GlobalId::Story) / 4);
        let Some((progress, _)) = self.field_state() else {
            return false;
        };
        progress
            .script_globals
            .get(index)
            .is_some_and(|&story| story >= UNLOCK_STORY)
    }
}
