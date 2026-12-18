//! A full party for tests that exercise the menu and party state.
#[path = "menu_fixture.rs"]
mod source;
use resonance_content::{library::Library, menu_data::MenuData, session::SessionData};
use resonance_events::party::Party;
pub use source::*;
use std::sync::Arc;

pub fn fixture() -> (Arc<SessionData>, MenuData, Party) {
    static SOURCE: std::sync::OnceLock<Library> = std::sync::OnceLock::new();
    let library = SOURCE.get_or_init(|| library_with(|_| Ok(())).unwrap().1);
    let files = files(library).unwrap();
    let data = Arc::new(SessionData::load(&files).unwrap());
    let menu = MenuData::load(&files).unwrap();
    let mut party = Party::new(&data, Default::default()).unwrap();
    party.formation = (1..=8).map(character).collect();
    party.members[0].technique_uses.insert(arte(3), 7);
    for member in &mut party.members {
        member.unison_arte = None;
    }
    (data, menu, party)
}
