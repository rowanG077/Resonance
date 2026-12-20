use super::*;
use resonance_content::session::SessionData;
use resonance_events::{SavedProgress, party::Party};

impl Menu {
    pub(super) fn progress(&self) -> Option<&SavedProgress> {
        self.checkpoint.as_ref().map(Checkpoint::progress)
    }

    /// Field unlocks are always evaluated against the checkpoint. A battle
    /// roster is a draft and cannot grant access to new field services.
    pub(super) fn field_state(&self) -> Option<(&SavedProgress, &menu_data::MenuData)> {
        Some((self.progress()?, &self.resources.as_ref()?.session.rules))
    }

    pub(super) fn data(&self) -> &menu_data::MenuData {
        &self.resources.as_ref().unwrap().session.rules
    }

    pub fn party(&self) -> &Party {
        self.scripts
            .draft
            .as_ref()
            .unwrap_or_else(|| &self.progress().unwrap().party)
    }

    pub(crate) fn party_mut(&mut self) -> &mut Party {
        self.scripts
            .draft
            .as_mut()
            .unwrap_or_else(|| &mut self.checkpoint.as_mut().unwrap().progress_mut().party)
    }

    /// Only accepted edits dirty the draft. The immutable session and the
    /// active party always belong to the same admitted screen.
    pub(super) fn edit_party(
        &mut self,
        edit: impl FnOnce(&mut Party, &SessionData) -> Result<bool, String>,
    ) -> Result<bool, String> {
        let session = self.resources.as_ref().unwrap().session.clone();
        let changed = edit(self.party_mut(), &session)?;
        self.party_changed |= changed;
        Ok(changed)
    }

    /// Both field casts and inventory actions report a sound on success.
    /// A rejected choice keeps the menu live, including an optional notice.
    pub(super) fn field_action(
        &mut self,
        action: impl FnOnce(&mut Party, &SessionData) -> Result<Option<ServiceCue>, String>,
    ) -> i16 {
        let mut cue = ServiceCue::Error;
        let result = self.edit_party(|party, session| {
            let sound = action(party, session)?;
            cue = sound.unwrap_or(ServiceCue::Error);
            Ok(sound.is_some())
        });
        if let Err(message) = result {
            self.notice = Some(message);
        }
        cue.raw()
    }

    pub(crate) fn has_party(&self) -> bool {
        self.in_battle() || self.checkpoint.is_some()
    }

    pub(crate) fn in_battle(&self) -> bool {
        self.scripts.draft.is_some()
    }

    pub(super) fn clamp_party_view(&mut self) {
        if let Some(progress) = self.progress() {
            let count = progress.party.formation.len();
            self.character = self.character.min(count.saturating_sub(1));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::field::FieldInput;
    use resonance_events::input::Button;

    #[test]
    fn party_edits_validate_formation_and_leader_eligibility() {
        let mut menu = Menu::new(
            Page::Party,
            Some(Checkpoint::Field(crate::field::FieldCheckpoint::fixture())),
            false,
        );
        let original = menu.party().formation.clone();
        let accept = FieldInput {
            pressed_buttons: [Button::Accept].into(),
            ..Default::default()
        };
        menu.ui.set("menu::main_state::swap", original.len() as i32);
        assert_eq!(menu.step(accept), Some(ServiceCue::Error.raw()));
        assert_eq!(menu.party().formation, original);
        assert_eq!(menu.ui.get("menu::main_state::swap", -1), -1);
        let previous_leader = menu.party().field_leader.clone();
        menu.character = 1;
        menu.party_mut().leader_locked = true;
        assert_eq!(menu.step(accept), Some(ServiceCue::Error.raw()));
        menu.party_mut().leader_locked = false;
        menu.party_mut().members[1].ailments.petrified = true;
        assert_eq!(menu.step(accept), Some(ServiceCue::Error.raw()));
        assert_eq!(menu.party().field_leader, previous_leader);
        assert!(menu.take_party_changes().is_none());
        menu.party_mut().members[1].ailments.petrified = false;
        assert_eq!(menu.step(accept), Some(ServiceCue::Confirm.raw()));
        assert_eq!(menu.party().field_leader.as_ref(), Some(&original[1]));
        assert!(menu.take_party_changes().is_some());
        assert!(menu.take_failure().is_none());
    }
}
