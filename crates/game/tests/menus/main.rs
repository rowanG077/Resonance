//! Exercise all menu controllers with one set of script, party and input fixtures.
#[macro_use]
#[path = "../common/mod.rs"]
mod common;

use anyhow::{Context, Result};
use common::{action, field_menu as menu_fixture, gameplay, tech};
use resonance_content::{
    diagnostics::Diagnostics, library::Library, menu_data::MenuData, preparation, prepared::Files,
    session::SessionData,
};
use resonance_events::{EventRuntime, SavedProgress, party::Party};
use resonance_game::{
    field::FieldInput,
    menu::{self, Menu as GameMenu, Page, Resources, Roster},
};
use std::sync::Arc;
use symphonia_constants::{GlobalId, ServiceCue};
use symphonia_script::scenario::known_global_address;

fn opening_menu(resources: Arc<Resources>, page: Page, progress: SavedProgress) -> GameMenu {
    let mut menu = menu_fixture::from_checkpoint(resources, page, progress, true);
    menu.begin_opening();
    menu
}

fn bundled_resources(library: &Library) -> Result<Arc<Resources>> {
    common::menu_resources_with_catalog(
        (*menu_fixture::files(library)?).clone(),
        menu::script::Catalog::stock()?,
    )
}

/// Headless fixtures deliberately omit optional media records.
fn scripted_files(mut snapshot: resonance_content::library::Snapshot) -> Result<Files> {
    preparation::scripts(&mut snapshot, &|| false)?;
    Files::from_snapshot(snapshot, || false, Diagnostics::new(false))
}

/// Both assist shortcuts and chord recording need distinct legal casters.
fn teach_pair(menu: &mut GameMenu, count: usize) -> &mut Party {
    let session = &menu.resources.as_ref().unwrap().session;
    let party = &mut menu.checkpoint.as_mut().unwrap().progress_mut().party;
    for member in &mut party.members[..2] {
        let allowed = &session.characters[&member.character].allowed_techniques;
        member
            .techniques
            .extend(allowed.iter().take(count).cloned());
    }
    party
}

/// Both EX mods start with two gems and a newly learned compound.
fn starting_compound(
    member: &mut resonance_content::characters::Entry,
    level: u8,
    skills: [resonance_content::ex_skills::Key; 2],
    compound: &resonance_content::ex_skills::Key,
) {
    use resonance_content::characters::Gem;
    let initial = member.initial.as_mut().expect("starting character");
    initial.ex_gems = [1, 2]
        .into_iter()
        .zip(skills.map(|skill| Gem {
            level,
            skill: Some(skill),
        }))
        .collect();
    initial.compound_ex_skills = vec![compound.clone()];
    initial.recent_compound_ex_skills = vec![compound.clone()];
}

mod cooking;
mod display_settings;
mod ex_catalogue;
mod ex_skills;
mod item_descriptions;
mod item_statistics;
mod menu_equivalence;
mod menu_mods;
mod new_game_setup;
mod options_catalogue;
mod shops;
mod strategy_catalogue;
mod strategy_page;
mod unison_page;
