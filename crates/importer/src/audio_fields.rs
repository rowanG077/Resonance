//! Bind a field's editable scenario to named music, effects, speech and movies.
use crate::prelude::*;
use crate::{field_core::Field, script::Media};
use resonance_content::{
    field_audio::{FOOTSTEP_EFFECTS, ServiceCue, document as audio},
    movie,
    resources::Key,
    startup,
};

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

/// Publish once after scripts and the ending have added their selectors.
pub(crate) fn publish(library: &Path, banks: &AudioBindings) -> Result<()> {
    library.save(audio::MUSIC, &banks.music)?;
    library.save(audio::SPEECH, &banks.voices)?;
    library.save(audio::EFFECTS, &banks.sounds)
}

/// World and battle event scripts request their own effects before expanding a dynamic call.
pub(crate) fn scripted(
    job: Import<'_>,
    banks: &mut AudioBindings,
    media: Media,
) -> Result<audio::Definition> {
    crate::audio_effects::bind_unused(job, &mut banks.sounds, &media.effects)?;
    scene(banks, media, None)
}

fn scene(banks: &AudioBindings, media: Media, field: Option<u32>) -> Result<audio::Definition> {
    let context = |role, error: anyhow::Error| match field {
        Some(id) => error.context(format!("field {id} {role}")),
        None => error,
    };
    let music = select(media.music, &banks.music).map_err(|e| context("music", e))?;
    let speech = select(media.voices, &banks.voices).map_err(|e| context("speech", e))?;
    let effects = if media.dynamic_effects {
        banks.sounds.iter().map(|(_, key)| key.clone()).collect()
    } else {
        read_table(media.effects, |id| banks.sounds.target(id).cloned())?
    };
    Ok(audio::Definition {
        music,
        speech,
        effects,
        ..Default::default()
    })
}

pub(crate) fn cook(job: Import<'_>, fields: Vec<Field>, banks: &mut AudioBindings) -> Result<()> {
    let movies: NativeBindings<movie::Definition> = job.output.load(movie::BINDINGS)?;
    let title: startup::Definition = job.output.load(startup::PATH)?;
    let mut requested = BTreeSet::from_iter(services());
    for field in &fields {
        requested.extend(&field.selectors.audio.effects);
    }
    // Resolve every selector before expanding dynamic choices, independent of field order.
    crate::audio_effects::bind_unused(job, &mut banks.sounds, &requested)?;
    for Field {
        id,
        key,
        selectors: mut media,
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
        let mut selected = scene(banks, media.audio, Some(id))?;
        if media.dynamic_voice_call {
            selected.speech.extend(
                banks
                    .voices
                    .iter()
                    .filter(|(id, _)| *id >= 1 << 16)
                    .map(|(_, key)| key.clone()),
            );
        }
        selected.reverbs = field.audio.reverbs;
        field.audio = selected;
        job.output.publish(&key, &field)?;
    }
    Ok(())
}
