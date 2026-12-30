//! Field layout and ring behavior, before resolving media selectors.
use resonance_content::field::document::{Definition, Key};

pub fn base(id: u32, key: &Key, collision: Option<String>) -> Definition {
    Definition {
        entry: None,
        interactions: Vec::new(),
        script: format!("{key}/scenario.sym"),
        scene: format!("{key}/scene.jsonc"),
        actors: format!("{key}/actors.jsonc"),
        collision,
        audio: Default::default(),
        movies: Default::default(),
        battle_music: None,
        ring_scenery: match id {
            412..=415 => resonance_content::field::RingScenery::Bomb,
            492..=498 => resonance_content::field::RingScenery::Bubble,
            511..=518 => resonance_content::field::RingScenery::Sunlight,
            _ => resonance_content::field::RingScenery::None,
        },
    }
}
