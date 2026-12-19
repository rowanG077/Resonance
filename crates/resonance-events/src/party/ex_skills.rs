use super::*;
use resonance_content::menu_data::{ExEffect, ExSkillData, ExStatBonus};

pub(super) fn skill_allowed(choices: &[[ExSkillKey; 4]; 4], level: u8, skill: &ExSkillKey) -> bool {
    match level {
        1..=4 => choices[usize::from(level - 1)].contains(skill),
        5 => choices.iter().flatten().any(|key| key == skill),
        _ => false,
    }
}
impl Member {
    pub fn ex_board<'a>(
        &'a self,
        data: &'a ExSkillData,
    ) -> Option<&'a resonance_content::menu_data::CharacterExSkills> {
        self.battle_form()
            .map(|form| &form.ex_skills.board)
            .or_else(|| data.characters.get(&self.character))
    }
    pub fn active_gems_mut(&mut self) -> &mut [u8; 4] {
        self.doll_progress
            .as_mut()
            .map_or(&mut self.ex_gems, |d| &mut d.gems)
    }
    pub fn clear_recent_compounds(&mut self) {
        self.doll_progress
            .as_mut()
            .map_or(&mut self.recent_compound_ex_skills, |d| &mut d.recent)
            .clear();
    }
    pub fn active_skills(&self) -> &[Option<ExSkillKey>; 4] {
        self.doll_progress
            .as_ref()
            .map_or(&self.ex_skills, |d| &d.skills)
    }

    pub fn active_gems(&self) -> &[u8; 4] {
        self.doll_progress
            .as_ref()
            .map_or(&self.ex_gems, |d| &d.gems)
    }

    pub fn active_skills_mut(&mut self) -> &mut [Option<ExSkillKey>; 4] {
        self.doll_progress
            .as_mut()
            .map_or(&mut self.ex_skills, |d| &mut d.skills)
    }

    pub fn known_compounds(&self) -> &BTreeSet<ExSkillKey> {
        self.doll_progress
            .as_ref()
            .map_or(&self.compound_ex_skills, |d| &d.compounds)
    }

    pub fn recent_compounds(&self) -> &BTreeSet<ExSkillKey> {
        self.doll_progress
            .as_ref()
            .map_or(&self.recent_compound_ex_skills, |d| &d.recent)
    }

    pub fn discover_compounds(&mut self, data: &ExSkillData) -> bool {
        let rows: Vec<_> = self
            .ex_board(data)
            .into_iter()
            .flat_map(|owner| owner.equipped_compounds(self.active_skills()))
            .map(|(i, _)| i.clone())
            .collect();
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
        self.ex_board(data)
            .into_iter()
            .flat_map(|owner| owner.equipped_compounds(self.active_skills()))
            .filter(|(key, _)| self.known_compounds().contains(*key))
            .map(|(key, _)| key.clone())
            .collect()
    }
    /// Equipped skills and matching compounds take effect before discovery.
    pub fn equipped_ex<'a>(
        &'a self,
        data: &'a ExSkillData,
    ) -> impl Iterator<Item = &'a ExSkillKey> {
        self.active_skills().iter().flatten().chain(
            self.ex_board(data)
                .into_iter()
                .flat_map(|owner| owner.equipped_compounds(self.active_skills()))
                .map(|(key, _)| key),
        )
    }
    pub fn has_ex_effect(&self, effect: ExEffect) -> bool {
        self.rules.as_ref().is_some_and(|rules| {
            self.equipped_ex(&rules.ex_skills)
                .any(|key| rules.ex_skills.skills[key].effects.contains(&effect))
        })
    }
    pub(super) fn ex_bonuses<'a>(
        &'a self,
        data: Option<&'a ExSkillData>,
    ) -> impl Iterator<Item = &'a ExStatBonus> {
        assert!(
            data.is_some() || self.ex_skills.iter().all(Option::is_none),
            "EX skill rules were not prepared"
        );
        data.into_iter().flat_map(move |data| {
            self.equipped_ex(data)
                .flat_map(move |key| &data.skills[key].stat_bonuses)
        })
    }
    pub fn validate_ex(&self, data: Option<&ExSkillData>) -> anyhow::Result<()> {
        use anyhow::{Context, ensure};
        if self.ex_gems == [0; 4]
            && self.ex_skills.iter().all(Option::is_none)
            && self.compound_ex_skills.is_empty()
            && self.recent_compound_ex_skills.is_empty()
        {
            return Ok(());
        }
        let data = data.context("saved EX skills require prepared rules")?;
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
        ensure!(
            self.ex_gems
                .iter()
                .zip(&self.ex_skills)
                .enumerate()
                .all(|(slot, (&level, key))| level <= 5
                    && key
                        .as_ref()
                        .is_none_or(|key| skill_allowed(&owner.levels, level, key)
                            && !self.ex_skills[..slot].contains(&Some(key.clone()))))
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
        self.formation
            .iter()
            .filter_map(|key| self.member(key))
            .any(|member| member.has_ex_effect(effect))
    }
    pub(crate) fn evade_field_encounter(
        &self,
        data: &resonance_content::menu_data::MenuData,
        random: &mut impl FnMut() -> u32,
    ) -> bool {
        use resonance_content::menu_data::ex_effect::ENCOUNTER_EVASION;
        self.formation
            .iter()
            .filter_map(|key| self.member(key))
            .find(|member| member.has_ex_effect(ENCOUNTER_EVASION))
            .is_some_and(|member| (random() % 101) * 3 < u32::from(member.stats(data).luck) * 2)
    }
    pub fn step_encounter_modifier(&mut self, tick: u32) {
        let extended =
            self.has_ex_effect(resonance_content::menu_data::ex_effect::HOLY_BOTTLE_DURATION);
        if let Some(modifier) = &mut self.encounter_modifier {
            if modifier.rate == 1 && extended && !tick.is_multiple_of(2) {
                return;
            }
            modifier.remaining = modifier.remaining.saturating_sub(1);
            if modifier.remaining == 0 {
                self.encounter_modifier = None;
            }
        }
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
                    member.hp = member.hp.saturating_add(maximum / 100).min(maximum);
                }
            }
        }
        if !matches!(self.field_steps, 0 | 512) || !self.has_ex_effect(FIELD_FORAGING) {
            return Ok(None);
        }
        let forage = &data
            .rules
            .as_ref()
            .ok_or("EX skill rules were not prepared")?
            .ex_skills
            .foraging;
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
        if self.has_ex_effect(resonance_content::menu_data::ex_effect::FIELD_MOBILITY) {
            1.35
        } else {
            1.
        }
    }
    pub fn bind_rules(&mut self, session: &SessionData) {
        for member in &mut self.members {
            member.rules.clone_from(&session.rules);
        }
    }
    pub fn set_ex_gem(
        &mut self,
        session: &SessionData,
        member: usize,
        slot: usize,
        level: u8,
    ) -> Result<bool, String> {
        let rules = &session
            .rules
            .as_ref()
            .ok_or("EX skill rules were not prepared")?
            .ex_skills;
        let target = self.members.get(member).ok_or("unknown party member")?;
        let old = *target
            .active_gems()
            .get(slot)
            .ok_or("unknown EX gem slot")?;
        if target.ex_board(rules).is_none() || !(1..=5).contains(&level) || old == level {
            return Ok(false);
        }
        let item = &rules.gem_items[usize::from(level - 1)];
        if self.items.get(item).copied().unwrap_or(0) == 0 {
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
        let Some(board) = session
            .rules
            .as_ref()
            .and_then(|rules| target.ex_board(&rules.ex_skills))
        else {
            return Err("missing EX skill rules".into());
        };
        if !skill_allowed(&board.levels, level, skill)
            || target
                .active_skills()
                .iter()
                .flatten()
                .any(|key| key == skill)
        {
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
            let rules = session
                .rules
                .as_ref()
                .ok_or("EX skill rules were not prepared")?;
            let owner = rules
                .ex_skills
                .characters
                .get(&target.character)
                .ok_or("missing character EX rules")?;
            if let Some(key) = &skill
                && (!skill_allowed(&owner.levels, level, key)
                    || target
                        .ex_skills
                        .iter()
                        .enumerate()
                        .any(|(other, equipped)| other != slot && equipped.as_ref() == Some(key)))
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
        let mut menu = super::super::tests::technique_menu();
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
        data.rules = Some(std::sync::Arc::new(menu));
        data
    }

    #[test]
    fn colette_extends_only_holy_bottles_while_present_and_equipped() {
        let mut party = Party::new(&exploration_data(), Default::default()).unwrap();
        party.formation = vec![key(0), key(1)];
        party.members[1].ex_skills[0] = Some(key(18));
        party.members[1].ex_gems[0] = 5;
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
        let mut party = Party::new(&data, Default::default()).unwrap();
        party.formation = vec![key(0), key(6), key(8)];
        party.members[6].ex_skills[0] = Some(key(44));
        party.members[6].ex_gems[0] = 5;
        party.members[8].ex_skills[0] = Some(key(53));
        party.members[8].ex_gems[0] = 5;
        party.members[8].hp = 98;
        for _ in 0..255 {
            assert_eq!(
                party
                    .step_field_ex(&data, &key(100), &mut || panic!("too early to forage"))
                    .unwrap(),
                None
            );
        }
        assert_eq!(party.members[8].hp, 98);
        party.step_field_ex(&data, &key(100), &mut || 1).unwrap();
        assert_eq!(party.members[8].hp, 99);
        for _ in 256..511 {
            party.step_field_ex(&data, &key(100), &mut || 1).unwrap();
        }
        assert_eq!(
            party.step_field_ex(&data, &key(100), &mut || 1).unwrap(),
            Some(key(3))
        );
        assert_eq!(party.members[8].hp, 100);
        assert_eq!(party.items[&key(3)], 1);
        party.field_steps = 4095;
        assert_eq!(
            party.step_field_ex(&data, &key(100), &mut || 1).unwrap(),
            None,
            "full stack"
        );
        party.field_steps = 511;
        assert_eq!(
            party
                .step_field_ex(&data, &key(101), &mut || panic!("field has no food"))
                .unwrap(),
            None
        );
        party.formation = vec![key(0)];
        party.members[8].hp = 98;
        party.field_steps = 511;
        assert_eq!(
            party
                .step_field_ex(&data, &key(100), &mut || panic!("Presea absent"))
                .unwrap(),
            None
        );
        assert_eq!(party.members[8].hp, 98);
    }

    #[test]
    fn sheena_evasion_uses_luck_and_requires_party_membership() {
        let data = exploration_data();
        let menu = data.rules.as_ref().unwrap();
        let mut party = Party::new(&data, Default::default()).unwrap();
        party.formation = vec![key(0), key(4)];
        assert!(!party.evade_field_encounter(menu, &mut || panic!("skill absent")));
        party.members[4].ex_skills[0] = Some(key(34));
        party.members[4].ex_gems[0] = 5;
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
        let mut party = Party::new(&exploration_data(), Default::default()).unwrap();
        party.formation = vec![key(0), key(1)];
        assert_eq!(party.field_movement_multiplier(), 1.);
        party.members[0].ex_skills[0] = Some(key(8));
        party.members[0].ex_gems[0] = 5;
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
