use super::*;
use resonance_battle::{Battle, Cue};

fn encounter(
    character: u8,
    learned: &[u16],
    overlimit: bool,
) -> Result<(Battle, resonance_battle::ActorId, Files)> {
    let mut fixture = crate::all_party_encounter::ColdEncounter::load()?;
    let mut party = resonance_events::party::Party::new(&fixture.session, Default::default())?;
    let owner =
        native_key::<resonance_content::characters::Entry>(&fixture.files, u32::from(character))?;
    party.formation = vec![owner.clone()];
    party.field_leader = Some(owner.clone());
    party.settings.battle_controls = [0; 4];
    party.settings.preferences.battle_rank = 2;
    for member in &mut party.members {
        member.techniques.clear();
        member.technique_uses.clear();
        member.disabled_techniques.clear();
        member.shortcuts = Default::default();
        member.assist_shortcuts = Default::default();
    }
    let index = party.member_index(&owner).map_err(anyhow::Error::msg)?;
    let member = &mut party.members[index];
    let learned = learned
        .iter()
        .map(|&id| {
            native_key::<resonance_content::arte::document::Entry>(&fixture.files, u32::from(id))
        })
        .collect::<Result<Vec<_>>>()?;
    member.techniques.extend(learned.iter().cloned());
    member.shortcuts[0] = learned.first().cloned();
    member.base_stats[0] = 4096;
    member.hp = 4096;
    member.overlimit = if overlimit { 100 } else { 0 };
    let (_, prepared) = fixture.prepare(&party)?;
    let owner = prepared.results.actors[0].0;
    let mut battle = prepared.core;
    battle.set_diagnostics(resonance_content::diagnostics::Diagnostics::new(true));
    enter_battle(&mut battle)?;
    Ok((battle, owner, fixture.files.clone()))
}

#[path = "martial/attached.rs"]
mod attached;

#[path = "martial/destruction.rs"]
mod destruction;

#[path = "martial/mirage_201.rs"]
mod mirage_201;

#[path = "martial/eagle_dive.rs"]
mod eagle_dive;
