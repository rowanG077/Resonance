//! The overworld entry point references the final owners and their native audio IDs.
use anyhow::Result;
use resonance_content::{
    field_audio::document as audio,
    overworld::{CinematicAudio, document as world},
};
use std::{collections::BTreeSet, path::Path};
use symphonia_constants::MusicId;

/// Merge scenario, travel and cinematic audio in the same named world entry.
pub fn publish(
    library: &Path,
    mut music: BTreeSet<u32>,
    mut effects: BTreeSet<u32>,
    mut voices: BTreeSet<u32>,
    scenes: &std::collections::BTreeMap<u16, crate::world_cinematics::SceneRule>,
    sky_fog_colors: [[u8; 3]; 2],
) -> Result<()> {
    music.extend(
        [
            MusicId::TheLandOfSylvarant,
            MusicId::WalkingOnTetheAlla,
            MusicId::TripOnTheShip,
            MusicId::AviatorsRheaBird,
        ]
        .map(|id| u32::from(id.raw())),
    );
    for scene in scenes.values() {
        voices.extend(scene.dialogue.iter().map(|line| line.voice));
        for sound in scene
            .presentation
            .actions()
            .filter_map(CinematicAudio::sound)
        {
            effects.insert(u32::try_from(*sound)?);
        }
    }
    let definition = world::Definition {
        script: "world/scenario.sym".into(),
        audio: audio::Definition {
            music: crate::authoring::native_keys(library, audio::MUSIC, music)?,
            effects: crate::authoring::native_keys(library, audio::EFFECTS, effects)?,
            speech: (!voices.is_empty())
                .then_some(audio::Speech {
                    ids: crate::authoring::native_keys(library, audio::SPEECH, voices)?,
                    sample_rate: None,
                })
                .into_iter()
                .collect(),
            ..Default::default()
        },
        rheairds_item: Some(crate::items::source_key(58)?),
        movement: "world/movement.jsonc".into(),
        encounters: "world/encounters.jsonc".into(),
        continents: [
            (
                resonance_content::overworld::World::Sylvarant,
                "world/sylvarant/continent.jsonc".into(),
            ),
            (
                resonance_content::overworld::World::TetheAlla,
                "world/tethe-alla/continent.jsonc".into(),
            ),
        ]
        .into(),
        dust: std::array::from_fn(|index| format!("world/effects/dust-{index}.ktx2")),
        skies: [
            world::ModelKey::new("world/models/skies/normal")?,
            world::ModelKey::new("world/models/skies/late")?,
        ],
        sky_fog_colors,
    };
    definition.validate()?;
    crate::output::json(&library.join(world::PATH), &definition)
}
