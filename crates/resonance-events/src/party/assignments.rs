//! All arte controls are bindings. The stock Tech screen edits six named
//! chords, and the recorder edits physical chords on the same loadout.
use super::{ArteKey, CharacterKey, Member, PartyData, TechniqueShortcut, Training};
use crate::prelude::*;
use resonance_content::input::{ArteBinding, InputChord, Keymap};

type Target<'a> = (&'a CharacterKey, &'a ArteKey);

/// A recording with no explicit caster belongs to the owner of the controls.
pub(super) fn binding_target<'a>(owner: &'a CharacterKey, binding: &'a ArteBinding) -> Target<'a> {
    (binding.caster.as_ref().unwrap_or(owner), &binding.technique)
}

impl TechniqueShortcut {
    fn as_pair(&self) -> Target<'_> {
        (&self.character, &self.technique)
    }

    fn from_target((character, technique): Target<'_>) -> Self {
        Self {
            character: character.clone(),
            technique: technique.clone(),
        }
    }
}

/// Character and battle form definitions specify four starting Tech slots.
pub(super) fn initial_bindings(shortcuts: &[Option<ArteKey>; 4]) -> Vec<ArteBinding> {
    shortcuts
        .iter()
        .enumerate()
        .filter_map(|(slot, arte)| arte.clone().map(|id| directional(slot, id)))
        .collect()
}

fn directional(slot: usize, technique: ArteKey) -> ArteBinding {
    ArteBinding {
        chord: InputChord::shortcut(slot).unwrap(),
        technique,
        caster: None,
    }
}

pub(super) fn valid_shape(binding: &ArteBinding) -> bool {
    match binding.chord.shortcut_slot() {
        Some(slot) => binding.caster.is_some() == (slot >= 4),
        None => !binding.chord.is_logical(),
    }
}

/// Preserve order and indices for untouched bindings, including recorded
/// chords and assists when projecting a changed directional loadout.
fn write(
    bindings: &mut Vec<ArteBinding>,
    chord: InputChord,
    assignment: Option<(ArteKey, Option<CharacterKey>)>,
) -> bool {
    let index = bindings.iter().position(|binding| binding.chord == chord);
    let next = assignment.map(|(technique, caster)| ArteBinding {
        chord,
        technique,
        caster,
    });
    match (index, next) {
        (Some(i), Some(next)) if bindings[i] != next => bindings[i] = next,
        (Some(i), None) => {
            bindings.remove(i);
        }
        (None, Some(next)) => bindings.push(next),
        _ => return false,
    }
    true
}

impl Member {
    pub(super) fn validate_bindings(
        &self,
        data: &super::SessionData,
        roster: &BTreeMap<&CharacterKey, &Member>,
    ) -> anyhow::Result<()> {
        let mut recorded = std::collections::BTreeSet::new();
        let mut chords = std::collections::BTreeSet::new();
        for binding in &self.training.arte_bindings {
            let (caster, key) = binding_target(&self.character, binding);
            let learned = match binding.chord.shortcut_slot() {
                Some(0..4) => self.training.techniques.contains(key),
                _ => roster
                    .get(caster)
                    .is_some_and(|m| m.training.can_bind_arte(data, key)),
            };
            let chord = &binding.chord;
            (valid_shape(binding)
                && learned
                && (chord.is_logical() || recorded.insert((caster, key)))
                && chord
                    .stored_inputs()
                    .is_some_and(|inputs| chords.insert(inputs)))
            .require("invalid saved arte assignment")?;
        }
        Ok(())
    }

    /// A doll carries its own directional assignments. The wearer's other
    /// bindings keep their controller and can become usable again on unequip.
    pub fn active_bindings(&self) -> impl Iterator<Item = &ArteBinding> {
        let doll = self.doll.as_deref();
        self.training
            .arte_bindings
            .iter()
            .filter(move |b| doll.is_none() || !matches!(b.chord.shortcut_slot(), Some(0..4)))
            .chain(doll.into_iter().flat_map(|d| &d.training.arte_bindings))
    }

    pub fn recorded_bindings(&self) -> impl Iterator<Item = &ArteBinding> {
        self.training
            .arte_bindings
            .iter()
            .filter(|b| !b.chord.is_logical())
    }

    /// Remapping movement can make two saved chords equivalent. Neither
    /// recording can claim that input until the player clears or rebinds one.
    pub fn recording_for_chord(
        &self,
        chord: &InputChord,
        keymap: &Keymap,
    ) -> Result<Option<&ArteBinding>, &'static str> {
        let mut matches = self
            .recorded_bindings()
            .filter(|binding| chord.same_inputs(&binding.chord, keymap));
        let first = matches.next();
        if matches.next().is_some() {
            return Err("tech_combo_taken");
        }
        Ok(first)
    }

    fn recorded_index(&self, caster: &CharacterKey, technique: &ArteKey) -> Option<usize> {
        self.training.arte_bindings.iter().position(|binding| {
            !binding.chord.is_logical()
                && binding_target(&self.character, binding) == (caster, technique)
        })
    }

    pub fn recorded_binding(
        &self,
        caster: &CharacterKey,
        technique: &ArteKey,
    ) -> Option<&ArteBinding> {
        self.recorded_index(caster, technique)
            .map(|i| &self.training.arte_bindings[i])
    }

    pub fn remove_recorded_binding(&mut self, caster: &CharacterKey, technique: &ArteKey) -> bool {
        let Some(index) = self.recorded_index(caster, technique) else {
            return false;
        };
        self.training.arte_bindings.remove(index);
        true
    }

    pub fn shortcut_ref(&self, slot: usize) -> Option<(&CharacterKey, &ArteKey)> {
        self.active_bindings()
            .find(|b| b.chord.shortcut_slot() == Some(slot))
            .map(|b| binding_target(&self.character, b))
    }

    pub fn shortcut(&self, slot: usize) -> Option<TechniqueShortcut> {
        self.shortcut_ref(slot).map(TechniqueShortcut::from_target)
    }

    pub fn active_shortcuts(&self) -> [Option<ArteKey>; 4] {
        std::array::from_fn(|i| self.shortcut_ref(i).map(|(_, arte)| arte.clone()))
    }

    pub fn assist_shortcuts(&self) -> [Option<TechniqueShortcut>; 2] {
        std::array::from_fn(|i| self.shortcut(4 + i))
    }

    pub fn set_active_shortcuts(&mut self, shortcuts: [Option<ArteKey>; 4]) {
        let bindings = &mut self.active_training_mut().arte_bindings;
        for (slot, arte) in shortcuts.into_iter().enumerate() {
            write(
                bindings,
                InputChord::shortcut(slot).unwrap(),
                arte.map(|id| (id, None)),
            );
        }
    }
}

impl Training {
    pub fn fill_empty_shortcut(&mut self, technique: &ArteKey) {
        for slot in 0..4 {
            if !self
                .arte_bindings
                .iter()
                .any(|b| b.chord.shortcut_slot() == Some(slot))
            {
                self.arte_bindings
                    .push(directional(slot, technique.clone()));
                return;
            }
        }
    }
}

impl PartyData {
    fn active_caster(&self, (character, technique): Target<'_>) -> Option<&Member> {
        self.member(character)
            .filter(|m| self.formation.contains(character) && m.active_arte(technique))
    }

    /// A command stays on its owner's controls while the caster is absent or in another form.
    pub fn active_binding_caster(&self, owner: &Member, binding: &ArteBinding) -> Option<&Member> {
        self.active_caster(binding_target(&owner.character, binding))
    }

    pub fn assign_technique(
        &mut self,
        member: usize,
        slot: usize,
        shortcut: Option<TechniqueShortcut>,
    ) -> Result<bool, String> {
        let chord = InputChord::shortcut(slot).ok_or("unknown technique shortcut")?;
        let owner = self.members.get(member).ok_or("unknown party member")?;
        let assist = slot >= 4;
        if let Some(target) = &shortcut
            && (!assist && target.character != owner.character
                || self.active_caster(target.as_pair()).is_none())
        {
            return Err(self.arte_binding_labels(member)["tech_combo_learn"].clone());
        }
        let owner = &mut self.members[member];
        let bindings = if assist {
            &mut owner.training.arte_bindings
        } else {
            &mut owner.active_training_mut().arte_bindings
        };
        Ok(write(
            bindings,
            chord,
            shortcut.map(|s| (s.technique, assist.then_some(s.character))),
        ))
    }

    fn arte_binding_labels(&self, member: usize) -> &BTreeMap<String, String> {
        self.members
            .get(member)
            .and_then(|member| member.rules.as_ref())
            .filter(|data| !data.presentation.labels.is_empty())
            .map_or_else(
                || &resonance_content::menu::engine().presentation,
                |data| &data.presentation.labels,
            )
    }

    /// Resolve a unique recording on one character's controls, even if its caster is dormant.
    pub fn arte_binding_target(
        &self,
        member: usize,
        chord: &InputChord,
    ) -> Option<TechniqueShortcut> {
        self.checked_binding_target(member, chord)
            .ok()
            .flatten()
            .map(TechniqueShortcut::from_target)
    }

    fn checked_binding_target(
        &self,
        member: usize,
        chord: &InputChord,
    ) -> Result<Option<Target<'_>>, &'static str> {
        let owner = self.members.get(member).ok_or("tech_combo_retry")?;
        let keymap = &self.settings.preferences.keymap;
        Ok(owner
            .recording_for_chord(chord, keymap)?
            .map(|b| binding_target(&owner.character, b)))
    }

    pub fn assign_arte_binding(
        &mut self,
        member: usize,
        technique: ArteKey,
        chord: InputChord,
    ) -> Result<bool, String> {
        let owner = self.members.get(member).ok_or("unknown party member")?;
        let target = TechniqueShortcut {
            character: owner.character.clone(),
            technique,
        };
        if let Some(slot) = chord.shortcut_slot() {
            return self.assign_technique(member, slot, Some(target));
        }
        self.record_arte_binding(member, target, chord, None)
    }

    /// One physical chord per (caster, arte) on each owner's controls. Replacing
    /// another command requires the exact target shown in the confirmation.
    pub fn record_arte_binding(
        &mut self,
        member: usize,
        target: TechniqueShortcut,
        chord: InputChord,
        previous: Option<TechniqueShortcut>,
    ) -> Result<bool, String> {
        let labels = self.arte_binding_labels(member);
        if self.members.get(member).is_none() || chord.is_logical() {
            return Err(labels["tech_combo_retry"].clone());
        }
        let keymap = &self.settings.preferences.keymap;
        chord.validate_with_labels(keymap, labels)?;
        let chord = chord.normalized(keymap);
        if self.active_caster(target.as_pair()).is_none() {
            return Err(labels["tech_combo_learn"].clone());
        }
        let current = self
            .checked_binding_target(member, &chord)
            .map_err(|key| labels[key].clone())?;
        if previous
            .as_ref()
            .is_some_and(|p| current != Some(p.as_pair()))
        {
            return Err(labels["tech_combo_retry"].clone());
        }
        if current == Some(target.as_pair()) {
            return Ok(false);
        }
        if current.is_some() && previous.is_none() {
            return Err(labels["tech_combo_taken"].clone());
        }
        let owner = &mut self.members[member];
        if let Some(old) = previous {
            owner.remove_recorded_binding(&old.character, &old.technique);
        }
        owner.remove_recorded_binding(&target.character, &target.technique);
        let caster = (target.character != owner.character).then_some(target.character);
        owner.training.arte_bindings.push(ArteBinding {
            caster,
            technique: target.technique,
            chord,
        });
        Ok(true)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::party::Party;
    use crate::{
        ScriptResult,
        menu_fixture::{arte, character, fixture},
        party::tests::{empty_doll, keys, round_trip, snapshot, target},
    };
    use resonance_content::{
        input::{AxisDirection::*, PhysicalInput, StandardAction},
        observe, scenarios,
    };
    use serde_json::json;

    scenarios! {
        setup { let (data, mut party) = fixture(); }

        directional_assist_and_recorded_bindings_round_trip_together {
            party.assign_arte_binding(0, arte(3), keys(["F11"])).runtime()?;
            let assist = target(2, 4);
            let slots = [Some(arte(3)), None, Some(arte(3)), None];
            party.members[0].set_active_shortcuts(slots.clone());
            party.assign_technique(0, 5, Some(assist.clone())).runtime()?;
            let saved = snapshot(&party);
            let mut loaded: Party = serde_json::from_value(saved.clone())?;
            loaded.recover(&data)?;
            let member = &loaded.members[0];
            for (field, array) in [
                ("shortcuts", json!([arte(3), null, null, null])),
                ("assist_shortcuts", json!([null, assist])),
            ] {
                let mut invalid = saved.clone();
                invalid["members"][0][field] = array;
                assert!(serde_json::from_value::<Party>(invalid).is_err());
            }
        } => [
            member.training.arte_bindings.len() => 4,
            member.training.arte_bindings => party.members[0].training.arte_bindings,
            member.active_shortcuts() => slots,
            member.assist_shortcuts() => [None, Some(assist)],
            member.recorded_bindings().next().unwrap().chord => keys(["F11"]),
        ];

        edits_by_slot_and_by_chord_address_the_same_assignment {
            let up = InputChord::shortcut(1).unwrap();
            let target = target(1, 3);
            // A second controller may use the same named chord. A recorded
            // alternative may also target the same arte without clearing Up.
            assert!(party.assign_arte_binding(0, arte(3), up.clone()).runtime()?);
            assert!(!party.assign_technique(0, 1, Some(target.clone())).runtime()?);
            assert_eq!(party.members[0].shortcut(1), Some(target));
            party.assign_arte_binding(1, arte(3), up).runtime()?;
            party.assign_arte_binding(0, arte(3), keys(["F11"])).runtime()?;
            party.validate(&data)?;
        } => [
            party.members[0].active_bindings().count() => 2,
            party.members[0].remove_recorded_binding(&character(1), &arte(3)),
            party.members[0].active_shortcuts()[1] => Some(arte(3)),
            party.assign_technique(0, 1, None).runtime()?,
            party.members[0].training.arte_bindings.is_empty(),
            party.members[1].active_shortcuts()[1] => Some(arte(3)),
        ];

        remapped_recordings_must_be_disambiguated_before_replacement {
            let chord = |name| keys([name, "KeyK"]);
            for (id, name) in [(1, "KeyJ"), (2, "KeyW")] {
                party.assign_arte_binding(0, arte(id), chord(name)).runtime()?;
            }
            let input = chord("KeyJ");
            let previous = party.arte_binding_target(0, &input).unwrap();
            party.settings.preferences.keymap.assign(StandardAction::MoveUp, PhysicalInput::Key("KeyJ".into()));
            let map = &party.settings.preferences.keymap;
            let owner = &party.members[0];
            for binding in owner.recorded_bindings() {
                assert!(owner.recording_for_chord(&binding.chord, map).is_err());
            }
            let replace = |p: &mut Party, old| p.record_arte_binding(0, target(1, 3), input.clone(), old);
            for old in [None, Some(previous)] {
                assert!(replace(&mut party, old).is_err());
            }
            party.validate(&data)?;
            assert!(party.members[0].remove_recorded_binding(&character(1), &arte(1)));
            let remaining = party.arte_binding_target(0, &input).unwrap();
            assert_eq!(remaining.technique, arte(2));
            assert!(replace(&mut party, Some(remaining)).runtime()?);
            party.validate(&data)?;
        }

        named_chords_are_unique_per_member_and_only_assist_slots_have_casters {
            let up = InputChord::shortcut(1).unwrap();
            party.assign_arte_binding(0, arte(3), up).runtime()?;
            let bindings = &mut party.members[0].training.arte_bindings;
            bindings.push(ArteBinding { technique: arte(4), ..bindings[0].clone() });
            assert!(party.validate(&data).is_err());
            party.members[0].training.arte_bindings.pop();
            for (slot, caster, valid) in [(1, Some(2), false), (4, Some(2), true), (4, None, false)] {
                let binding = &mut party.members[0].training.arte_bindings[0];
                binding.chord = InputChord::shortcut(slot).unwrap();
                binding.caster = caster.map(character);
                assert_eq!(party.validate(&data).is_ok(), valid, "slot {slot}, caster {caster:?}");
            }
        }

        doll_bindings_replace_only_the_wearers_directional_chords {
            for (arte_id, slot) in [(1, 1), (2, 5)] {
                let input = InputChord::shortcut(slot).unwrap();
                party.assign_arte_binding(0, arte(arte_id), input).runtime()?;
            }
            let wearer = &mut party.members[0];
            wearer.doll = Some(empty_doll());
            wearer.set_active_shortcuts([None, Some(arte(4)), None, None]);
            assert_eq!(wearer.active_shortcuts()[1], Some(arte(4)));
            assert_eq!(wearer.active_bindings().count(), 2);
            wearer.active_training_mut().fill_empty_shortcut(&arte(3));
            assert_eq!(wearer.active_shortcuts()[0], Some(arte(3)));
            party.remove_active_technique(0, &arte(4));
            assert_eq!(party.members[0].active_shortcuts()[1], None);
            let mut invalid = snapshot(&party.members[0].doll.take().unwrap().training);
            invalid["shortcuts"] = json!([null, arte(4), null, null]);
            party.validate(&data)?;
        } => [
            serde_json::from_value::<Training>(invalid).is_err(),
            party.members[0].active_shortcuts() => [None, Some(arte(1)), None, None],
            party.members[0].shortcut(5).unwrap().technique => arte(2),
        ];

        one_combo_per_arte_replaces_roundtrips_and_is_cleared_when_forgotten {
            party.members[0].training.techniques.insert(arte(10));
            let map = party.settings.preferences.keymap.clone();
            let other = |n| PhysicalInput::Button(format!("Other({n})"));
            for action in StandardAction::ALL {
                for input in map.get(action) {
                    let chord = InputChord(vec![input.clone()]);
                    let result = party.assign_arte_binding(0, arte(10), chord);
                    assert_eq!(result.is_err(), action.combat_action().is_some(), "{action:?}");
                }
            }
            for n in 0..32 {
                let chord = InputChord(vec![other(n)]);
                assert!(party.assign_arte_binding(0, arte(10), chord).runtime()?, "replacement {n}");
            }
            let bindings = &party.members[0].training.arte_bindings;
            let mut restored = round_trip(&party);
            observe!(
                bindings.len() => 1,
                restored.members[0].training.arte_bindings => *bindings,
                party.settings.preferences.keymap => map,
            );
            // Remapping a free input onto a combat action protects it immediately.
            let edited = &mut *restored;
            let map = &mut edited.settings.preferences.keymap;
            map.assign(StandardAction::Confirm, other(31));
            let training = &mut edited.members[0].training;
            assert!(training.arte_bindings[0].chord.validate(map).is_err());
            training.unison_arte = Some(arte(10));
            restored.remove_technique(0, &arte(10));

            // The default movement keys are ordinary keys after rebinding.
            let map = &mut party.settings.preferences.keymap;
            for (action, key) in [(StandardAction::MoveLeft, "KeyJ"), (StandardAction::MoveUp, "KeyI")] {
                map.assign(action, PhysicalInput::Key(key.into()));
            }
            let chord = keys(["KeyA", "KeyW"]);
            party.assign_arte_binding(0, arte(10), chord.clone()).runtime()?;
            let mut loaded = round_trip(&party);
            loaded.recover(&data)?;
        } => [
            restored.members[0].training.unison_arte => None,
            restored.members[0].training.arte_bindings.is_empty(),
            loaded.members[0].training.arte_bindings[0].chord => chord,
        ];

        recording_and_replacement_are_local_to_the_owner_and_caster {
            let chord = keys(["Enter", "KeyW"]);
            let reverse = keys(["KeyW", "Enter"]);
            let other = keys(["F11"]);
            let own = target(1, 10);
            let ally = target(3, 10);
            party.assign_arte_binding(0, arte(10), chord.clone()).runtime()?;
            assert!(!party.assign_arte_binding(0, arte(10), reverse.clone()).runtime()?);
            party.assign_arte_binding(2, arte(10), reverse.clone()).runtime()?;
            party.record_arte_binding(0, ally.clone(), other.clone(), None).runtime()?;
            let before = snapshot(&party);
            let mut party: Party = serde_json::from_value(before.clone())?;
            party.recover(&data)?;
            assert_eq!(party.arte_binding_target(0, &chord), Some(own.clone()));
            assert_eq!(party.arte_binding_target(0, &other), Some(ally.clone()));

            let replace = |p: &mut Party, next, prior| p.record_arte_binding(0, next, reverse.clone(), prior);
            assert!(replace(&mut party, ally.clone(), None).is_err());
            assert!(replace(&mut party, target(3, 999), Some(own.clone())).is_err());
            assert_eq!(snapshot(&party), before);
            assert!(replace(&mut party, ally.clone(), Some(own.clone())).runtime()?);
            assert_eq!(party.arte_binding_target(0, &other), None);
            assert!(party.record_arte_binding(0, own.clone(), chord.clone(), Some(own)).is_err());

            party.remove_technique(0, &arte(10));
            for owner in [0, 2] {
                assert_eq!(party.arte_binding_target(owner, &chord), Some(ally.clone()));
            }
            party.remove_technique(2, &arte(10));
            for owner in [0, 2] {
                assert!(party.members[owner].training.arte_bindings.is_empty());
            }
        }

        either_horizontal_sign_claims_the_same_arte_slot {
            use PhysicalInput::{Axis, Button};
            party.members[0].training.techniques.extend([arte(10), arte(11)]);
            let chord = |axis| InputChord(vec![Button("East".into()), Axis(axis)]);
            party.assign_arte_binding(0, arte(10), chord(LeftLeft)).runtime()?;
            let expected = chord(LeftHorizontal).normalized(&party.settings.preferences.keymap);
            let right = chord(LeftRight);
            let previous = party.arte_binding_target(0, &right).unwrap();
            observe!(
                party.members[0].training.arte_bindings[0].chord => expected,
                previous.technique => arte(10),
                party.assign_arte_binding(0, arte(11), right.clone()).is_err(),
            );
            party.record_arte_binding(0, target(1, 11), right, Some(previous)).runtime()?;
            party.validate(&data)?;
        } => [
            party.members[0].training.arte_bindings.len() => 1,
            party.members[0].training.arte_bindings[0].technique => arte(11),
        ];

        saved_recordings_require_distinct_targets_and_chords_per_owner {
            for m in &mut party.members[..2] {
                m.training.techniques.insert(arte(10));
            }
            party.assign_arte_binding(0, arte(10), keys(["Enter", "ArrowUp"])).runtime()?;
            party.validate(&data)?;
            for (caster, chord) in [(None, keys(["F11"])), (Some(character(2)), keys(["ArrowUp", "Enter"]))] {
                party.members[0].training.arte_bindings.push(ArteBinding {caster, chord, technique: arte(10)});
                let error = party.validate(&data).unwrap_err();
                assert!(error.to_string().contains("arte assignment"), "{error:#}");
                party.members[0].training.arte_bindings.pop();
            }
            party.members[0].training.arte_bindings.push(ArteBinding {
                caster: Some(character(2)), chord: keys(["F11"]), technique: arte(10),
            });
            party.validate(&data)?;
            party.members[1].training.techniques.remove(&arte(10));
        } => [party.validate(&data).is_err()];
    }
}
