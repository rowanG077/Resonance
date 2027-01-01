//! Original battle programs retain distinct native source owners.
use crate::prelude::*;
use resonance_content::battle_event::document;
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
    let playable = read_rows(
        [BattleEventId::VidarrOpening, BattleEventId::VidarrRescue],
        |event| Ok((u32::from(event.raw()), document::Key::new(owner(event)?)?)),
    )?;
    library.save(document::MAPPINGS, &NativeBindings::new(playable)?)?;
    Ok(())
}
