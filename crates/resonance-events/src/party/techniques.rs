use super::stats::recover;
use super::*;
use resonance_content::menu_data::{MenuData, Technique, TechniqueUse};
use symphonia_constants::ServiceCue;

impl Member {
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
                if let Some(slot) = self.shortcuts.iter_mut().find(|slot| slot.is_none()) {
                    *slot = Some(technique.clone());
                }
                learned.push(technique.clone());
            }
        }
        Ok(learned)
    }

    pub fn technique_cost(&self, data: &MenuData, id: &ArteKey, at_save_point: bool) -> u16 {
        self.technique_cost_for(data, &data.techniques[id], at_save_point)
    }

    pub fn technique_cost_for(
        &self,
        data: &MenuData,
        tech: &Technique,
        at_save_point: bool,
    ) -> u16 {
        if at_save_point
            && let Some(cost) = self
                .equipped_ex(&data.ex_skills)
                .filter_map(|skill| data.ex_skills.skills.get(skill)?.save_point_tp_cost)
                .min()
        {
            return u16::from(cost);
        }
        let cost = if tech.tp_percent {
            self.maximum_vitals()[1] / 10
        } else {
            u16::from(tech.tp)
        };
        self.tp_discount(data).apply(u32::from(cost)) as u16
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
            && (!target.techniques.contains(id) || !data.can_assign_unison(&target.character, id))
        {
            return Err("Choose a learned arte available for Unison.".into());
        }
        let changed = target.unison_arte != technique;
        target.unison_arte = technique;
        Ok(changed)
    }
    /// Forget optional elemental variants across the whole roster, including
    /// reserve members and shortcuts assigned by other characters.
    pub fn forget_elemental_artes(&mut self) {
        self.forget_matching_artes(|_, rules, key| rules.techniques[key].elemental);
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

    pub fn assign_technique(
        &mut self,
        member: usize,
        slot: usize,
        shortcut: Option<TechniqueShortcut>,
    ) -> Result<bool, String> {
        let character = self.members.get(member).ok_or("unknown party member")?;
        if slot >= 6 {
            return Err("unknown technique shortcut".into());
        }
        if let Some(shortcut) = &shortcut
            && (!self.formation.contains(&shortcut.character)
                || self
                    .member(&shortcut.character)
                    .is_none_or(|m| !m.techniques.contains(&shortcut.technique))
                || slot < 4 && shortcut.character != character.character)
        {
            return Err("technique is unavailable for this shortcut".into());
        }
        if slot < 4 {
            let id = shortcut.map(|s| s.technique);
            if character.shortcuts[slot] == id {
                return Ok(false);
            }
            self.members[member].shortcuts[slot] = id;
        } else {
            if character.assist_shortcuts[slot - 4] == shortcut {
                return Ok(false);
            }
            self.members[member].assist_shortcuts[slot - 4] = shortcut;
        }
        Ok(true)
    }

    pub fn forget_technique(
        &mut self,
        data: &MenuData,
        member: usize,
        id: &ArteKey,
    ) -> Result<bool, String> {
        let tech = data.techniques.get(id).ok_or("unknown technique")?;
        let target = self.members.get_mut(member).ok_or("unknown party member")?;
        if !target.techniques.contains(id) || tech.alternatives.is_empty() {
            return Ok(false);
        }
        // Forgetting clears current membership and assignments while retaining
        // acquisition history and use counts.
        for id in &tech.alternatives {
            self.remove_technique(member, id);
        }
        Ok(true)
    }

    pub(crate) fn remove_technique(&mut self, member: usize, id: &ArteKey) {
        let owner = self.members[member].character.clone();
        let target = &mut self.members[member];
        target.techniques.remove(id);
        if target.unison_arte.as_ref() == Some(id) {
            target.unison_arte = None;
        }
        target
            .arte_bindings
            .retain(|binding| &binding.technique != id);
        target.disabled_techniques.remove(id);
        for slot in &mut target.shortcuts {
            if slot.as_ref() == Some(id) {
                *slot = None;
            }
        }
        for character in &mut self.members {
            for slot in &mut character.assist_shortcuts {
                if slot
                    .as_ref()
                    .is_some_and(|s| s.character == owner && &s.technique == id)
                {
                    *slot = None;
                }
            }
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
        let Some(action) = tech.field_use else {
            return Ok(None);
        };
        let cost = caster_data.technique_cost_for(data, tech, at_save_point);
        if !caster_data.can_lead_field()
            || !caster_data.techniques.contains(id)
            || caster_data.tp < cost
        {
            return Ok(None);
        }
        if !self.contains_member(caster) || !self.contains_member(target) {
            return Ok(None);
        }
        let apply = |member: &mut Member| match action {
            TechniqueUse::Recover { hp, .. } if !member.knocked_out() => {
                let maximum = member.maximum_vitals()[0];
                recover(&mut member.hp, maximum, hp.into())
            }
            TechniqueUse::Cure { .. } if member.has_curable_ailment() => {
                member.ailments = Default::default();
                true
            }
            TechniqueUse::Revive => member.revive(30),
            _ => false,
        };
        let changed = if action.targets_all() {
            let mut changed = false;
            for id in &self.formation {
                let index = self.member_index(id)?;
                changed |= apply(&mut self.members[index]);
            }
            changed
        } else {
            apply(&mut self.members[target])
        };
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

impl Party {
    pub fn arte_binding_owner(
        &self,
        chord: &resonance_content::input::InputChord,
    ) -> Option<TechniqueShortcut> {
        self.members.iter().find_map(|member| {
            member
                .arte_bindings
                .iter()
                .find(|binding| {
                    binding
                        .chord
                        .same_inputs(chord, &self.settings.preferences.keymap)
                })
                .map(|binding| TechniqueShortcut {
                    character: member.character.clone(),
                    technique: binding.technique.clone(),
                })
        })
    }
    pub fn assign_arte_binding(
        &mut self,
        member: usize,
        technique: ArteKey,
        chord: resonance_content::input::InputChord,
    ) -> Result<bool, String> {
        self.write_arte_binding(member, technique, chord, None)
    }
    pub fn transfer_arte_binding(
        &mut self,
        member: usize,
        technique: ArteKey,
        chord: resonance_content::input::InputChord,
        previous: TechniqueShortcut,
    ) -> Result<bool, String> {
        if self.arte_binding_owner(&chord) != Some(previous.clone()) {
            return Err("The combo changed. Record it again.".into());
        }
        self.write_arte_binding(member, technique, chord, Some(previous))
    }
    fn write_arte_binding(
        &mut self,
        member: usize,
        technique: ArteKey,
        mut chord: resonance_content::input::InputChord,
        replace: Option<TechniqueShortcut>,
    ) -> Result<bool, String> {
        let keymap = &self.settings.preferences.keymap;
        chord.validate(keymap)?;
        chord = chord.normalized(keymap);
        let target = self.members.get(member).ok_or("Unknown character.")?;
        if !target.techniques.contains(&technique) {
            return Err("Learn this arte before assigning a combo.".into());
        }
        let destination = TechniqueShortcut {
            character: target.character.clone(),
            technique: technique.clone(),
        };
        if let Some(owner) = self.arte_binding_owner(&chord)
            && owner != destination
            && Some(owner.clone()) != replace
        {
            return Err("This combo is assigned to another arte.".into());
        }
        if target
            .arte_bindings
            .iter()
            .any(|b| b.technique == technique && b.chord.same_inputs(&chord, keymap))
        {
            return Ok(false);
        }
        // Every validation precedes mutation. One arte owns one combo, and a
        // confirmed transfer removes the old owner before installing the new one.
        for (index, target) in self.members.iter_mut().enumerate() {
            target.arte_bindings.retain(|b| {
                !(index == member && b.technique == technique)
                    && !b.chord.same_inputs(&chord, keymap)
            });
        }
        self.members[member]
            .arte_bindings
            .push(resonance_content::input::ArteBinding { technique, chord });
        Ok(true)
    }
}

#[cfg(test)]
mod binding_tests {
    use super::super::native_test_source::{arte, character, fixture};
    use super::*;
    use resonance_content::input::{InputChord, PhysicalInput, StandardAction};
    #[test]
    fn one_combo_per_arte_replaces_roundtrips_and_is_cleared_when_forgotten() {
        let (data, _, mut party) = fixture();
        party.members[0].techniques.insert(arte(10));
        let map = party.settings.preferences.keymap.clone();
        for action in StandardAction::ALL {
            for input in map.get(action) {
                let result =
                    party.assign_arte_binding(0, arte(10), InputChord(vec![input.clone()]));
                assert_eq!(result.is_err(), action.combat_action().is_some());
            }
        }
        for n in 0..32 {
            assert!(
                party
                    .assign_arte_binding(
                        0,
                        arte(10),
                        InputChord(vec![PhysicalInput::Button(format!("Other({n})"))])
                    )
                    .unwrap()
            );
        }
        assert_eq!(party.members[0].arte_bindings.len(), 1);
        let mut restored: Party =
            serde_json::from_slice(&serde_json::to_vec(&party).unwrap()).unwrap();
        assert_eq!(
            restored.members[0].arte_bindings,
            party.members[0].arte_bindings
        );
        assert_eq!(party.settings.preferences.keymap, map);
        // Remapping a free input onto a combat action protects that action immediately.
        restored.settings.preferences.keymap.assign(
            StandardAction::Confirm,
            PhysicalInput::Button("Other(31)".into()),
        );
        assert!(
            restored.members[0].arte_bindings[0]
                .chord
                .validate(&restored.settings.preferences.keymap)
                .is_err()
        );
        restored.members[0].unison_arte = Some(arte(10));
        restored.remove_technique(0, &arte(10));
        assert_eq!(restored.members[0].unison_arte, None);
        assert!(restored.members[0].arte_bindings.is_empty());

        // The default movement keys are ordinary keys after rebinding.
        let key = |name: &str| PhysicalInput::Key(name.into());
        let map = &mut party.settings.preferences.keymap;
        map.assign(StandardAction::MoveLeft, key("KeyJ"));
        map.assign(StandardAction::MoveUp, key("KeyI"));
        let chord = InputChord(vec![key("KeyA"), key("KeyW")]);
        party
            .assign_arte_binding(0, arte(10), chord.clone())
            .unwrap();
        let mut loaded: Party =
            serde_json::from_slice(&serde_json::to_vec(&party).unwrap()).unwrap();
        loaded.recover(&data).unwrap();
        assert_eq!(loaded.members[0].arte_bindings[0].chord, chord);
    }
    #[test]
    fn global_combo_transfer_requires_the_current_owner_and_is_atomic() {
        let (_, _, mut party) = fixture();
        party.members[0].techniques.extend([arte(10), arte(11)]);
        party.members[2].techniques.insert(arte(12));
        let map = party.settings.preferences.keymap.clone();
        let chord = InputChord(vec![
            PhysicalInput::Key("Enter".into()),
            PhysicalInput::Key("KeyW".into()),
        ]);
        let reverse = InputChord(chord.0.iter().cloned().rev().collect());
        let other = InputChord(vec![PhysicalInput::Key("F11".into())]);
        assert!(
            party
                .assign_arte_binding(0, arte(10), chord.clone())
                .unwrap()
        );
        assert!(
            !party
                .assign_arte_binding(0, arte(10), reverse.clone())
                .unwrap()
        );
        party
            .assign_arte_binding(2, arte(12), other.clone())
            .unwrap();
        let before = serde_json::to_value(&party).unwrap();
        for (member, technique) in [(0, arte(11)), (2, arte(12))] {
            assert!(
                party
                    .assign_arte_binding(member, technique, reverse.clone())
                    .is_err()
            );
            assert_eq!(serde_json::to_value(&party).unwrap(), before);
        }
        let previous = TechniqueShortcut {
            character: character(1),
            technique: arte(10),
        };
        assert!(
            party
                .transfer_arte_binding(2, arte(999), chord.clone(), previous.clone())
                .is_err()
        );
        assert_eq!(serde_json::to_value(&party).unwrap(), before);
        assert!(
            party
                .transfer_arte_binding(2, arte(12), reverse, previous.clone())
                .unwrap()
        );
        assert!(party.members[0].arte_bindings.is_empty());
        assert_eq!(party.members[2].arte_bindings.len(), 1);
        assert_eq!(
            party.arte_binding_owner(&chord),
            Some(TechniqueShortcut {
                character: character(3),
                technique: arte(12)
            })
        );
        assert_eq!(party.arte_binding_owner(&other), None);
        let before = serde_json::to_value(&party).unwrap();
        assert!(
            party
                .transfer_arte_binding(0, arte(11), chord, previous)
                .is_err()
        );
        assert_eq!(serde_json::to_value(&party).unwrap(), before);
        assert_eq!(party.settings.preferences.keymap, map);
    }
    #[test]
    fn either_horizontal_sign_claims_the_same_arte_slot() {
        use resonance_content::input::AxisDirection;
        let (_, _, mut party) = fixture();
        party.members[0].techniques.extend([arte(10), arte(11)]);
        let chord = |axis| {
            InputChord(vec![
                PhysicalInput::Button("East".into()),
                PhysicalInput::Axis(axis),
            ])
        };
        party
            .assign_arte_binding(0, arte(10), chord(AxisDirection::LeftLeft))
            .unwrap();
        assert_eq!(
            party.members[0].arte_bindings[0].chord,
            chord(AxisDirection::LeftHorizontal).normalized(&party.settings.preferences.keymap)
        );
        let owner = party
            .arte_binding_owner(&chord(AxisDirection::LeftRight))
            .unwrap();
        assert_eq!(owner.technique, arte(10));
        assert!(
            party
                .assign_arte_binding(0, arte(11), chord(AxisDirection::LeftRight))
                .is_err()
        );
        party
            .transfer_arte_binding(0, arte(11), chord(AxisDirection::LeftRight), owner)
            .unwrap();
        assert_eq!(party.members[0].arte_bindings.len(), 1);
        assert_eq!(party.members[0].arte_bindings[0].technique, arte(11));
    }
    #[test]
    fn saved_assignments_require_one_combo_per_arte_and_one_owner_per_combo() {
        use resonance_content::input::ArteBinding;
        let (data, _, mut party) = fixture();
        party.members[0].techniques.insert(arte(10));
        party.members[1].techniques.insert(arte(10));
        let chord = InputChord(vec![
            PhysicalInput::Key("Enter".into()),
            PhysicalInput::Key("ArrowUp".into()),
        ]);
        party
            .assign_arte_binding(0, arte(10), chord.clone())
            .unwrap();
        party.validate(&data).unwrap();
        party.members[0].arte_bindings.push(ArteBinding {
            technique: arte(10),
            chord: InputChord(vec![PhysicalInput::Key("F11".into())]),
        });
        assert!(
            party
                .validate(&data)
                .unwrap_err()
                .to_string()
                .contains("arte assignment")
        );
        party.members[0].arte_bindings.pop();
        party.members[1].arte_bindings.push(ArteBinding {
            technique: arte(10),
            chord: InputChord(chord.0.into_iter().rev().collect()),
        });
        assert!(
            party
                .validate(&data)
                .unwrap_err()
                .to_string()
                .contains("arte assignment")
        );
    }
}
