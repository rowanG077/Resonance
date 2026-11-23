//! Choice input owns confirm/cancel edges and repeats on gameplay updates.
use crate::{
    dialogue::Players,
    field::{FieldInput, play_sound, stick_axis},
};
use anyhow::{Context, Result, ensure};
use resonance_content::field_audio::ServiceCue;
use resonance_events::{
    AudioCommand, GameWorld,
    dialogue::{Choice, ChoiceConfirmation, ChoiceExit, Selection},
    input::Button,
};

pub(crate) enum Owner {
    Field(FieldInput),
    Skit(crate::skit::Input),
}

pub(crate) fn pending_slot(world: &GameWorld) -> Option<u8> {
    world
        .choices
        .iter()
        .find_map(|(&slot, choice)| choice.operation.is_pending().then_some(slot))
}

#[derive(Debug, Clone, Copy, Default)]
pub struct ChoiceInput {
    /// -1 moves up; +1 moves down. Values outside that range are clamped.
    pub direction: i8,
    /// -1 selects the digit to the left; +1 selects the digit to the right.
    pub horizontal: i8,
    pub confirm: bool,
    pub cancel: bool,
}

#[derive(Default, Clone)]
pub struct ChoicePlayer {
    operation: Option<u64>,
    direction: [i8; 2],
    held_ticks: u16,
    ready_ticks: u16,
}

impl ChoicePlayer {
    /// Field choices wait for the final page. Skit choices use the currently visible page.
    pub(crate) fn step_dialogue(
        &mut self,
        owner: Owner,
        world: &mut GameWorld,
        slot: u8,
        players: &mut Players,
    ) -> Result<()> {
        let choice = world.choices.get_mut(&slot).unwrap();
        let field = matches!(owner, Owner::Field(_));
        let (input, message) = match owner {
            Owner::Field(buttons) => {
                let shoulder = choice.confirmation == ChoiceConfirmation::AcceptOrShoulder
                    && (buttons.pressed(Button::PreviousPage) || buttons.pressed(Button::NextPage));
                let input = ChoiceInput {
                    horizontal: stick_axis(buttons.direction[0]),
                    direction: -stick_axis(buttons.direction[1]),
                    confirm: buttons.pressed(Button::Accept) || shoulder,
                    cancel: buttons.pressed(Button::Cancel),
                };
                (input, "choice dialogue player is missing")
            }
            Owner::Skit(buttons) => (
                ChoiceInput {
                    direction: buttons.direction,
                    confirm: buttons.confirm,
                    cancel: buttons.cancel,
                    horizontal: 0,
                },
                "skit choice has no dialogue",
            ),
        };
        let player = players.get_mut(&slot).context(message)?;
        let final_page = player.last_page();
        if field && final_page {
            let page = player.current();
            match &choice.selection {
                Selection::Lines(lines) => {
                    let breaks = page.glyphs.iter().filter(|g| g.character == '\n').count();
                    ensure!(
                        usize::from(lines.last_line) <= breaks,
                        "choice extends beyond dialogue lines"
                    );
                }
                Selection::Number(number) => ensure!(
                    page.number
                        .as_ref()
                        .is_some_and(|range| range.len() == usize::from(number.digits)),
                    "number input is missing from the final dialogue page"
                ),
            }
        }
        let ready = (!field || final_page) && player.accepts_input() && player.fully_revealed();
        let (reason, moved) = self.step(choice, input, ready);
        if field && let Selection::Number(number) = &choice.selection {
            player.pages[player.page].set_number(number.value)?;
        }
        let audio = &mut world.audio_commands;
        if moved {
            play_sound(audio, ServiceCue::Navigate as i16);
        }
        if let Some(reason) = reason {
            choice.finish(reason).map_err(anyhow::Error::msg)?;
            player.close();
            audio.push(AudioCommand::StopVoice);
            if field {
                world.voice = None;
                match reason {
                    ChoiceExit::Confirm => play_sound(audio, ServiceCue::Confirm as i16),
                    ChoiceExit::Cancel => play_sound(audio, ServiceCue::Cancel as i16),
                    ChoiceExit::Timeout => {}
                }
            }
        }
        Ok(())
    }

    /// Returns a completion reason and whether the cursor moved. Text must be
    /// fully revealed before choices accept input or count down their timeout.
    pub fn step(
        &mut self,
        choice: &mut Choice,
        input: ChoiceInput,
        text_ready: bool,
    ) -> (Option<ChoiceExit>, bool) {
        if self.operation != Some(choice.operation.id()) {
            *self = Self {
                operation: Some(choice.operation.id()),
                ..Self::default()
            };
        }
        if !text_ready || choice.operation.progress().outcome.is_some() {
            return (None, false);
        }
        let direction = [input.horizontal.clamp(-1, 1), input.direction.clamp(-1, 1)];
        if direction != self.direction {
            self.held_ticks = 0;
            self.direction = direction;
        } else if direction != [0, 0] {
            self.held_ticks = if self.held_ticks >= 24 {
                20
            } else {
                self.held_ticks + 1
            };
        }
        let repeat = direction != [0, 0] && matches!(self.held_ticks, 0 | 20);
        let old = choice.selection.value();
        let mut moved = false;
        if repeat {
            match &mut choice.selection {
                Selection::Lines(lines) => {
                    let count = i32::from(lines.last_line - lines.first_line) + 1;
                    lines.selected_line = lines.first_line
                        + (i32::from(lines.selected_line - lines.first_line)
                            + i32::from(direction[1]))
                        .rem_euclid(count) as u8;
                }
                Selection::Number(number) => {
                    let step = 10_i64.pow(u32::from(number.place));
                    if direction[1] != 0 && step <= i64::from(number.maximum) {
                        let value = i64::from(number.value);
                        let delta = -i64::from(direction[1]);
                        let candidate = if number.wrap_digits {
                            let digit = value / step % 10;
                            value + ((digit + delta).rem_euclid(10) - digit) * step
                        } else {
                            value + delta * step
                        };
                        let bounds = i64::from(number.minimum)..=i64::from(number.maximum);
                        if !number.wrap_digits || bounds.contains(&candidate) {
                            number.value = candidate.clamp(*bounds.start(), *bounds.end()) as i32;
                        }
                    }
                    if direction[0] != 0 {
                        number.place = (i32::from(number.place) - i32::from(direction[0]))
                            .rem_euclid(i32::from(number.digits))
                            as u8;
                        moved = number.digits > 1;
                    }
                }
            }
        }
        self.ready_ticks = self.ready_ticks.saturating_add(1);
        let reason = if input.confirm {
            Some(ChoiceExit::Confirm)
        } else if input.cancel && choice.cancel_allowed {
            Some(ChoiceExit::Cancel)
        } else if choice
            .timeout_ticks
            .is_some_and(|ticks| self.ready_ticks >= ticks)
        {
            Some(ChoiceExit::Timeout)
        } else {
            None
        };
        (reason, moved || choice.selection.value() != old)
    }
}
