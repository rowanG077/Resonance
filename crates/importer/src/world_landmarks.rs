//! Location labels and the Sand Worm encounter shared by the Steam map and landmarks.
use anyhow::Result;
use std::collections::BTreeMap;

/// Names for internal locations whose source captions are placeholders.
pub fn location_labels() -> Result<BTreeMap<u16, String>> {
    Ok(serde_json::from_str(include_str!(
        "world-location-labels.json"
    ))?)
}

pub fn sandworm_battle(
    formation: resonance_content::battle_rules::FormationKey,
) -> Result<resonance_content::overworld::landmarks::LocationBattle> {
    use symphonia_constants::{ItemId, StoryFlag};
    Ok(resonance_content::overworld::landmarks::LocationBattle {
        formation,
        arena: crate::world_encounters::arena_key(5)?,
        reward: Some(crate::items::source_key(u32::from(
            ItemId::SoulEater.raw(),
        ))?),
        flags: vec![
            StoryFlag::SandWormSoulEaterRewardReceived.raw(),
            StoryFlag::SoulEaterDevilsArmObtained.raw(),
        ],
    })
}
