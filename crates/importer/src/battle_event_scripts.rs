//! Original battle programs retain distinct native source owners.
use crate::output;
use anyhow::{Context, Result};
use resonance_content::{battle_event::document, resources::NativeBindings};
use std::path::Path;
use symphonia_constants::BattleEventId;

pub fn owner(event: BattleEventId) -> Result<String> {
    let name = event.resource_name().context("battle event has no name")?;
    let root = if matches!(
        event,
        BattleEventId::VidarrOpening | BattleEventId::VidarrRescue
    ) {
        "battle/events"
    } else {
        "battle/scripts"
    };
    Ok(format!("{root}/{name}"))
}

pub fn write_bindings(library: &Path) -> Result<()> {
    let playable = [BattleEventId::VidarrOpening, BattleEventId::VidarrRescue]
        .into_iter()
        .map(|event| Ok((u32::from(event.raw()), document::Key::new(owner(event)?)?)))
        .collect::<Result<Vec<_>>>()?;
    output::json(
        &library.join(document::MAPPINGS),
        &NativeBindings::new(playable)?,
    )?;
    Ok(())
}
