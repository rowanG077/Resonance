//! A full party for tests that exercise the menu and party state.
#[path = "menu_fixture.rs"]
mod source;
use resonance_content::session::SessionData;
use resonance_events::party::Party;
pub use source::*;
use std::sync::Arc;

pub fn fixture() -> (Arc<SessionData>, Party) {
    static SOURCE: std::sync::OnceLock<Arc<SessionData>> = std::sync::OnceLock::new();
    let data = SOURCE
        .get_or_init(|| {
            let (_, library) = library_with(|_| Ok(())).unwrap();
            Arc::new(SessionData::prepare(&library, &Default::default()).unwrap())
        })
        .clone();
    let mut party = Party::new(&data, Default::default()).unwrap();
    party.formation = (1..=8).map(character).collect();
    party.members[0].training.technique_uses.insert(arte(3), 7);
    for member in &mut party.members {
        member.training.unison_arte = None;
    }
    (data, party)
}
