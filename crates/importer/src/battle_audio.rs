//! Battle playback settings from the native battle module and voice headers.
use crate::{audio_speech, rel::Rel};
use anyhow::{Result, ensure};
use resonance_content::{
    battle_audio::document::{Definition, PATH},
    battle_voice::Sound,
    field_audio::document::{EFFECTS, SPEECH, Speech},
    resources::NativeBindings,
    sound,
};
use std::{collections::BTreeSet, fs, path::Path};

pub(crate) const VOICE_CUE_BASE: u16 = 501;

/// A battle actor voice selector uses zero for silence and bit 15 for streamed speech.
pub(crate) fn decode_voice<T>(
    encoded: u16,
    cue: impl FnOnce(u16) -> T,
    stream: impl FnOnce(u16) -> T,
) -> Option<T> {
    match encoded {
        0 => None,
        value if value & 0x8000 != 0 => Some(stream(value & 0x7fff)),
        value => Some(cue(value + VOICE_CUE_BASE)),
    }
}

pub(crate) fn voice(encoded: u16) -> Option<Sound> {
    decode_voice(encoded, Sound::Cue, Sound::Stream)
}

pub(crate) fn sound_keys(library: &Path) -> Result<impl Fn(Sound) -> Result<sound::Key>> {
    let effects: NativeBindings<sound::Definition> = crate::authoring::read_json(library, EFFECTS)?;
    let voices: NativeBindings<sound::Definition> = crate::authoring::read_json(library, SPEECH)?;
    Ok(move |sound| match sound {
        Sound::Cue(id) => effects.target(id.into()).cloned(),
        Sound::Stream(id) => voices.target(id.into()).cloned(),
        Sound::Named(_) => anyhow::bail!("prepared sound in native battle input"),
    })
}

/// Publish the one battle audio configuration. Voice IDs and clocks come from
/// native archive metadata, without decoding or writing any recordings.
pub fn cook(root: &Path, library: &Path) -> Result<()> {
    let module = Rel::read(fs::read(root.join("disc1/files/US_r_Top2Btl.rel"))?)?;
    let spatial = |offset| -> Result<[f32; 5]> {
        let bytes = module.slice(4, offset, 20)?;
        let mut values = [0.0; 5];
        for (index, value) in values.iter_mut().enumerate() {
            *value = f32::from_be_bytes(bytes[index * 4..index * 4 + 4].try_into()?);
        }
        Ok(values)
    };
    let rates = audio_speech::speech_playback_rates(root, audio_speech::speech_ids(root)?)?;
    ensure!(
        rates.values().all(|&rate| rate == 32_028),
        "unexpected native battle speech clock"
    );
    let ids = rates.into_keys().collect::<BTreeSet<_>>();
    let definition = Definition {
        speech_rates: if ids.is_empty() {
            Vec::new()
        } else {
            vec![Speech {
                ids: crate::authoring::native_keys(
                    library,
                    resonance_content::field_audio::document::SPEECH,
                    ids,
                )?,
                sample_rate: Some(32_028),
            }]
        },
        reverbs: None,
        effect_spatial: spatial(0x4d8)?,
        voice_spatial: spatial(0x4668)?,
    };
    crate::output::json(&library.join(PATH), &definition)
}
