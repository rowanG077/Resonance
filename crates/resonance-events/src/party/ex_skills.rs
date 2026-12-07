use super::*;
use resonance_content::menu_data::{CharacterExSkills, ExEffect, ExSkill, ExSkillData, ex_effect};

pub(super) fn skill_allowed(choices: &[[ExSkillKey; 4]; 4], level: u8, skill: &ExSkillKey) -> bool {
    match level {
        1..=4 => choices[usize::from(level - 1)].contains(skill),
        5 => choices.iter().flatten().any(|key| key == skill),
        _ => false,
    }
}
fn accepts_skill(
    board: &CharacterExSkills,
    skills: &[Option<ExSkillKey>; 4],
    slot: usize,
    level: u8,
    skill: &ExSkillKey,
) -> bool {
    skill_allowed(&board.levels, level, skill)
        && skills
            .iter()
            .enumerate()
            .all(|(i, other)| i == slot || other.as_ref() != Some(skill))
}

impl Member {
    pub fn ex_board<'a>(&'a self, data: &'a ExSkillData) -> Option<&'a CharacterExSkills> {
        self.battle_form()
            .map(|form| &form.ex_skills.board)
            .or_else(|| data.characters.get(&self.character))
    }

    fn equipped_compounds<'a>(
        &'a self,
        data: &'a ExSkillData,
    ) -> impl Iterator<Item = &'a ExSkillKey> {
        self.ex_board(data)
            .into_iter()
            .flat_map(|board| board.equipped_compounds(self.active_skills()))
            .map(|(key, _)| key)
    }

    pub fn discover_compounds(&mut self, data: &ExSkillData) -> bool {
        let rows: Vec<_> = self.equipped_compounds(data).cloned().collect();
        let (known, recent) = match &mut self.doll_progress {
            Some(doll) => (&mut doll.compounds, &mut doll.recent),
            None => (
                &mut self.compound_ex_skills,
                &mut self.recent_compound_ex_skills,
            ),
        };
        let before = known.len();
        recent.extend(rows.into_iter().filter(|row| known.insert(row.clone())));
        known.len() != before
    }

    pub fn active_compound_ex(&self, data: &ExSkillData) -> Vec<ExSkillKey> {
        self.equipped_compounds(data)
            .filter(|id| self.known_compounds().contains(*id))
            .cloned()
            .collect()
    }
    /// Equipped skills and matching compounds take effect before discovery.
    pub fn equipped_ex<'a>(
        &'a self,
        data: &'a ExSkillData,
    ) -> impl Iterator<Item = &'a ExSkillKey> {
        self.active_skills()
            .iter()
            .flatten()
            .chain(self.equipped_compounds(data))
    }
    pub(super) fn equipped_skills<'a>(
        &'a self,
        data: &'a ExSkillData,
    ) -> impl Iterator<Item = (&'a ExSkillKey, &'a ExSkill)> {
        self.equipped_ex(data).map(|key| (key, &data.skills[key]))
    }

    /// A keyed projection lets battle effects keep the source of each bonus.
    pub fn ex_sources(&self) -> impl Iterator<Item = (ExEffect, &ExSkillKey)> {
        self.rules
            .iter()
            .flat_map(|rules| self.equipped_skills(&rules.ex_skills))
            .flat_map(|(key, skill)| skill.effects.iter().map(move |&effect| (effect, key)))
    }

    pub fn has_ex_effect(&self, effect: ExEffect) -> bool {
        self.ex_sources().any(|(e, _)| e == effect)
    }

    pub fn validate_ex(&self, data: &ExSkillData) -> anyhow::Result<()> {
        use anyhow::{Context, ensure};
        if self.ex_gems == [0; 4]
            && self.ex_skills.iter().all(Option::is_none)
            && self.compound_ex_skills.is_empty()
            && self.recent_compound_ex_skills.is_empty()
        {
            return Ok(());
        }
        let owner = data
            .characters
            .get(&self.character)
            .context("missing character EX rules")?;
        for key in self
            .ex_skills
            .iter()
            .flatten()
            .chain(&self.compound_ex_skills)
        {
            ensure!(
                data.skills.contains_key(key),
                "invalid saved EX skills for {}: missing EX skill {key}",
                self.character
            );
        }
        let valid = |i: usize| {
            let level = self.ex_gems[i];
            level <= 5
                && self.ex_skills[i]
                    .as_ref()
                    .is_none_or(|id| accepts_skill(owner, &self.ex_skills, i, level, id))
        };
        ensure!(
            (0..self.ex_gems.len()).all(valid)
                && self
                    .compound_ex_skills
                    .iter()
                    .all(|key| owner.compounds.contains_key(key))
                && self
                    .recent_compound_ex_skills
                    .is_subset(&self.compound_ex_skills),
            "invalid saved EX skills for {}",
            self.character
        );
        Ok(())
    }
}
impl Party {
    pub fn has_ex_effect(&self, effect: ExEffect) -> bool {
        self.active_members()
            .any(|member| member.has_ex_effect(effect))
    }
    pub(crate) fn evade_field_encounter(
        &self,
        data: &MenuData,
        random: &mut impl FnMut() -> u32,
    ) -> bool {
        self.active_members()
            .find(|member| member.has_ex_effect(ex_effect::ENCOUNTER_EVASION))
            .is_some_and(|member| (random() % 101) * 3 < u32::from(member.stats(data).luck) * 2)
    }
    pub fn step_encounter_modifier(&mut self, tick: u32) {
        let Some(modifier) = &self.encounter_modifier else {
            return;
        };
        if modifier.rate == 1
            && !tick.is_multiple_of(2)
            && self.has_ex_effect(ex_effect::HOLY_BOTTLE_DURATION)
        {
            return;
        }
        let remaining = modifier.remaining.saturating_sub(1);
        self.encounter_modifier = (remaining != 0).then_some(EncounterModifier {
            rate: modifier.rate,
            remaining,
        });
    }
    pub fn step_field_ex(
        &mut self,
        data: &SessionData,
        field: &resonance_content::field::document::Key,
        random: &mut impl FnMut() -> u32,
    ) -> Result<Option<ItemKey>, String> {
        use resonance_content::menu_data::ex_effect::{FIELD_FORAGING, FIELD_RECOVERY};
        self.field_steps = (self.field_steps + 1) % 4096;
        if self.field_steps.is_multiple_of(256) {
            for member in &mut self.members {
                if self.formation.contains(&member.character)
                    && member.has_ex_effect(FIELD_RECOVERY)
                {
                    let maximum = member.maximum_vitals()[0];
                    stats::recover(&mut member.hp, maximum, 1);
                }
            }
        }
        if !matches!(self.field_steps, 0 | 512) || !self.has_ex_effect(FIELD_FORAGING) {
            return Ok(None);
        }
        let forage = &data.rules.ex_skills.foraging;
        let Some(choices) = forage.fields.get(field) else {
            return Ok(None);
        };
        let pool = &forage.pools[&choices[if choices.len() == 1 {
            0
        } else {
            random() as usize % choices.len()
        }]];
        let item = &pool[random() as usize % pool.len()];
        Ok(self.change_item(data, item, 1)?.then(|| item.clone()))
    }
    pub fn field_movement_multiplier(&self) -> f32 {
        if self.has_ex_effect(ex_effect::FIELD_MOBILITY) {
            1.35
        } else {
            1.
        }
    }
    pub fn bind_rules(&mut self, session: &SessionData) {
        for member in &mut self.members {
            member.rules = Some(session.rules.clone());
        }
    }
    pub fn set_ex_gem(
        &mut self,
        session: &SessionData,
        member: usize,
        slot: usize,
        level: u8,
    ) -> Result<bool, String> {
        let rules = &session.rules.ex_skills;
        let target = self.members.get(member).ok_or("unknown party member")?;
        let old = *target
            .active_gems()
            .get(slot)
            .ok_or("unknown EX gem slot")?;
        if target.ex_board(rules).is_none() || !(1..=5).contains(&level) || old == level {
            return Ok(false);
        }
        let item = &rules.gem_items[usize::from(level - 1)];
        if self.item_count(item) == 0 {
            return Ok(false);
        }
        self.change_item(session, item, -1)?;
        self.bind_rules(session);
        let target = &mut self.members[member];
        target.active_gems_mut()[slot] = level;
        target.active_skills_mut()[slot] = None;
        target.clamp_vitals();
        Ok(true)
    }
    pub fn set_ex_skill(
        &mut self,
        session: &SessionData,
        member: usize,
        slot: usize,
        skill: &ExSkillKey,
    ) -> Result<bool, String> {
        let target = self.members.get(member).ok_or("unknown party member")?;
        let level = *target
            .active_gems()
            .get(slot)
            .ok_or("unknown EX skill slot")?;
        if target.active_skills()[slot].as_ref() == Some(skill) {
            return Ok(false);
        }
        let board = target
            .ex_board(&session.rules.ex_skills)
            .ok_or("missing EX skill rules")?;
        if !accepts_skill(board, target.active_skills(), slot, level, skill) {
            return Ok(false);
        }
        let target = &mut self.members[member];
        target.active_skills_mut()[slot] = Some(skill.clone());
        target.clamp_vitals();
        Ok(true)
    }

    /// Validate both values before replacing an equipped gem and its skill.
    pub(crate) fn assign_ex_slot(
        &mut self,
        session: &SessionData,
        member: usize,
        slot: usize,
        level: u8,
        skill: Option<ExSkillKey>,
    ) -> Result<bool, String> {
        let target = self.members.get(member).ok_or("unknown party member")?;
        if slot >= target.ex_gems.len() || level > 5 {
            return Err("invalid EX gem slot or level".into());
        }
        if level != 0 || skill.is_some() {
            let owner = session
                .rules
                .ex_skills
                .characters
                .get(&target.character)
                .ok_or("missing character EX rules")?;
            if let Some(key) = &skill
                && !accepts_skill(owner, &target.ex_skills, slot, level, key)
            {
                return Ok(false);
            }
        }
        self.bind_rules(session);
        let target = &mut self.members[member];
        target.ex_gems[slot] = level;
        target.ex_skills[slot] = skill;
        target.clamp_vitals();
        Ok(true)
    }
}

#[cfg(test)]
mod tests {
    use super::super::tests::key;
    use super::*;

    fn exploration_data() -> SessionData {
        let mut data = super::super::tests::data();
        let menu = std::sync::Arc::make_mut(&mut data.rules);
        use resonance_content::menu_data::ex_effect as ex;
        for (id, effect) in [
            (8, ex::FIELD_MOBILITY),
            (18, ex::HOLY_BOTTLE_DURATION),
            (34, ex::ENCOUNTER_EVASION),
            (44, ex::FIELD_FORAGING),
            (53, ex::FIELD_RECOVERY),
        ] {
            let mut skill = menu.ex_skills.skills[&key(31)].clone();
            skill.effects = [effect].into();
            menu.ex_skills.skills.insert(key(id), skill);
        }
        for owner in menu.ex_skills.characters.values_mut() {
            owner.levels[0] = [key(8), key(18), key(34), key(44)];
            owner.levels[1][0] = key(53);
            owner.levels[3][1] = key(31);
        }
        menu.ex_skills.foraging = resonance_content::menu_data::FieldForaging {
            pools: [
                ("mixed".into(), vec![key(1), key(2)]),
                ("single".into(), vec![key(3)]),
            ]
            .into(),
            fields: [(key(100), vec!["mixed".into(), "single".into()])].into(),
        };
        data
    }

    fn exploring(data: &SessionData, members: &[u16]) -> Party {
        let mut party = super::super::tests::roster(data);
        party.formation = members.iter().copied().map(key).collect();
        party
    }

    fn equip(party: &mut Party, member: usize, skill: u16) {
        let member = &mut party.members[member];
        member.ex_gems[0] = 5;
        member.ex_skills[0] = Some(key(skill));
    }

    #[test]
    fn colette_extends_only_holy_bottles_while_present_and_equipped() {
        let mut party = exploring(&exploration_data(), &[0, 1]);
        equip(&mut party, 1, 18);
        party.encounter_modifier = Some(EncounterModifier {
            rate: 1,
            remaining: 3,
        });
        for tick in 0..4 {
            party.step_encounter_modifier(tick);
        }
        assert_eq!(party.encounter_modifier.as_ref().unwrap().remaining, 1);
        party.step_encounter_modifier(4);
        assert!(party.encounter_modifier.is_none());
        for (rate, present, equipped) in [(2, true, true), (1, false, true), (1, true, false)] {
            party.formation = if present { vec![key(1)] } else { vec![key(0)] };
            party.members[1].ex_skills[0] = equipped.then(|| key(18));
            party.encounter_modifier = Some(EncounterModifier { rate, remaining: 1 });
            party.step_encounter_modifier(1);
            assert!(party.encounter_modifier.is_none());
        }
    }

    #[test]
    fn movement_healing_and_foraging_obey_cadence_membership_and_inventory_limits() {
        let data = exploration_data();
        let mut party = exploring(&data, &[0, 6, 8]);
        equip(&mut party, 6, 44);
        equip(&mut party, 8, 53);
        party.members[8].hp = 98;
        let walk = |party: &mut Party, steps, field, draw: Option<u32>| {
            let mut item = None;
            for step in 1..=steps {
                let mut random = || draw.expect("unexpected foraging draw");
                item = party
                    .step_field_ex(&data, &key(field), &mut random)
                    .unwrap();
                if step != steps {
                    assert_eq!(item, None, "foraged early at step {step}/{steps}");
                }
            }
            item
        };
        // Include both sides of each 256-step heal and 512-step forage.
        for (steps, draw, hp, food) in [
            (255, None, 98, None),
            (1, Some(1), 99, None),
            (255, Some(1), 99, None),
            (1, Some(1), 100, Some(key(3))),
        ] {
            assert_eq!(walk(&mut party, steps, 100, draw), food);
            assert_eq!(party.members[8].hp, hp, "step {}", party.field_steps);
        }
        assert_eq!(party.items[&key(3)], 1);
        party.field_steps = 4095;
        assert_eq!(walk(&mut party, 1, 100, Some(1)), None, "full stack");
        party.field_steps = 511;
        assert_eq!(walk(&mut party, 1, 101, None), None, "field has no food");
        party.formation = vec![key(0)];
        party.members[8].hp = 98;
        party.field_steps = 511;
        assert_eq!(walk(&mut party, 1, 100, None), None, "Presea absent");
        assert_eq!(party.members[8].hp, 98);
    }

    #[test]
    fn sheena_evasion_uses_luck_and_requires_party_membership() {
        let data = exploration_data();
        let menu = &data.rules;
        let mut party = exploring(&data, &[0, 4]);
        assert!(!party.evade_field_encounter(menu, &mut || panic!("skill absent")));
        equip(&mut party, 4, 34);
        party.members[4].luck = 75;
        assert!(party.evade_field_encounter(menu, &mut || 49));
        assert!(!party.evade_field_encounter(menu, &mut || 50));
        party.members[4].luck = 151;
        assert!(party.evade_field_encounter(menu, &mut || 100));
        party.formation = vec![key(0)];
        assert!(!party.evade_field_encounter(menu, &mut || panic!("Sheena absent")));
    }

    #[test]
    fn personal_benefits_any_leader_only_while_lloyd_is_present_and_equipped() {
        let mut party = exploring(&exploration_data(), &[0, 1]);
        assert_eq!(party.field_movement_multiplier(), 1.);
        equip(&mut party, 0, 8);
        assert_eq!(party.field_movement_multiplier(), 1.35);
        party.field_leader = Some(key(1));
        assert_eq!(party.field_movement_multiplier(), 1.35);
        party.formation = vec![key(1)];
        assert_eq!(party.field_movement_multiplier(), 1.);
        party.formation.push(key(0));
        party.members[0].ex_skills[0] = None;
        assert_eq!(party.field_movement_multiplier(), 1.);
    }
}
