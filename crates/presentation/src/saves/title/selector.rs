//! The opening selector runs on the title clock. Its input has already
//! passed through the title controller's replay, edge and repeat handling.
use super::*;
use resonance_events::input::{Button, Buttons};
use resonance_game::{
    MenuInput, TitleSession,
    field::FieldInput,
    menu::{
        Menu as ScriptMenu, MenuAction,
        script::{Catalog, Frame, UiState},
    },
};
use std::sync::Arc;

#[derive(Clone, Resource, Deref, DerefMut)]
pub(crate) struct Selector(Box<ScriptMenu>);

fn buttons(input: MenuInput) -> Buttons {
    Buttons::default()
        .with(Button::Up, input.up)
        .with(Button::Down, input.down)
        .with(Button::Accept, input.accept)
}

impl Selector {
    pub(crate) fn open(catalog: Arc<Catalog>, session: TitleSession, ui: UiState) -> Result<Self> {
        ScriptMenu::open_title(catalog, session, ui).map(Self)
    }

    pub(crate) fn ui(&self) -> &UiState {
        &self.0.ui
    }
    pub(crate) fn frame(&self) -> Option<&Frame> {
        self.0.script_frame()
    }

    /// Only inline UI commands require the shared overlay. The paint pass
    /// uses the title's own textures and can run before menu art is loaded.
    pub(crate) fn draws(&self) -> bool {
        self.frame().is_some_and(|frame| !frame.commands.is_empty())
    }

    pub(crate) fn step(
        &mut self,
        state: &mut TitleSession,
        input: MenuInput,
        pressed: MenuInput,
        held: MenuInput,
        controls: FieldInput,
    ) -> Result<(Option<TitleAction>, Option<i16>)> {
        // Keep the title repeat clock, but expose the other mapped buttons to
        // replacements too, including the engine's Menu + Cancel escape.
        use MenuAction::*;
        let action = [
            (input.accept, Confirm),
            (input.up, Up),
            (input.down, Down),
            (controls.pressed(Button::Cancel), Cancel),
            (controls.pressed(Button::Menu), Menu),
            (controls.pressed(Button::Left), Left),
            (controls.pressed(Button::Right), Right),
            (controls.pressed(Button::Ring), Alternate),
            (controls.pressed(Button::PreviousPage), PreviousTab),
            (controls.pressed(Button::NextPage), NextTab),
        ]
        .into_iter()
        .find_map(|(pressed, action)| pressed.then_some(action));
        let sample = FieldInput {
            pressed_buttons: controls.pressed_buttons.union(buttons(pressed)),
            held_buttons: controls.held_buttons.union(buttons(held)),
            direction: [
                controls.direction[0],
                f32::from(held.up) - f32::from(held.down),
            ],
            ..controls
        };
        self.0.advance_title(state, input, sample, action)
    }
}
