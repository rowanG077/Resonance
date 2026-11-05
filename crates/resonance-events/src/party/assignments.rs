//! All arte controls are bindings. The stock Tech screen edits six named
//! chords, and the recorder edits physical chords on the same loadout.
use super::{ArteKey, CharacterKey, Member, Party, TechniqueShortcut};
use resonance_content::input::{ArteBinding, InputChord, Keymap};
use std::collections::BTreeMap;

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
        for binding in &self.arte_bindings {
            let key = &binding.technique;
            let caster = binding.caster.as_ref().unwrap_or(&self.character);
            let learned = match binding.chord.shortcut_slot() {
                Some(0..4) => self.techniques.contains(key),
                _ => roster
                    .get(caster)
                    .is_some_and(|m| m.can_bind_arte(data, key)),
            };
            let chord = &binding.chord;
            anyhow::ensure!(
                valid_shape(binding)
                    && learned
                    && (chord.is_logical() || recorded.insert((caster, key)))
                    && chord
                        .stored_inputs()
                        .is_some_and(|inputs| chords.insert(inputs)),
                "invalid saved arte assignment"
            );
        }
        Ok(())
    }

    /// A doll carries its own directional assignments. The wearer's other
    /// bindings keep their controller and can become usable again on unequip.
    pub fn active_bindings(&self) -> impl Iterator<Item = &ArteBinding> {
        self.arte_bindings
            .iter()
            .filter(|binding| {
                self.doll_progress.is_none() || !matches!(binding.chord.shortcut_slot(), Some(0..4))
            })
            .chain(
                self.doll_progress
                    .iter()
                    .flat_map(|doll| &doll.arte_bindings),
            )
    }

    pub fn recorded_bindings(&self) -> impl Iterator<Item = &ArteBinding> {
        self.arte_bindings.iter().filter(|b| !b.chord.is_logical())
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
        self.arte_bindings.iter().position(|binding| {
            !binding.chord.is_logical()
                && binding.caster.as_ref().unwrap_or(&self.character) == caster
                && &binding.technique == technique
        })
    }

    pub fn recorded_binding(
        &self,
        caster: &CharacterKey,
        technique: &ArteKey,
    ) -> Option<&ArteBinding> {
        self.recorded_index(caster, technique)
            .map(|i| &self.arte_bindings[i])
    }

    pub fn remove_recorded_binding(&mut self, caster: &CharacterKey, technique: &ArteKey) -> bool {
        let Some(index) = self.recorded_index(caster, technique) else {
            return false;
        };
        self.arte_bindings.remove(index);
        true
    }

    pub fn shortcut_ref(&self, slot: usize) -> Option<(&CharacterKey, &ArteKey)> {
        let binding = self
            .active_bindings()
            .find(|b| b.chord.shortcut_slot() == Some(slot))?;
        Some((
            binding.caster.as_ref().unwrap_or(&self.character),
            &binding.technique,
        ))
    }

    pub fn shortcut(&self, slot: usize) -> Option<TechniqueShortcut> {
        self.shortcut_ref(slot)
            .map(|(character, technique)| TechniqueShortcut {
                character: character.clone(),
                technique: technique.clone(),
            })
    }

    pub fn active_shortcuts(&self) -> [Option<ArteKey>; 4] {
        std::array::from_fn(|i| self.shortcut_ref(i).map(|(_, arte)| arte.clone()))
    }

    pub fn assist_shortcuts(&self) -> [Option<TechniqueShortcut>; 2] {
        std::array::from_fn(|i| self.shortcut(4 + i))
    }

    fn directional_bindings(&mut self) -> &mut Vec<ArteBinding> {
        self.doll_progress
            .as_mut()
            .map_or(&mut self.arte_bindings, |d| &mut d.arte_bindings)
    }

    pub fn set_active_shortcuts(&mut self, shortcuts: [Option<ArteKey>; 4]) {
        let bindings = self.directional_bindings();
        for (slot, arte) in shortcuts.into_iter().enumerate() {
            write(
                bindings,
                InputChord::shortcut(slot).unwrap(),
                arte.map(|id| (id, None)),
            );
        }
    }

    pub fn fill_empty_shortcut(&mut self, technique: &ArteKey) {
        fill_empty(self.directional_bindings(), technique);
    }
}

pub(super) fn fill_empty(bindings: &mut Vec<ArteBinding>, technique: &ArteKey) {
    for slot in 0..4 {
        if !bindings
            .iter()
            .any(|b| b.chord.shortcut_slot() == Some(slot))
        {
            bindings.push(directional(slot, technique.clone()));
            return;
        }
    }
}

impl Party {
    fn active_caster(&self, character: &CharacterKey, technique: &ArteKey) -> Option<&Member> {
        self.member(character)
            .filter(|m| self.formation.contains(character) && m.active_arte(technique))
    }

    /// A command stays on its owner's controls while the caster is absent or in another form.
    pub fn active_binding_caster(&self, owner: &Member, binding: &ArteBinding) -> Option<&Member> {
        self.active_caster(
            binding.caster.as_ref().unwrap_or(&owner.character),
            &binding.technique,
        )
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
                || self
                    .active_caster(&target.character, &target.technique)
                    .is_none())
        {
            return Err(self.arte_binding_labels(member)["tech_combo_learn"].clone());
        }
        let owner = &mut self.members[member];
        let bindings = if assist {
            &mut owner.arte_bindings
        } else {
            owner.directional_bindings()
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
        self.checked_binding_target(member, chord).ok().flatten()
    }

    fn checked_binding_target(
        &self,
        member: usize,
        chord: &InputChord,
    ) -> Result<Option<TechniqueShortcut>, &'static str> {
        let owner = self.members.get(member).ok_or("tech_combo_retry")?;
        let keymap = &self.settings.preferences.keymap;
        Ok(owner
            .recording_for_chord(chord, keymap)?
            .map(|binding| TechniqueShortcut {
                character: binding.caster.as_ref().unwrap_or(&owner.character).clone(),
                technique: binding.technique.clone(),
            }))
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
        if self
            .active_caster(&target.character, &target.technique)
            .is_none()
        {
            return Err(labels["tech_combo_learn"].clone());
        }
        let current = self
            .checked_binding_target(member, &chord)
            .map_err(|key| labels[key].clone())?;
        if previous.is_some() && current != previous {
            return Err(labels["tech_combo_retry"].clone());
        }
        if current.as_ref() == Some(&target) {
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
        owner.arte_bindings.push(ArteBinding {
            caster: (target.character != owner.character).then_some(target.character),
            technique: target.technique,
            chord,
        });
        Ok(true)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        menu_fixture::{arte, character, fixture},
        party::{
            DollProgress,
            tests::{keys, snapshot, target},
        },
    };
    use resonance_content::input::PhysicalInput;
    use serde_json::json;

    #[test]
    fn directional_assist_and_recorded_bindings_round_trip_together() {
        let (data, _, mut party) = fixture();
        party
            .assign_arte_binding(0, arte(3), keys(["F11"]))
            .unwrap();
        let assist = target(2, 4);
        let slots = [Some(arte(3)), None, Some(arte(3)), None];
        party.members[0].set_active_shortcuts(slots.clone());
        party.assign_technique(0, 5, Some(assist.clone())).unwrap();
        let saved = snapshot(&party);
        let mut loaded: Party = serde_json::from_value(saved.clone()).unwrap();
        loaded.recover(&data).unwrap();
        let member = &loaded.members[0];
        assert_eq!(member.arte_bindings.len(), 4);
        assert_eq!(member.arte_bindings, party.members[0].arte_bindings);
        assert_eq!(member.active_shortcuts(), slots);
        assert_eq!(member.assist_shortcuts(), [None, Some(assist.clone())]);
        assert_eq!(
            member.recorded_bindings().next().unwrap().chord,
            keys(["F11"])
        );

        for (field, array) in [
            ("shortcuts", json!([arte(3), null, null, null])),
            ("assist_shortcuts", json!([null, assist])),
        ] {
            let mut invalid = saved.clone();
            invalid["members"][0][field] = array;
            assert!(serde_json::from_value::<Party>(invalid).is_err());
        }
    }

    #[test]
    fn edits_by_slot_and_by_chord_address_the_same_assignment() {
        let (data, _, mut party) = fixture();
        let up = InputChord::shortcut(1).unwrap();
        let target = target(1, 3);
        assert!(party.assign_arte_binding(0, arte(3), up.clone()).unwrap());
        assert!(!party.assign_technique(0, 1, Some(target.clone())).unwrap());
        assert_eq!(party.members[0].shortcut(1), Some(target));
        // A second controller may use the same named chord. A recorded
        // alternative may also target the same arte without clearing Up.
        party.assign_arte_binding(1, arte(3), up).unwrap();
        party
            .assign_arte_binding(0, arte(3), keys(["F11"]))
            .unwrap();
        party.validate(&data).unwrap();
        assert_eq!(party.members[0].active_bindings().count(), 2);
        assert!(party.members[0].remove_recorded_binding(&character(1), &arte(3)));
        assert_eq!(party.members[0].active_shortcuts()[1], Some(arte(3)));
        assert!(party.assign_technique(0, 1, None).unwrap());
        assert!(party.members[0].arte_bindings.is_empty());
        assert_eq!(party.members[1].active_shortcuts()[1], Some(arte(3)));
    }

    #[test]
    fn remapped_recordings_must_be_disambiguated_before_replacement() -> Result<(), String> {
        use resonance_content::input::StandardAction;
        let (data, _, mut party) = fixture();
        let chord = |name| keys([name, "KeyK"]);
        party.assign_arte_binding(0, arte(1), chord("KeyJ"))?;
        party.assign_arte_binding(0, arte(2), chord("KeyW"))?;
        let input = chord("KeyJ");
        let previous = party.arte_binding_target(0, &input).unwrap();
        let map = &mut party.settings.preferences.keymap;
        map.assign(StandardAction::MoveUp, PhysicalInput::Key("KeyJ".into()));
        let owner = &party.members[0];
        for binding in owner.recorded_bindings() {
            assert!(owner.recording_for_chord(&binding.chord, map).is_err());
        }
        let target = target(1, 3);
        let replace =
            |p: &mut Party, old| p.record_arte_binding(0, target.clone(), input.clone(), old);
        assert!(replace(&mut party, None).is_err());
        assert!(replace(&mut party, Some(previous)).is_err());
        party.validate(&data).unwrap();
        assert!(party.members[0].remove_recorded_binding(&character(1), &arte(1)));
        let remaining = party.arte_binding_target(0, &input).unwrap();
        assert_eq!(remaining.technique, arte(2));
        assert!(replace(&mut party, Some(remaining))?);
        party.validate(&data).unwrap();
        Ok(())
    }

    #[test]
    fn named_chords_are_unique_per_member_and_only_assist_slots_have_casters() {
        let (data, _, mut party) = fixture();
        let up = InputChord::shortcut(1).unwrap();
        party.assign_arte_binding(0, arte(3), up).unwrap();
        let mut binding = party.members[0].arte_bindings[0].clone();
        binding.technique = arte(4);
        party.members[0].arte_bindings.push(binding);
        assert!(party.validate(&data).is_err());
        party.members[0].arte_bindings.pop();
        party.members[0].arte_bindings[0].caster = Some(character(2));
        assert!(party.validate(&data).is_err());
        party.members[0].arte_bindings[0].chord = InputChord::shortcut(4).unwrap();
        party.validate(&data).unwrap();
        party.members[0].arte_bindings[0].caster = None;
        assert!(party.validate(&data).is_err());
    }

    #[test]
    fn doll_bindings_replace_only_the_wearers_directional_chords() {
        let (_, _, mut party) = fixture();
        for (arte_id, slot) in [(1, 1), (2, 5)] {
            let input = InputChord::shortcut(slot).unwrap();
            party.assign_arte_binding(0, arte(arte_id), input).unwrap();
        }
        party.members[0].doll_progress = Some(DollProgress::default());
        party.members[0].set_active_shortcuts([None, Some(arte(4)), None, None]);
        assert_eq!(party.members[0].active_shortcuts()[1], Some(arte(4)));
        assert_eq!(party.members[0].active_bindings().count(), 2);
        party.members[0].fill_empty_shortcut(&arte(3));
        assert_eq!(party.members[0].active_shortcuts()[0], Some(arte(3)));
        party.remove_active_technique(0, &arte(4));
        assert_eq!(party.members[0].active_shortcuts()[1], None);
        let doll = party.members[0].doll_progress.take().unwrap();
        let mut invalid = serde_json::to_value(doll).unwrap();
        invalid["shortcuts"] = json!([null, arte(4), null, null]);
        assert!(serde_json::from_value::<DollProgress>(invalid).is_err());
        assert_eq!(
            party.members[0].active_shortcuts(),
            [None, Some(arte(1)), None, None]
        );
        assert_eq!(party.members[0].shortcut(5).unwrap().technique, arte(2));
    }
}
