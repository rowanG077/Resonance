//! EX board queries and transactions for the selected party member.
use super::Menu;
use resonance_content::ex_skills::Key as Skill;
use resonance_events::party::Member;

impl Menu {
    pub fn has_ex_skills(&self) -> bool {
        let Some((progress, data)) = self.field_state() else {
            return false;
        };
        let party = &progress.party;
        let mut gems = data.ex_skills.gem_items.iter().take(4);
        gems.any(|id| party.items.contains_key(id))
            || party
                .formation
                .iter()
                .filter_map(|id| party.member(id))
                .any(|m| m.active_training().ex_gems != [0; 4])
    }

    pub fn ex_choices(&self, level: u8) -> &[Skill] {
        self.member()
            .ex_board(&self.data().ex_skills)
            .map_or(&[], |board| board.choices(level))
    }

    pub(super) fn ex_skill(&self, slot: usize, row: usize) -> Option<&Skill> {
        let level = *self.member().active_training().ex_gems.get(slot)?;
        self.ex_choices(level).get(row)
    }

    /// Catalogue handles stay valid across changes in character, form and loadout.
    /// Zero means no skill.
    pub(super) fn ex_skill_handle(&self, skill: &Skill) -> Result<i32, String> {
        let index = self
            .data()
            .ex_skills
            .skills
            .resolve(skill)
            .map_err(|_| "unknown EX skill")?;
        i32::try_from(index + 1).map_err(|_| "EX catalogue exceeds handle capacity".into())
    }

    pub fn ex_skill_key(&self, handle: i32) -> Option<&Skill> {
        let index = usize::try_from(handle).ok()?.checked_sub(1)?;
        let skills = &self.resources.as_ref()?.session.rules.ex_skills.skills;
        skills.key(index).ok()
    }

    /// The comparison may show a duplicate skill. Only a commit enforces uniqueness.
    pub fn ex_preview(&self, slot: usize, row: usize) -> Option<Member> {
        let skill = self.ex_skill(slot, row)?;
        let mut member = self.member().clone();
        member.active_training_mut().ex_skills[slot] = Some(skill.clone());
        Some(member)
    }

    pub fn ex_compounds(&self) -> Vec<Skill> {
        self.member().active_compound_ex(&self.data().ex_skills)
    }

    /// Consume the confirmed level, even if the inventory has since reordered.
    pub(super) fn apply_ex_gem(&mut self, slot: usize, level: u8) -> Result<bool, String> {
        let member = self.member_index();
        self.edit_party(|party, session| party.set_ex_gem(session, member, slot, level))
    }

    pub(super) fn apply_ex_skill(&mut self, slot: usize, row: usize) -> Result<bool, String> {
        let skill = self.ex_skill(slot, row).ok_or("missing EX skill")?.clone();
        let member = self.member_index();
        self.edit_party(|party, session| party.set_ex_skill(session, member, slot, &skill))
    }
}
