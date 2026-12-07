//! Release the opener, hold a chord, then release it to finish recording.
use resonance_content::input::{InputChord, PhysicalInput};
use std::collections::BTreeSet;

#[derive(Debug, Clone, Default, PartialEq, Eq, serde::Serialize)]
pub struct Capture {
    armed: bool,
    inputs: BTreeSet<PhysicalInput>,
    opener: Option<BTreeSet<PhysicalInput>>,
    opener_combo: bool,
}
impl Capture {
    /// Wait only for the action that opened the recorder. Held modifiers and
    /// stick directions may already be part of the chord the player wants.
    pub fn after_opening(inputs: impl IntoIterator<Item = PhysicalInput>) -> Self {
        Self {
            opener: Some(inputs.into_iter().collect()),
            ..Default::default()
        }
    }
    /// A multi-input chord is deliberate even when it contains the button that
    /// opened the recorder. Ignore only the opener on its own.
    pub fn chord(inputs: impl IntoIterator<Item = PhysicalInput>) -> Self {
        Self {
            opener_combo: true,
            ..Self::after_opening(inputs)
        }
    }
    pub fn sample(&mut self, held: &BTreeSet<PhysicalInput>) -> Option<InputChord> {
        if !self.armed {
            self.armed = self
                .opener
                .as_ref()
                .map_or_else(|| held.is_empty(), |opener| opener.is_disjoint(held))
                || self.opener_combo && held.len() > 1;
            if !self.armed {
                return None;
            }
        }
        if held.is_empty() {
            if self.inputs.is_empty() {
                return None;
            }
            return Some(InputChord(self.inputs.iter().cloned().collect()));
        }
        // Record a chord the player actually held together. Releasing one
        // component before adding another must not create an impossible union.
        if held.len() >= self.inputs.len() {
            self.inputs.clone_from(held);
        }
        None
    }
    pub fn label(&self) -> String {
        InputChord(self.inputs.iter().cloned().collect()).label()
    }
    pub fn inputs(&self) -> impl Iterator<Item = &PhysicalInput> {
        self.inputs.iter()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use resonance_content::input::{
        AxisDirection::*,
        Keymap,
        PhysicalInput::Axis,
        fixture::{key, pad},
    };

    /// Each row is a complete held set. A recording only finishes after every
    /// component is released. Check both the recorded keys and their order.
    fn record(
        mut recorder: Capture,
        frames: &[&[PhysicalInput]],
        expected: &[PhysicalInput],
    ) -> InputChord {
        for (i, frame) in frames.iter().enumerate() {
            let held = frame.iter().cloned().collect();
            assert!(
                recorder.sample(&held).is_none(),
                "early release at frame {i}: {held:?}"
            );
        }
        let chord = recorder
            .sample(&BTreeSet::new())
            .expect("finished recording");
        assert_eq!(chord.0, expected);
        chord
    }

    #[test]
    fn releasing_a_button_does_not_replace_a_larger_raw_chord_with_aliased_directions() {
        let held = [pad("East"), Axis(LeftLeft), Axis(LeftRight)];
        record(Capture::chord([]), &[&[], &held, &held[1..]], &held);
    }
    #[test]
    fn standard_keymap_capture_retains_signed_stick_directions() {
        let held = [Axis(LeftLeft)];
        record(Capture::after_opening([]), &[&[], &held], &held);
    }
    #[test]
    fn opener_is_ignored_and_chords_finish_only_after_all_components_release() {
        let held = [pad("Other(9)"), Axis(RightUp)];
        record(
            Capture::default(),
            &[&[key("Enter")], &[], &held[..1], &held, &held[1..]],
            &held,
        );
    }
    #[test]
    fn rolling_inputs_record_the_last_largest_chord_that_was_actually_held() {
        let keys = ["KeyA", "KeyB", "KeyC"].map(key);
        record(
            Capture::default(),
            &[&[], &keys[..2], &keys[1..2], &keys[1..]],
            &keys[1..],
        );
    }
    #[test]
    fn held_modifiers_are_kept_after_releasing_the_opener() {
        let capture = Capture::after_opening([key("Enter")]);
        let held = [key("KeyA"), key("ShiftLeft")];
        let opener = [key("Enter"), key("ShiftLeft")];
        record(capture, &[&opener, &held[1..], &held, &held[1..]], &held);
    }
    #[test]
    fn the_opener_can_be_part_of_a_combo_without_releasing_it_first() {
        let capture = Capture::chord([pad("South")]);
        let held = [pad("South"), Axis(LeftRight)];
        let chord = record(capture, &[&held[..1], &held, &held[..1]], &held);
        chord.validate(&Keymap::default()).unwrap();
    }
}
