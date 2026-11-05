use super::stats::recover;
use super::*;
use resonance_content::menu_data::{MenuData, Technique, TechniqueUse};
use symphonia_constants::ServiceCue;

/// A different doll can offer the same key as an ordinary arte.
pub(super) fn can_bind_arte(data: &SessionData, learned: &BTreeSet<ArteKey>, id: &ArteKey) -> bool {
    learned.contains(id)
        || data
            .rules
            .iter()
            .flat_map(|rules| rules.items.values())
            .filter_map(|item| item.properties.battle_form.as_ref())
            .any(|form| form.artes.contains(id) && !form.hidden.contains(id))
}

impl Member {
    pub fn battle_form(&self) -> Option<&resonance_content::menu_data::BattleForm> {
        self.form_in(&self.rules.as_ref()?.items)
    }

    pub fn special_guard(&self) -> Option<&ArteKey> {
        match self.battle_form() {
            Some(form) => Some(&form.guard),
            None => self.rules.as_ref()?.special_guards.get(&self.character),
        }
    }

    pub(super) fn form_in<'a>(
        &self,
        items: &'a resonance_content::menu_data::MenuItems,
    ) -> Option<&'a resonance_content::menu_data::BattleForm> {
        items
            .get(self.narikiri_doll.as_ref()?)?
            .properties
            .battle_form
            .as_ref()
    }

    /// Variants become selectable after learning. Linked finishers stay hidden.
    pub fn active_arte(&self, id: &ArteKey) -> bool {
        if let Some(form) = self.battle_form() {
            form.starts_with(id)
                || self
                    .doll_progress
                    .as_ref()
                    .is_some_and(|d| d.learned.contains(id))
        } else {
            self.techniques.contains(id)
        }
    }

    pub fn active_unison_arte(&self) -> Option<&ArteKey> {
        self.doll_progress
            .as_ref()
            .map_or(self.unison_arte.as_ref(), |d| d.unison_arte.as_ref())
            .filter(|id| Some(*id) != self.special_guard())
    }

    /// The wearer's choice stays dormant while a doll is equipped.
    pub fn set_unison_arte(&mut self, technique: Option<ArteKey>) -> bool {
        let slot = match &mut self.doll_progress {
            Some(doll) => &mut doll.unison_arte,
            None => &mut self.unison_arte,
        };
        if *slot == technique {
            return false;
        }
        *slot = technique;
        true
    }

    pub fn can_assign_unison(&self, id: &ArteKey) -> bool {
        self.special_guard() != Some(id)
            && self.active_arte(id)
            && self
                .battle_form()
                .is_none_or(|f| f.unison_artes.contains(id))
    }

    /// Bindings may remain dormant while the item is unequipped.
    pub(super) fn can_bind_arte(&self, data: &SessionData, id: &ArteKey) -> bool {
        can_bind_arte(data, &self.techniques, id)
    }

    pub(super) fn acquire_level_techniques(
        &mut self,
        definition: &resonance_content::session::CharacterDefinition,
        can_learn: impl Fn(&ArteKey) -> Result<bool, String>,
    ) -> Result<Vec<ArteKey>, String> {
        let mut learned = Vec::new();
        // Catalogue order determines acquisition notices and empty shortcuts.
        for technique in &definition.allowed_techniques {
            if !self.techniques.contains(technique)
                && definition
                    .level_techniques
                    .range(..=self.level)
                    .any(|(_, ids)| ids.contains(technique))
                && can_learn(technique)?
            {
                self.techniques.insert(technique.clone());
                self.disabled_techniques.remove(technique);
                // Level acquisition always updates the wearer's own loadout.
                assignments::fill_empty(&mut self.arte_bindings, technique);
                learned.push(technique.clone());
            }
        }
        Ok(learned)
    }

    pub fn can_forget_technique(&self, id: &ArteKey, tech: &Technique) -> bool {
        self.doll_progress.is_none()
            && self.techniques.contains(id)
            && !tech.alternatives.is_empty()
    }

    pub fn field_cast(
        &self,
        data: &MenuData,
        id: &ArteKey,
        tech: &Technique,
        at_save_point: bool,
    ) -> Option<(TechniqueUse, u16)> {
        let action = tech.field_use?;
        if !self.can_lead_field() || self.ailments.curse || !self.active_arte(id) {
            return None;
        }
        let cost = self.technique_cost(data, id, at_save_point);
        (self.tp >= cost).then_some((action, cost))
    }

    pub fn technique_cost(&self, data: &MenuData, id: &ArteKey, at_save_point: bool) -> u16 {
        let technique = &data.techniques[id];
        let raw = u16::from(technique.tp);
        if at_save_point
            && let Some(cost) = self
                .equipped_ex(&data.ex_skills)
                .filter_map(|skill| data.ex_skills.skills.get(skill)?.save_point_tp_cost)
                .min()
        {
            return u16::from(cost);
        }
        let discount = self.tp_discount(data);
        let guard = self.special_guard() == Some(id) && self.active_arte(id);
        if guard || self.battle_form().is_some() {
            use resonance_content::menu_data::ex_effect as ex;
            let technical = self.has_ex_effect(ex::TP_COST_REDUCTION);
            if !guard && technique.spell {
                return discount.spell_cost(u32::from(raw), technical) as u16;
            }
            return discount.martial_cost(
                raw,
                guard.then(|| self.maximum_vitals()[1]),
                technical,
                self.has_ex_effect(ex::PHYSICAL_ARTE_BOOST),
            ) as u16;
        }
        discount.apply(u32::from(raw)) as u16
    }
}

impl Party {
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
        self.forget_matching_artes(|_, rules, key| rules.techniques[key].elemental);
        let Some(rules) = self.members.iter().find_map(|m| m.rules.clone()) else {
            return;
        };
        let elemental = |id: &ArteKey| rules.techniques.get(id).is_some_and(|t| t.elemental);
        let mut forgotten = BTreeSet::new();
        for progress in self.stored_dolls.values_mut().chain(
            self.members
                .iter_mut()
                .filter_map(|m| m.doll_progress.as_mut()),
        ) {
            if progress.unison_arte.as_ref().is_some_and(elemental) {
                progress.unison_arte = None;
            }
            progress
                .arte_bindings
                .retain(|binding| !elemental(&binding.technique));
            forgotten.extend(progress.learned.extract_if(.., elemental));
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
            rules
                .techniques
                .get(key)
                .is_some_and(|tech| match tech.route {
                    1 => member.technique_balance > 0,
                    2 => member.technique_balance <= 0,
                    _ => false,
                })
        });
    }

    fn forget_matching_artes(&mut self, forget: impl Fn(&Member, &MenuData, &ArteKey) -> bool) {
        for index in 0..self.members.len() {
            let member = &self.members[index];
            let Some(rules) = &member.rules else { continue };
            let forgotten: Vec<_> = member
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
        let tech = data.techniques.get(id).ok_or("unknown technique")?;
        let target = self.members.get(member).ok_or("unknown party member")?;
        if !target.can_forget_technique(id, tech) {
            return Ok(false);
        }
        // Forgetting clears current membership and assignments while retaining
        // acquisition history and use counts.
        for id in &tech.alternatives {
            self.remove_technique(member, id);
        }
        Ok(true)
    }

    /// Battle form progression lives on the doll. Losing a form arte must not
    /// erase an identically named arte from the wearer's normal loadout.
    pub fn remove_active_technique(&mut self, member: usize, id: &ArteKey) {
        let target = &mut self.members[member];
        let Some(doll) = target.doll_progress.as_mut() else {
            return self.remove_technique(member, id);
        };
        doll.learned.remove(id);
        doll.arte_bindings
            .retain(|binding| &binding.technique != id);
        if doll.unison_arte.as_ref() == Some(id) {
            doll.unison_arte = None;
        }
        if !target.techniques.contains(id) {
            self.clear_arte_assignments(member, id);
        }
    }

    pub fn remove_technique(&mut self, member: usize, id: &ArteKey) {
        let target = &mut self.members[member];
        target.techniques.remove(id);
        if target.unison_arte.as_ref() == Some(id) {
            target.unison_arte = None;
        }
        self.clear_arte_assignments(member, id);
    }

    fn clear_arte_assignments(&mut self, member: usize, id: &ArteKey) {
        let caster = self.members[member].character.clone();
        self.members[member].disabled_techniques.remove(id);
        let keep = |owner: &CharacterKey, binding: &resonance_content::input::ArteBinding| {
            binding.caster.as_ref().unwrap_or(owner) != &caster || &binding.technique != id
        };
        for owner in &mut self.members {
            owner.arte_bindings.retain(|b| keep(&owner.character, b));
        }
        if !self.inactive.is_empty() {
            std::sync::Arc::make_mut(&mut self.inactive).retain_bindings(keep);
        }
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
        let tech = data.techniques.get(id).ok_or("unknown technique")?;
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

#[cfg(test)]
mod binding_tests {
    use super::*;
    use crate::{
        menu_fixture::{arte, character, fixture},
        party::tests::{keys, round_trip, snapshot, target},
    };
    use resonance_content::input::{AxisDirection::*, InputChord, PhysicalInput, StandardAction};

    #[test]
    fn one_combo_per_arte_replaces_roundtrips_and_is_cleared_when_forgotten() -> Result<(), String>
    {
        let (data, _, mut party) = fixture();
        party.members[0].techniques.insert(arte(10));
        let map = party.settings.preferences.keymap.clone();
        let other = |n| PhysicalInput::Button(format!("Other({n})"));
        for action in StandardAction::ALL {
            for input in map.get(action) {
                let chord = InputChord(vec![input.clone()]);
                let result = party.assign_arte_binding(0, arte(10), chord);
                assert_eq!(
                    result.is_err(),
                    action.combat_action().is_some(),
                    "{action:?}"
                );
            }
        }
        for n in 0..32 {
            let chord = InputChord(vec![other(n)]);
            assert!(
                party.assign_arte_binding(0, arte(10), chord)?,
                "replacement {n}"
            );
        }
        let bindings = &party.members[0].arte_bindings;
        assert_eq!(bindings.len(), 1);
        let mut restored = round_trip(&party);
        assert_eq!(&restored.members[0].arte_bindings, bindings);
        assert_eq!(party.settings.preferences.keymap, map);
        // Remapping a free input onto a combat action protects it immediately.
        let map = &mut restored.settings.preferences.keymap;
        map.assign(StandardAction::Confirm, other(31));
        let member = &mut restored.members[0];
        assert!(member.arte_bindings[0].chord.validate(map).is_err());
        member.unison_arte = Some(arte(10));
        restored.remove_technique(0, &arte(10));
        assert_eq!(restored.members[0].unison_arte, None);
        assert!(restored.members[0].arte_bindings.is_empty());

        // The default movement keys are ordinary keys after rebinding.
        let map = &mut party.settings.preferences.keymap;
        for (action, key) in [
            (StandardAction::MoveLeft, "KeyJ"),
            (StandardAction::MoveUp, "KeyI"),
        ] {
            map.assign(action, PhysicalInput::Key(key.into()));
        }
        let chord = keys(["KeyA", "KeyW"]);
        party.assign_arte_binding(0, arte(10), chord.clone())?;
        let mut loaded = round_trip(&party);
        loaded.recover(&data).unwrap();
        assert_eq!(loaded.members[0].arte_bindings[0].chord, chord);
        Ok(())
    }

    #[test]
    fn recording_and_replacement_are_local_to_the_owner_and_caster() -> Result<(), String> {
        let (data, _, mut party) = fixture();
        let chord = keys(["Enter", "KeyW"]);
        let reverse = keys(["KeyW", "Enter"]);
        let other = keys(["F11"]);
        let own = target(1, 10);
        let ally = target(3, 10);
        party.assign_arte_binding(0, arte(10), chord.clone())?;
        assert!(!party.assign_arte_binding(0, arte(10), reverse.clone())?);
        party.assign_arte_binding(2, arte(10), reverse.clone())?;
        party.record_arte_binding(0, ally.clone(), other.clone(), None)?;
        let before = snapshot(&party);
        let mut party: Party = serde_json::from_value(before.clone()).unwrap();
        party.recover(&data).unwrap();
        assert_eq!(party.arte_binding_target(0, &chord), Some(own.clone()));
        assert_eq!(party.arte_binding_target(0, &other), Some(ally.clone()));

        let replace =
            |p: &mut Party, next, prior| p.record_arte_binding(0, next, reverse.clone(), prior);
        assert!(replace(&mut party, ally.clone(), None).is_err());
        assert!(replace(&mut party, target(3, 999), Some(own.clone())).is_err());
        assert_eq!(snapshot(&party), before);
        assert!(replace(&mut party, ally.clone(), Some(own.clone()))?);
        assert_eq!(party.arte_binding_target(0, &other), None);
        let stale = party.record_arte_binding(0, own.clone(), chord.clone(), Some(own));
        assert!(stale.is_err());

        party.remove_technique(0, &arte(10));
        for owner in [0, 2] {
            assert_eq!(party.arte_binding_target(owner, &chord), Some(ally.clone()));
        }
        party.remove_technique(2, &arte(10));
        for owner in [0, 2] {
            assert!(party.members[owner].arte_bindings.is_empty());
        }
        Ok(())
    }

    #[test]
    fn either_horizontal_sign_claims_the_same_arte_slot() -> Result<(), String> {
        use PhysicalInput::{Axis, Button};
        let (_, _, mut party) = fixture();
        party.members[0].techniques.extend([arte(10), arte(11)]);
        let chord = |axis| InputChord(vec![Button("East".into()), Axis(axis)]);
        party.assign_arte_binding(0, arte(10), chord(LeftLeft))?;
        let expected = chord(LeftHorizontal).normalized(&party.settings.preferences.keymap);
        assert_eq!(party.members[0].arte_bindings[0].chord, expected);
        let right = chord(LeftRight);
        let previous = party.arte_binding_target(0, &right).unwrap();
        assert_eq!(previous.technique, arte(10));
        assert!(
            party
                .assign_arte_binding(0, arte(11), right.clone())
                .is_err()
        );
        party.record_arte_binding(0, target(1, 11), right, Some(previous))?;
        assert_eq!(party.members[0].arte_bindings.len(), 1);
        assert_eq!(party.members[0].arte_bindings[0].technique, arte(11));
        Ok(())
    }

    #[test]
    fn saved_recordings_require_distinct_targets_and_chords_per_owner() {
        use resonance_content::input::ArteBinding;
        let (data, _, mut party) = fixture();
        for m in &mut party.members[..2] {
            m.techniques.insert(arte(10));
        }
        let chord = keys(["Enter", "ArrowUp"]);
        party.assign_arte_binding(0, arte(10), chord).unwrap();
        party.validate(&data).unwrap();
        let extra = |caster, chord| ArteBinding {
            caster,
            chord,
            technique: arte(10),
        };
        party.members[0]
            .arte_bindings
            .push(extra(None, keys(["F11"])));
        let error = party.validate(&data).unwrap_err();
        assert!(error.to_string().contains("arte assignment"), "{error:#}");
        party.members[0].arte_bindings[1] = extra(Some(character(2)), keys(["ArrowUp", "Enter"]));
        assert!(party.validate(&data).is_err());
        party.members[0].arte_bindings[1].chord = keys(["F11"]);
        party.validate(&data).unwrap();
        party.members[1].techniques.remove(&arte(10));
        assert!(party.validate(&data).is_err());
    }
}
