//! Bind a field's editable scenario to named music, effects, speech and movies.
use crate::{
    field_core::Field,
    script_audio::{Script, select},
    source::Source,
};
use anyhow::{Context, Result};
use resonance_content::{
    field::document::Definition,
    field_audio::{FOOTSTEP_EFFECTS, ServiceCue, document as audio},
    movie, music,
    resources::{Key, NativeBindings, Resource},
    sound, startup,
};
use resonance_importer::{authoring::read_json, output};
use std::{collections::BTreeSet, path::Path};
use symphonia_constants::{CasinoCue, SessionCommand};
use symphonia_script::{NativeCall, scenario};

/// Keep selectors until the recording and movie bindings are available.
pub(crate) struct Selectors {
    music: Vec<Option<i32>>,
    movies: Vec<Option<i32>>,
    speech: Vec<Option<i32>>,
    dynamic_voice_call: bool,
    effects: BTreeSet<u32>,
    dynamic_effects: bool,
}

impl Selectors {
    pub(crate) fn read(script: &Script) -> Result<Self> {
        // Field PlayVoice ignores selectors without an archive in the high
        // word. Dialogue controls can select any voice, including a bare ID.
        let mut speech = script.arguments(NativeCall::PlayVoice, 0)?;
        let dynamic_voice_call = speech.contains(&None);
        speech.retain(|value| value.is_some_and(|id| id >= 1 << 16));
        speech.extend(&script.voices);
        let mut effects = BTreeSet::new();
        let dynamic_effects = script.effects(&mut effects)?;
        let mut movies = script.arguments(NativeCall::PlayMovieBlocking, 0)?;
        let sessions =
            scenario::calls::decoded_arguments(&script.analysis, NativeCall::ConfigureSession)?;
        for args in sessions.into_values() {
            if args[0].is_none_or(|command| command == SessionCommand::ReplayMovie.raw()) {
                movies.push(args[1]);
            }
            if args[0].is_none_or(|command| command == SessionCommand::Casino.raw()) {
                effects.extend(
                    CasinoCue::ALL
                        .iter()
                        .filter_map(|cue| u32::try_from(cue.raw()).ok()),
                );
            }
        }
        Ok(Self {
            music: script.arguments(NativeCall::AudioCommand, 0)?,
            movies,
            speech,
            dynamic_voice_call,
            effects,
            dynamic_effects,
        })
    }
}

fn resolve<T: Resource>(
    bindings: &NativeBindings<T>,
    ids: &BTreeSet<u32>,
) -> Result<BTreeSet<Key<T>>> {
    ids.iter().map(|&id| bindings.target(id).cloned()).collect()
}

pub(crate) fn cook(source: &Source, library: &Path, fields: Vec<Field>) -> Result<()> {
    let music: NativeBindings<music::Definition> = read_json(library, audio::MUSIC)?;
    let speech: NativeBindings<sound::Definition> = read_json(library, audio::SPEECH)?;
    let movies: NativeBindings<movie::Definition> = read_json(library, movie::BINDINGS)?;
    let title: startup::Definition = read_json(library, startup::PATH)?;
    let songs = music.iter().map(|(id, _)| id).collect();
    let voices = speech.iter().map(|(id, _)| id).collect();
    let movie_ids = movies.iter().map(|(id, _)| id).collect();
    let mut common = BTreeSet::from(FOOTSTEP_EFFECTS);
    common.extend(ServiceCue::ALL.iter().map(|cue| *cue as u32));
    // Bind every out-of-range selector before expanding dynamic choices, so
    // fields see the same recordings and silence aliases regardless of import order.
    let sounds = crate::audio_effects::bind_unused(
        source,
        library,
        common
            .iter()
            .chain(fields.iter().flat_map(|field| &field.media.effects))
            .copied(),
    )?;
    let effects = sounds.iter().map(|(id, _)| id).collect();
    for Field {
        id, key, mut media, ..
    } in fields
    {
        let mut field: Definition = read_json(library, &key.entry_path())?;
        let mut selected =
            select(media.movies, &movie_ids).with_context(|| format!("field {id} movies"))?;
        if selected.contains(&0) {
            selected.extend(title.alternate_opening);
        }
        field.movies = resolve(&movies, &selected)?;
        let selected = select(media.music, &songs).with_context(|| format!("field {id} music"))?;
        field.audio.music = resolve(&music, &selected)?;
        if id == 0x20c {
            field.battle_music = Some(music.target(92)?.clone());
        }
        let mut requested =
            select(media.speech, &voices).with_context(|| format!("field {id} speech"))?;
        if media.dynamic_voice_call {
            requested.extend(voices.range((1 << 16)..));
        }
        field.audio.speech.clear();
        if !requested.is_empty() {
            field.audio.speech.push(audio::Speech {
                ids: resolve(&speech, &requested)?,
                sample_rate: None,
            });
        }
        let ids = if media.dynamic_effects {
            &effects
        } else {
            media.effects.extend(&common);
            &media.effects
        };
        field.audio.effects = resolve(&sounds, ids)?;
        output::resource(library, &key, &field)?;
    }
    Ok(())
}
