#[path = "menu_party.rs"]
mod party;
pub use party::*;
use resonance_content::{menu_data::MenuData, session::SessionData};
use resonance_events::{SavedProgress, input::Button, party::Party};
use resonance_game::{
    Checkpoint,
    field::{FieldCheckpoint, FieldInput},
    menu::{Menu, Page, Resources},
};
use std::sync::Arc;

pub fn field_menu(
    page: Page,
    session: Arc<SessionData>,
    data: impl Into<Arc<MenuData>>,
    party: Party,
) -> Menu {
    let checkpoint = Checkpoint::Field(FieldCheckpoint {
        allow_incomplete_scripts: false,
        new_game_plus: false,
        field: session.initial.start_field.clone(),
        position: [0.; 3],
        heading: 0.,
        camera: None,
        played_ticks: 0,
        progress: SavedProgress::new(party),
    });
    let mut menu = Menu::new(page, Some(checkpoint), false);
    menu.resources = Some(Arc::new(Resources {
        session,
        data: data.into(),
        files: Default::default(),
        scripts: Some(resonance_game::menu::script::Catalog::stock().unwrap()),
    }));
    menu
}

#[allow(dead_code)]
#[track_caller]
pub fn press(menu: &mut Menu, buttons: impl IntoIterator<Item = Button>) -> Option<i16> {
    let mut cue = None;
    for button in buttons {
        cue = menu.step(FieldInput {
            pressed_buttons: [button].into(),
            ..Default::default()
        });
        if let Some(error) = menu.take_failure() {
            panic!("{button:?}: {error:#}");
        }
    }
    cue
}
