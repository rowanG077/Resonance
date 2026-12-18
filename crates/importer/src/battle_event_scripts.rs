//! Original battle programs retain distinct native source owners.
use crate::output;
use anyhow::{Context, Result};
use std::{fs, path::Path};
use symphonia_constants::BattleEventId;

fn program(root: &Path, library: &Path, owner: &str, bytes: &[u8]) -> Result<()> {
    crate::scripts::scenario(
        root,
        library,
        owner,
        bytes,
        symphonia_script_compiler::scenario::Context::Battle,
    )
}

/// Preserve all declared native programs. Only events 2/3 have playable actor recipes.
pub fn cook(root: &Path, library: &Path, selected: Option<u16>) -> Result<()> {
    if let Some(id) = selected {
        BattleEventId::try_from(id)?;
    }
    for event in BattleEventId::ALL
        .iter()
        .filter(|event| selected.is_none_or(|wanted| wanted == event.raw()))
    {
        let id = event.raw();
        let source = root.join(format!("disc1/files/btl_ev{id:03}.so"));
        let bytes = fs::read(&source).with_context(|| format!("read {}", source.display()))?;
        let owner = format!(
            "battle/{}/{}",
            if matches!(id, 2 | 3) {
                "events"
            } else {
                "scripts"
            },
            event.resource_name().unwrap()
        );
        program(root, library, &owner, &bytes)?;
    }
    if selected.is_none() {
        program(
            root,
            library,
            "battle/scripts/common",
            &fs::read(root.join("disc1/files/btl.so"))?,
        )?;
    }
    let playable = [BattleEventId::VidarrOpening, BattleEventId::VidarrRescue]
        .into_iter()
        .map(|event| {
            Ok((
                u32::from(event.raw()),
                resonance_content::battle_event::document::Key::new(format!(
                    "battle/events/{}",
                    event.resource_name().unwrap()
                ))?,
            ))
        })
        .collect::<Result<Vec<_>>>()?;
    output::json(
        &library.join("bindings/battle-events.jsonc"),
        &resonance_content::resources::NativeBindings::new(playable)?,
    )?;
    Ok(())
}
