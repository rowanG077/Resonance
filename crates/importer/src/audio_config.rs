//! Small shared audio settings kept apart from individual recordings and cues.
use crate::{audio_music, dol, output};
use anyhow::{Context, Result};
use resonance_content::{field_audio::mix::Mix, startup};
use std::{collections::BTreeMap, fs, path::Path};
use symphonia_constants::EffectId;

/// Menu actions bind directly to the four named resident sound cues.
pub fn cook_menu_audio(_root: &Path, library: &Path) -> Result<()> {
    let cues = [
        ("back", EffectId::Cancel),
        ("confirm", EffectId::Confirm),
        ("error", EffectId::Error),
        ("navigate", EffectId::Navigate),
    ]
    .into_iter()
    .map(|(action, id)| {
        Ok((
            action.to_owned(),
            resonance_content::sound::Key::new(format!(
                "audio/sounds/effects/{}",
                id.resource_name().unwrap()
            ))?,
        ))
    })
    .collect::<Result<BTreeMap<_, _>>>()?;
    let document = startup::Cues {
        version: startup::VERSION,
        reverbs: None,
        cues,
    };
    let target = library.join("audio/menu.jsonc");
    output::json(&target, &document)?;
    Ok(())
}

/// Publish the shared mix from the executable's reverb and volume tables.
pub fn cook_mix_audio(root: &Path, library: &Path) -> Result<()> {
    let exe = fs::read(root.join("disc1/sys/main.dol"))?;
    let field_reverbs = audio_music::reverbs(&exe, 1)?;
    let battle_reverbs = audio_music::reverbs(&exe, 2)?;
    let volume = audio_music::tables(&exe)?.mix.volume;
    let settings = dol::slice(&exe, 0x801f_9bc4, 128)?;
    let attenuation = dol::slice(&exe, 0x802b_4680, 1000)?;
    let voice_gains = settings
        .iter()
        .map(|&setting| {
            let index = (usize::from(setting) * 10).min(999);
            let control = usize::from(attenuation[index]);
            volume
                .get(control)
                .copied()
                .with_context(|| format!("invalid native voice control {control}"))
        })
        .collect::<Result<Vec<_>>>()?;
    let mix = Mix::from_native(voice_gains, field_reverbs, battle_reverbs)?;
    let target = library.join(resonance_content::field_audio::mix::PATH);
    output::json(&target, &mix)?;
    Ok(())
}

/// One synthesis table shared by all editable effect and battle cue recipes.
pub fn cook_synthesis_audio(root: &Path, library: &Path) -> Result<()> {
    let exe = fs::read(root.join("disc1/sys/main.dol"))?;
    let tables = audio_music::tables(&exe)?;
    let target = library.join(resonance_audio::effect::recipe::TABLES);
    output::json(&target, &tables)?;
    Ok(())
}
