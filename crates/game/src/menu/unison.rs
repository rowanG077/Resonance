//! Unison roster and eligible artes for the shared field and battle editor.
use super::{VISIBLE_PARTY, techniques::ArteRow};
use anyhow::{Result, ensure};
use resonance_content::{menu_data::MenuData, session::SessionData};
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

#[derive(Clone, Copy)]
pub struct Page<'a> {
    pub party: &'a Party,
    pub session: &'a SessionData,
    pub data: &'a MenuData,
}
impl<'a> Page<'a> {
    pub fn party_count(self) -> usize {
        self.party.formation.len().min(VISIBLE_PARTY)
    }
    pub fn member_at(self, slot: usize) -> Option<usize> {
        if slot >= self.party_count() {
            return None;
        }
        self.party
            .member_index(self.party.formation.get(slot)?)
            .ok()
    }
    pub fn editable_member_at(self, slot: usize) -> Option<usize> {
        let i = self.member_at(slot)?;
        let member = &self.party.members[i];
        let available = member
            .battle_form()
            .is_none_or(|f| !f.unison_artes.is_empty());
        (available && self.data.unison_members.contains(&member.character)).then_some(i)
    }
    pub(super) fn rows(self, index: usize) -> impl Iterator<Item = ArteRow<'a>> {
        let member = &self.party.members[index];
        self.session
            .characters
            .get(&member.character)
            .filter(|_| self.data.unison_members.contains(&member.character))
            .into_iter()
            .flat_map(move |c| {
                member
                    .battle_form()
                    .map_or(&c.allowed_techniques, |f| &f.unison_artes)
            })
            .filter(move |key| member.can_assign_unison(key))
            .filter_map(move |key| ArteRow::get(self.data, key))
            .filter(|row| row.tech.unison_usable)
    }
    pub fn arte_ids(self, slot: usize) -> impl Iterator<Item = u16> {
        self.member_at(slot)
            .into_iter()
            .flat_map(move |index| self.rows(index))
            .map(|row| row.id)
    }
}

impl super::Menu {
    pub fn unison_page(&self) -> Page<'_> {
        let resources = self.resources.as_ref().unwrap();
        Page {
            party: self.party(),
            session: &resources.session,
            data: &resources.data,
        }
    }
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
