//! Shared battle setup, from minimal poses to the installed field-to-battle handoff.
use super::{Package, loading, new_game};
pub(crate) use crate::battle_frame::{actor_id, emitted, model, roster, weapon};
use crate::test_support::await_preparation;
use anyhow::Result;
use resonance_content::{library::Snapshot, session::SessionData};
use resonance_events::{
    battle::{Request, Setup},
    party::Party,
};

pub(crate) fn snapshot(game: &resonance_game::menu::Resources) -> Snapshot<'static> {
    game.session
        .namespace
        .prepare(game.files.diagnostics().clone(), &|| false)
}

pub(super) fn party(data: &SessionData, members: &[u32]) -> Result<Party> {
    let mut party = Party::new(data, Default::default())?;
    party.formation = crate::test_support::formation(&data.namespace, members.iter().copied())?;
    party.field_leader = party.formation.first().cloned();
    Ok(party)
}

pub(super) fn request(session: &mut new_game::Session, setup: Setup) -> Result<Request> {
    let world = &mut session.events.world;
    world.request_battle(setup).map_err(anyhow::Error::msg)?;
    Ok(world
        .battle_request
        .take()
        .expect("world published no request"))
}
pub(super) fn prepare(
    session: &new_game::Session,
    request: &Request,
    resident: &loading::Resident,
) -> Result<Package> {
    let entry = super::capture_entry(session, request, resident)?;
    await_preparation(&super::prepare_entry(entry, resident)?)
}
