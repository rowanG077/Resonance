use super::stats::recover;
use super::*;
use resonance_content::{
    arte::document::Entry,
    menu_data::{MenuData, TechniqueUse},
};
use symphonia_constants::ServiceCue;

impl Training {
    /// A binding may stay dormant until a doll offering the same arte is equipped.
    pub(super) fn can_bind_arte(&self, data: &SessionData, id: &ArteKey) -> bool {
        self.techniques.contains(id)
            || data
                .rules
                .items
                .values()
                .filter_map(|item| item.properties.battle_form.as_ref())
                .any(|form| form.artes.contains(id) && !form.hidden.contains(id))
    }

    fn forget(&mut self, id: &ArteKey) {
        self.techniques.remove(id);
        self.unison_arte.take_if(|arte| arte == id);
    }
}

impl Member {
    pub fn battle_form(&self) -> Option<&Arc<resonance_content::menu_data::BattleForm>> {
        dolls::form(self.rules.as_ref()?, &self.doll.as_ref()?.item)
    }

    pub fn special_guard(&self) -> Option<&ArteKey> {
        match self.battle_form() {
            Some(form) => Some(&form.guard),
            None => self.rules.as_ref()?.special_guards.get(&self.character),
        }
    }

    /// Variants become selectable after learning. Linked finishers stay hidden.
    pub fn active_arte(&self, id: &ArteKey) -> bool {
        if let Some(form) = self.battle_form() {
            form.starts_with(id) || self.active_training().techniques.contains(id)
        } else {
            self.training.techniques.contains(id)
        }
    }

    /// A doll supplies its starting artes without writing them into the
    /// wearer's save or treating them as learned variants.
    pub fn active_artes(&self) -> impl Iterator<Item = &ArteKey> {
        let starting = self
            .battle_form()
            .into_iter()
            .flat_map(|form| form.artes.iter().filter(move |id| form.starts_with(id)));
        self.active_training().techniques.iter().chain(starting)
    }

    pub fn active_unison_arte(&self) -> Option<&ArteKey> {
        self.active_training()
            .unison_arte
            .as_ref()
            .filter(|id| Some(*id) != self.special_guard())
    }

    /// The wearer's choice stays dormant while a doll is equipped.
    pub fn set_unison_arte(&mut self, technique: Option<ArteKey>) -> bool {
        let slot = &mut self.active_training_mut().unison_arte;
        let changed = *slot != technique;
        *slot = technique;
        changed
    }

    pub fn can_assign_unison(&self, id: &ArteKey) -> bool {
        self.special_guard() != Some(id)
            && self.active_arte(id)
            && self
                .battle_form()
                .is_none_or(|f| f.unison_artes.contains(id))
    }

    pub(super) fn acquire_level_techniques(
        &mut self,
        data: &SessionData,
        can_learn: impl Fn(&ArteKey) -> Result<bool, String>,
    ) -> Result<Vec<ArteKey>, String> {
        let mut learned = Vec::new();
        // Owner order determines acquisition notices and empty shortcuts.
        for technique in data.characters[&self.character].allowed_techniques.iter() {
            if !self.training.techniques.contains(technique)
                && data.rules.techniques.get(technique).is_ok_and(|entry| {
                    entry
                        .automatic_level()
                        .is_some_and(|level| level <= self.level)
                })
                && can_learn(technique)?
            {
                self.training.techniques.insert(technique.clone());
                self.disabled_techniques.remove(technique);
                // Level acquisition always updates the wearer's own loadout.
                self.training.fill_empty_shortcut(technique);
                learned.push(technique.clone());
            }
        }
        Ok(learned)
    }

    pub fn can_forget_technique(&self, id: &ArteKey, tech: &Entry) -> bool {
        self.doll.is_none()
            && self.training.techniques.contains(id)
            && !tech.menu.forget_with.is_empty()
    }

    pub fn field_cast(
        &self,
        data: &MenuData,
        id: &ArteKey,
        tech: &Entry,
        at_save_point: bool,
    ) -> Option<(TechniqueUse, u16)> {
        let action = tech.menu.field_use?;
        if !self.can_lead_field() || self.ailments.curse || !self.active_arte(id) {
            return None;
        }
        let cost = self.technique_cost(data, id, at_save_point);
        (self.tp >= cost).then_some((action, cost))
    }

    pub fn technique_cost(&self, data: &MenuData, id: &ArteKey, at_save_point: bool) -> u16 {
        let technique = &data.techniques[id].rules;
        let raw = u16::from(technique.tp_cost);
        if at_save_point
            && let Some(cost) = self
                .equipped_ex(&data.ex_skills)
                .filter_map(|skill| data.ex_skills.skills.get(skill).ok()?.save_point_tp_cost)
                .min()
        {
            return u16::from(cost);
        }
        let discount = self.tp_discount(data);
        let guard = self.special_guard() == Some(id) && self.active_arte(id);
        if guard || self.battle_form().is_some() {
            use resonance_content::menu_data::ExEffect as Ex;
            let ex = self.active_ex();
            let technical = ex.has(Ex::TpCostReduction);
            if !guard && technique.capabilities.spell {
                return discount.spell_cost(u32::from(raw), technical) as u16;
            }
            return discount.martial_cost(
                raw,
                guard.then(|| self.maximum_vitals()[1]),
                technical,
                ex.has(Ex::PhysicalArteBoost),
            ) as u16;
        }
        discount.apply(u32::from(raw)) as u16
    }
}

impl PartyData {
    pub fn assign_unison_arte(
        &mut self,
        data: &MenuData,
        member: usize,
        technique: Option<ArteKey>,
    ) -> Result<bool, String> {
        let target = self.members.get_mut(member).ok_or("Unknown character.")?;
        if let Some(id) = &technique
            && (!target.can_assign_unison(id)
                || !data.can_assign_unison(&target.character, id) && target.battle_form().is_none())
        {
            return Err("Choose a learned arte available for Unison.".into());
        }
        Ok(target.set_unison_arte(technique))
    }
    /// Forget optional elemental variants across the whole roster, including
    /// reserve members and shortcuts assigned by other characters.
    pub fn forget_elemental_artes(&mut self) {
        self.forget_matching_artes(|_, rules, key| {
            rules.techniques[key].menu.elemental_base.is_some()
        });
        let Some(rules) = self.members.iter().find_map(|m| m.rules.clone()) else {
            return;
        };
        let elemental = |id: &ArteKey| {
            rules
                .techniques
                .get(id)
                .is_ok_and(|t| t.menu.elemental_base.is_some())
        };
        let mut forgotten = BTreeSet::new();
        for progress in self.stored_dolls.values_mut().chain(
            self.members
                .iter_mut()
                .filter_map(|m| Some(&mut m.doll.as_mut()?.training)),
        ) {
            progress.unison_arte.take_if(|id| elemental(id));
            progress
                .arte_bindings
                .retain(|binding| !elemental(&binding.technique));
            forgotten.extend(progress.techniques.extract_if(.., elemental));
        }
        for index in 0..self.members.len() {
            for id in &forgotten {
                self.remove_technique(index, id);
            }
        }
    }

    /// Restore each member's current T/S path without changing shared artes or
    /// usage history. Members outside the active formation are included.
    pub fn forget_opposite_path_artes(&mut self) {
        self.forget_matching_artes(|member, rules, key| {
            let route = resonance_content::arte::LearningRoute::from_balance(
                member.training.technique_balance,
            );
            rules
                .techniques
                .get(key)
                .ok()
                .and_then(|tech| tech.rules.learning.route)
                .is_some_and(|path| path != route)
        });
    }

    fn forget_matching_artes(&mut self, forget: impl Fn(&Member, &MenuData, &ArteKey) -> bool) {
        for index in 0..self.members.len() {
            let member = &self.members[index];
            let Some(rules) = &member.rules else { continue };
            let forgotten: Vec<_> = member
                .training
                .techniques
                .iter()
                .filter(|id| forget(member, rules, id))
                .cloned()
                .collect();
            for id in forgotten {
                self.remove_technique(index, &id);
            }
        }
    }

    pub fn forget_technique(
        &mut self,
        data: &MenuData,
        member: usize,
        id: &ArteKey,
    ) -> Result<bool, String> {
        let tech = data.techniques.get(id).map_err(|_| "unknown technique")?;
        let target = self.members.get(member).ok_or("unknown party member")?;
        if !target.can_forget_technique(id, tech) {
            return Ok(false);
        }
        // Forgetting clears current membership and assignments while retaining
        // acquisition history and use counts.
        for id in &tech.menu.forget_with {
            self.remove_technique(member, id);
        }
        Ok(true)
    }

    /// Battle form progression lives on the doll. Losing a form arte must not
    /// erase an identically named arte from the wearer's normal loadout.
    pub fn remove_active_technique(&mut self, member: usize, id: &ArteKey) {
        let target = &mut self.members[member];
        let Some(doll) = &mut target.doll else {
            return self.remove_technique(member, id);
        };
        doll.training.forget(id);
        doll.training
            .arte_bindings
            .retain(|binding| &binding.technique != id);
        if !target.training.techniques.contains(id) {
            self.clear_arte_assignments(member, id);
        }
    }

    pub fn remove_technique(&mut self, member: usize, id: &ArteKey) {
        self.members[member].training.forget(id);
        self.clear_arte_assignments(member, id);
    }

    /// A rejected field spell leaves both TP and its targets unchanged.
    pub fn cast_technique(
        &mut self,
        data: &MenuData,
        caster: usize,
        target: usize,
        id: &ArteKey,
        at_save_point: bool,
    ) -> Result<Option<ServiceCue>, String> {
        let tech = data.techniques.get(id).map_err(|_| "unknown technique")?;
        let caster_data = self.members.get(caster).ok_or("unknown caster")?;
        let Some((action, cost)) = caster_data.field_cast(data, id, tech, at_save_point) else {
            return Ok(None);
        };
        if !self.contains_member(caster) || !self.contains_member(target) {
            return Ok(None);
        }
        let apply = |member: &mut Member| match action {
            TechniqueUse::Recover { hp, .. } if !member.knocked_out() => {
                let maximum = member.maximum_vitals()[0];
                recover(&mut member.hp, maximum, hp.into())
            }
            TechniqueUse::Cure { .. } => member.cure(),
            TechniqueUse::Revive { hp } => member.revive(hp.into()),
            _ => false,
        };
        let changed = self.apply_to_targets(target, action.targets_all(), apply)?;
        if changed {
            self.members[caster].tp -= cost;
        }
        Ok(
            changed.then_some(if matches!(action, TechniqueUse::Recover { .. }) {
                ServiceCue::Recovery
            } else {
                ServiceCue::Remedy
            }),
        )
    }
}
