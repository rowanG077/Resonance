//! Final field entry point, assembled from its native script and cooked resources.
use crate::{audio_speech, field_core, scripts::Scenario};
use anyhow::{Context, Result, ensure};
use resonance_content::{field::document::Definition, field_audio::document as audio};
use std::{
    collections::{BTreeMap, BTreeSet},
    path::Path,
};
use symphonia_script::NativeCall;

/// Publish a field only after its script, scene, collision and actors are present.
pub fn cook(extracted: &Path, library: &Path, id: u32) -> Result<()> {
    ensure!(
        (id as usize) < field_core::FIELD_COUNT,
        "invalid field ID {id}"
    );
    let root = format!("fields/{}", field_core::field_name(id as usize));
    let script = format!("{root}/scenario.sym");
    let scene = format!("{root}/scene.jsonc");
    let actors = format!("{root}/actors.jsonc");
    let collision = format!("{root}/collision.glb");
    for path in [&script, &scene, &actors] {
        ensure!(
            crate::authoring::document_exists(library, path),
            "field {id} lacks {path}"
        );
    }
    ensure!(
        crate::authoring::document_exists(library, "fields/settings.jsonc"),
        "field {id} lacks shared field settings"
    );
    let (_, archive) = field_core::read(extracted, id)?;
    let bytes = crate::field_gameplay::prepare(
        id as usize,
        field_core::optional_section(&archive, 6)?.context("native field scenario is absent")?,
    )?;
    let scenario = Scenario::read(&bytes).with_context(|| format!("field {id} scenario"))?;
    let messages_path = format!("{root}/messages.jsonc");
    if !scenario.messages.is_empty() {
        ensure!(
            crate::authoring::document_exists(library, &messages_path),
            "field {id} lacks {messages_path}"
        );
    }
    let music = scenario.ids(NativeCall::AudioCommand, 0)?;
    let effects = scenario.effects()?;
    let voices = scenario.voices()?;
    let movies = scenario.ids(NativeCall::PlayMovieBlocking, 0)?;
    let rates = if voices.is_empty() {
        BTreeMap::new()
    } else {
        audio_speech::speech_playback_rates(extracted, voices.iter().copied())?
    };
    let mut speech = BTreeMap::<Option<u32>, BTreeSet<u32>>::new();
    for voice in voices {
        speech
            .entry(rates.get(&voice).copied())
            .or_default()
            .insert(voice);
    }
    let collision_data = field_core::collision(&archive)?;
    let definition = Definition {
        entry: None,
        script,
        messages: (!scenario.messages.is_empty()).then_some(messages_path),
        scene,
        collision: collision_data
            .ground
            .iter()
            .chain(&collision_data.regions)
            .any(|group| !group.triangles.is_empty())
            .then_some(collision),
        actors,
        audio: audio::Definition {
            music: crate::authoring::native_keys(library, audio::MUSIC, music)?,
            effects: crate::authoring::native_keys(library, audio::EFFECTS, effects)?,
            speech: speech
                .into_iter()
                .map(|(sample_rate, ids)| {
                    Ok(audio::Speech {
                        ids: crate::authoring::native_keys(library, audio::SPEECH, ids)?,
                        sample_rate,
                    })
                })
                .collect::<Result<_>>()?,
            ..Default::default()
        },
        movies: crate::authoring::native_keys(library, "bindings/movies.jsonc", movies)?,
        battle_music: (id == 0x20c)
            .then(|| crate::authoring::native_key(library, audio::MUSIC, 92))
            .transpose()?,
        ring_scenery: match id {
            412..=415 => resonance_content::field::RingScenery::Bomb,
            492..=498 => resonance_content::field::RingScenery::Bubble,
            511..=518 => resonance_content::field::RingScenery::Sunlight,
            _ => resonance_content::field::RingScenery::None,
        },
    };
    crate::output::resource(
        library,
        &resonance_content::field::document::Key::new(root)?,
        &definition,
    )
}
