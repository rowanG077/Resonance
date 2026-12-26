//! EX board queries and transactions for the selected party member.
use super::Menu;
use resonance_content::ex_skills::Key as Skill;
use resonance_events::party::Member;

impl Menu {
    pub fn has_ex_skills(&self) -> bool {
        let Some(resources) = &self.resources else {
            return false;
        };
        self.checkpoint.as_ref().is_some_and(|c| {
            let party = &c.progress().party;
            resources
                .data
                .ex_skills
                .gem_items
                .iter()
                .take(4)
                .any(|id| party.items.contains_key(id))
                || party.formation.iter().any(|key| {
                    party
                        .member(key)
                        .is_some_and(|member| *member.active_gems() != [0; 4])
                })
        })
    }

    /// The Max gem grants the entire board in level order.
    pub fn ex_choices(&self, level: u8) -> &[Skill] {
        let ex = &self.resources.as_ref().unwrap().data.ex_skills;
        let Some(owner) = self.member().ex_board(ex) else {
            return &[];
        };
        match level {
            1..=4 => &owner.levels[usize::from(level - 1)],
            5 => owner.levels.as_flattened(),
            _ => &[],
        }
    }

    pub(super) fn ex_skill(&self, slot: usize, row: usize) -> Option<&Skill> {
        let level = *self.member().active_gems().get(slot)?;
        self.ex_choices(level).get(row)
    }

    /// Catalogue handles stay valid across changes in character, form and loadout.
    /// Zero means no skill.
    pub(super) fn ex_skill_handle(&self, skill: &Skill) -> Result<i32, String> {
        self.resources
            .as_ref()
            .unwrap()
            .data
            .ex_skills
            .skills
            .keys()
            .position(|id| id == skill)
            .and_then(|i| i32::try_from(i + 1).ok())
            .ok_or_else(|| "unknown EX skill".into())
    }

    pub fn ex_skill_key(&self, handle: i32) -> Option<&Skill> {
        let index = usize::try_from(handle).ok()?.checked_sub(1)?;
        self.resources
            .as_ref()?
            .data
            .ex_skills
            .skills
            .keys()
            .nth(index)
    }

    /// The comparison may show a duplicate skill. Only a commit enforces uniqueness.
    pub fn ex_preview(&self, slot: usize, row: usize) -> Option<Member> {
        let skill = self.ex_skill(slot, row)?;
        let mut member = self.member().clone();
        member.active_skills_mut()[slot] = Some(skill.clone());
        Some(member)
    }

    pub fn ex_compounds(&self) -> Vec<Skill> {
        self.member()
            .active_compound_ex(&self.resources.as_ref().unwrap().data.ex_skills)
    }

    /// Consume the confirmed level, even if the inventory has since reordered.
    pub(super) fn apply_ex_gem(&mut self, slot: usize, level: u8) -> Result<bool, String> {
        let member = self.member_index();
        let session = self.resources.as_ref().unwrap().session.clone();
        let changed = self.party_mut().set_ex_gem(&session, member, slot, level)?;
        self.party_changed |= changed;
        Ok(changed)
    }

    pub(super) fn apply_ex_skill(&mut self, slot: usize, row: usize) -> Result<bool, String> {
        let skill = self.ex_skill(slot, row).ok_or("missing EX skill")?.clone();
        let member = self.member_index();
        let session = self.resources.as_ref().unwrap().session.clone();
        let changed = self
            .party_mut()
            .set_ex_skill(&session, member, slot, &skill)?;
        self.party_changed |= changed;
        Ok(changed)
    }
}
