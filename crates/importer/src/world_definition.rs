//! The overworld entry point references the final owners and their native audio IDs.
use crate::{rel::Rel, scripts::Scenario, world_cinematic_rules};
use anyhow::{Context, Result};
use resonance_content::{
    field_audio::document as audio,
    overworld::{CinematicAudio, document as world},
};
use std::{collections::BTreeSet, fs, path::Path};
use symphonia_constants::MusicId;
use symphonia_script::NativeCall;

pub fn cook(root: &Path, library: &Path) -> Result<()> {
    let script = fs::read(root.join("disc1/files/field_sil.so"))?;
    let scenario = Scenario::read(&script).context("world scenario")?;
    let rel = Rel::read(fs::read(root.join("disc1/files/US_r_Top2field.rel"))?)?;
    let scenes = world_cinematic_rules::read(&rel)?;

    // These four native world travel tracks are selected by world state outside
    // scenario bytecode, so the scenario's explicit music calls are additive.
    let mut music: BTreeSet<u32> = [
        MusicId::TheLandOfSylvarant,
        MusicId::WalkingOnTetheAlla,
        MusicId::TripOnTheShip,
        MusicId::AviatorsRheaBird,
    ]
    .into_iter()
    .map(|id| u32::from(id.raw()))
    .collect();
    music.extend(scenario.ids(NativeCall::AudioCommand, 0)?);

    let mut effects = scenario.effects()?;
    effects.extend(world_cinematic_rules::retained_sounds()?);
    let mut voices = scenario.voices()?;
    for scene in scenes.values() {
        voices.extend(scene.dialogue.iter().map(|line| line.voice));
        for sound in scene
            .presentation
            .initial_audio
            .iter()
            .chain(scene.presentation.audio.iter().map(|event| &event.action))
            .chain(&scene.presentation.end_audio)
            .filter_map(CinematicAudio::sound)
        {
            effects.insert(u32::try_from(*sound)?);
        }
    }
    let definition = world::Definition {
        script: "world/scenario.sym".into(),
        messages: (!scenario.messages.is_empty()).then(|| "world/messages.jsonc".into()),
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
    };
    definition.validate()?;
    crate::output::json(&library.join(world::PATH), &definition)
}
