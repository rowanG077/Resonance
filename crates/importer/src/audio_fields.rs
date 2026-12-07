//! Bind a field's editable scenario to named music, effects, speech and movies.
use crate::prelude::*;
use crate::{
    field_core::Field,
    script::{Media, Script},
};
use resonance_content::{
    field_audio::{FOOTSTEP_EFFECTS, ServiceCue, document as audio},
    movie, music,
    resources::Key,
    sound, startup,
};
use symphonia_constants::{CasinoCue, SessionCommand};
use symphonia_script::{NativeCall, scenario};

/// Keep selectors until the recording and movie bindings are available.
pub(crate) struct Selectors {
    audio: Media,
    movies: Vec<Option<i32>>,
    dynamic_voice_call: bool,
}

impl Selectors {
    pub(crate) fn read(script: &Script) -> Result<Self> {
        // Field PlayVoice ignores selectors without an archive in the high
        // word. Dialogue controls can select any voice, including a bare ID.
        let mut audio = script.media()?;
        let dynamic_voice_call = audio.voices.contains(&None);
        audio
            .voices
            .retain(|voice| voice.is_some_and(|id| id >= 1 << 16));
        audio.voices.extend(&script.voices);
        let mut movies = map_rows(
            script.known(NativeCall::PlayMovieBlocking)?.into_values(),
            |args| args[0],
        );
        let sessions =
            scenario::calls::decoded_arguments(&script.analysis, NativeCall::ConfigureSession)?;
        for args in sessions.into_values() {
            if args[0].is_none_or(|command| command == SessionCommand::ReplayMovie.raw()) {
                movies.push(args[1]);
            }
            if args[0].is_none_or(|command| command == SessionCommand::Casino.raw()) {
                audio.effects.extend(
                    CasinoCue::ALL
                        .iter()
                        .filter_map(|cue| u32::try_from(cue.raw()).ok()),
                );
            }
        }
        Ok(Self {
            audio,
            movies,
            dynamic_voice_call,
        })
    }
}

/// Resolve native selectors against the staged bindings directly. A dynamic
/// call includes every recording but does not excuse later invalid selectors.
fn select<T: Resource>(
    values: impl IntoIterator<Item = Option<i32>>,
    bindings: &NativeBindings<T>,
) -> Result<BTreeSet<Key<T>>> {
    let mut keys = BTreeSet::new();
    let mut dynamic = false;
    for value in values {
        match value {
            Some(id) if id >= 0 => {
                let key = bindings
                    .find(id as u32)
                    .with_context(|| format!("unmapped media ID {id}"))?;
                keys.insert(key.clone());
            }
            Some(_) => (), // Stop/pause/resume sentinels do not select recordings.
            None => dynamic = true,
        }
    }
    if dynamic {
        keys.extend(bindings.iter().map(|(_, key)| key.clone()));
    }
    Ok(keys)
}

pub(crate) fn services() -> impl Iterator<Item = u32> {
    FOOTSTEP_EFFECTS
        .into_iter()
        .chain(ServiceCue::ALL.iter().map(|cue| *cue as u32))
}

pub(crate) struct Recordings {
    pub music: NativeBindings<music::Definition>,
    pub effects: NativeBindings<sound::Definition>,
    pub speech: NativeBindings<sound::Definition>,
}

impl Recordings {
    /// Bind out-of-range selectors before expanding dynamic choices, so
    /// silence aliases are independent of the order of scenes within a pass.
    pub fn read(
        source: &Source,
        library: &Path,
        requested: impl IntoIterator<Item = u32>,
    ) -> Result<Self> {
        Ok(Self {
            music: library.load(audio::MUSIC)?,
            speech: library.load(audio::SPEECH)?,
            effects: crate::audio_effects::bind_unused(source, library, requested)?,
        })
    }

    pub fn scene(&self, media: Media, field: Option<u32>) -> Result<audio::Definition> {
        let context = |role, error: anyhow::Error| match field {
            Some(id) => error.context(format!("field {id} {role}")),
            None => error,
        };
        let music = select(media.music, &self.music).map_err(|e| context("music", e))?;
        let speech = select(media.voices, &self.speech).map_err(|e| context("speech", e))?;
        let effects = if media.dynamic_effects {
            self.effects.iter().map(|(_, key)| key.clone()).collect()
        } else {
            read_table(media.effects, |id| self.effects.target(id).cloned())?
        };
        Ok(audio::Definition {
            music,
            speech,
            effects,
            ..Default::default()
        })
    }
}

pub(crate) fn cook(source: &Source, library: &Path, fields: Vec<Field>) -> Result<()> {
    let movies: NativeBindings<movie::Definition> = library.load(movie::BINDINGS)?;
    let title: startup::Definition = library.load(startup::PATH)?;
    let requested = fields
        .iter()
        .flat_map(|field| field.media.audio.effects.iter().copied());
    let banks = Recordings::read(source, library, services().chain(requested))?;
    for Field {
        id,
        key,
        mut media,
        definition: mut field,
        ..
    } in fields
    {
        let opening = media.movies.contains(&Some(0))
            || (media.movies.contains(&None) && movies.find(0).is_some());
        field.movies =
            select(media.movies, &movies).with_context(|| format!("field {id} movies"))?;
        if let Some(alternate) = title.alternate_opening.filter(|_| opening) {
            field.movies.insert(movies.target(alternate)?.clone());
        }
        if id == 0x20c {
            field.battle_music = Some(banks.music.target(92)?.clone());
        }
        media.audio.effects.extend(services());
        let mut selected = banks.scene(media.audio, Some(id))?;
        if media.dynamic_voice_call {
            selected.speech.extend(
                banks
                    .speech
                    .iter()
                    .filter(|(id, _)| *id >= 1 << 16)
                    .map(|(_, key)| key.clone()),
            );
        }
        selected.reverbs = field.audio.reverbs;
        field.audio = selected;
        library.publish(&key, &field)?;
    }
    Ok(())
}
