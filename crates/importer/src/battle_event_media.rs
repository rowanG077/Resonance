//! Battle events share actor resources and bindings.
use anyhow::Result;
use resonance_content::{
    battle_audio::Selection,
    battle_event::document::{Definition, Key},
};
use std::{collections::BTreeMap, path::Path};
use symphonia_constants::BattleEventId;

pub fn actor_path(name: &str) -> String {
    format!("battle/events/actors/{name}/actor.jsonc")
}

/// Both battle programs select the same actor resources on both editions.
pub fn write_event(library: &Path, event: BattleEventId, audio: Selection) -> Result<()> {
    let mut actors = BTreeMap::from([
        (1, actor_path("lloyd")),
        (2, actor_path("colette")),
        (3, actor_path("genis")),
        (17, actor_path("vidarr")),
    ]);
    match event {
        BattleEventId::VidarrOpening => actors.insert(0x2005d, actor_path("soldier")),
        BattleEventId::VidarrRescue => actors.insert(9, actor_path("kratos")),
        _ => anyhow::bail!("unknown event media owner"),
    };
    let key = Key::new(crate::battle_event_scripts::owner(event)?)?;
    let definition = Definition {
        script: format!("{key}/scenario.sym"),
        blink: None,
        audio,
        actors,
    };
    crate::output::resource(library, &key, &definition)
}
