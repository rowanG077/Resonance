use anyhow::Result;
use resonance_content::{
    battle_voice::Sound,
    field_audio::document::{EFFECTS, SPEECH},
    resources::NativeBindings,
    sound,
};
use std::path::Path;

pub fn sound_keys(library: &Path) -> Result<impl Fn(Sound) -> Result<sound::Key>> {
    let effects: NativeBindings<sound::Definition> = crate::authoring::read_json(library, EFFECTS)?;
    let voices: NativeBindings<sound::Definition> = crate::authoring::read_json(library, SPEECH)?;
    Ok(move |sound| match sound {
        Sound::Cue(id) => effects.target(id.into()).cloned(),
        Sound::Stream(id) => voices.target(id.into()).cloned(),
        Sound::Named(_) => anyhow::bail!("prepared sound in native battle input"),
    })
}
