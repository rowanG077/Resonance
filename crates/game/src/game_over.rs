use crate::{DirectionRepeat, field::FieldInput};
use anyhow::{Result, ensure};
use resonance_content::{font::BitmapFont, game_over::Art, prepared::Files};

#[derive(Clone)]
pub struct Assets {
    pub art: Art,
    pub font: BitmapFont,
    pub files: Files,
}
impl Assets {
    /// Every resource was captured before scene activation, including the
    /// optional fatal-defeat route. This never reopens disk or uses an inventory.
    pub fn from_prepared(files: Files) -> Result<Self> {
        let art = Art::load(&files)?;
        let font: BitmapFont = files.json(&art.font)?;
        font.validate()?;
        files.read(&font.texture)?;
        ensure!(
            std::iter::once(&art.caption)
                .chain(&art.choices)
                .flat_map(|s| s.chars())
                .all(|c| font.glyphs.contains_key(&c)),
            "game-over text uses a missing font glyph"
        );
        Ok(Self { art, font, files })
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Destination {
    Load,
    Title,
}
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Cue {
    Navigate,
    Confirm,
}
#[derive(Default)]
pub struct Update {
    pub cue: Option<Cue>,
    pub destination: Option<Destination>,
}
pub struct Screen {
    pub selected: usize,
    pub alpha: u8,
    closing: bool,
    repeat: [DirectionRepeat; 2],
}
impl Default for Screen {
    fn default() -> Self {
        Self {
            selected: 0,
            alpha: 255,
            closing: false,
            repeat: Default::default(),
        }
    }
}
impl Screen {
    fn next_alpha(&self) -> u8 {
        if self.closing {
            self.alpha.saturating_add(8)
        } else {
            self.alpha.saturating_sub(8)
        }
    }

    pub fn fade_alpha(&self, fraction: f32) -> f32 {
        let from = f32::from(self.alpha);
        from + (f32::from(self.next_alpha()) - from) * fraction
    }

    pub fn closing(&self) -> bool {
        self.closing
    }

    /// The committed route is available only after the closing fade completes.
    pub fn destination(&self) -> Option<Destination> {
        (self.closing && self.alpha == 255).then_some(if self.selected == 0 {
            Destination::Load
        } else {
            Destination::Title
        })
    }

    /// Navigation works during entry; confirmation waits until the fade completes.
    pub fn step(&mut self, input: FieldInput, phase: u32) -> Update {
        self.alpha = self.next_alpha();
        let mut result = Update::default();
        if !self.closing {
            // A held direction fires on its first sample and resets on release.
            let up = self.repeat[0].step(input.direction[1] > 0.5, false, phase);
            let down = self.repeat[1].step(input.direction[1] < -0.5, false, phase);
            if up || down {
                self.selected ^= 1;
                result.cue = Some(Cue::Navigate);
            }
            if self.alpha == 0 && input.pressed(resonance_events::input::Button::Accept) {
                self.closing = true;
                self.alpha = 1;
                result.cue = Some(Cue::Confirm);
            }
        }
        result.destination = self.destination();
        result
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::field::tests::press;
    use resonance_events::input::Button::{Accept, Cancel, Start};

    #[test]
    fn entry_navigation_confirmation_and_both_routes_complete() {
        let accept = |y| FieldInput {
            direction: [0., y],
            ..press(Accept)
        };
        for (choice, destination) in [Destination::Load, Destination::Title]
            .into_iter()
            .enumerate()
        {
            let mut screen = Screen::default();
            let fade = [0., 0.5, 1.].map(|t| screen.fade_alpha(t));
            assert_eq!(fade, [255., 251., 247.]);
            let first = screen.step(accept(choice as f32), 1);
            observe!("entry";
                screen.selected => choice;
                screen.alpha => 247;
                first.destination.is_none();
            );
            for phase in 2..32 {
                screen.step(FieldInput::default(), phase);
            }
            let confirming = screen.step(accept(0.), 32);
            observe!("confirmed";
                confirming.cue => Some(Cue::Confirm);
                screen.alpha => 1;
                screen.fade_alpha(0.5) => 5.;
            );
            for phase in 33..64 {
                let frame = screen.step(accept(1.), phase);
                assert!(frame.destination.is_none(), "phase {phase}");
                assert_eq!(screen.selected, choice, "phase {phase}");
            }
            assert_eq!(screen.fade_alpha(0.5), 252.);
            let final_frame = screen.step(FieldInput::default(), 64);
            assert_eq!(final_frame.destination, Some(destination));
        }
    }

    #[test]
    fn cancel_and_start_do_not_confirm() {
        let mut screen = Screen::default();
        let input = FieldInput {
            pressed_buttons: [Cancel, Start].into(),
            ..Default::default()
        };
        for phase in 0..100 {
            assert!(
                screen.step(input, phase).destination.is_none(),
                "phase {phase}"
            );
        }
        assert_eq!(screen.alpha, 0);
    }
}
