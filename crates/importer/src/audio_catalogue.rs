//! One shared lookup for the native field and battle sound effect banks.
use crate::audio_effects;
use anyhow::{Result, ensure};
use resonance_content::{field_audio::document::EFFECTS, resources::NativeBindings, sound};
use std::path::Path;

pub fn cook(root: &Path, library: &Path) -> Result<()> {
    let mut entries = audio_effects::cook_effects(root, library, None)?;
    for (id, target) in audio_effects::cook_battle_cues(root, library, None)? {
        ensure!(
            entries.insert(id, target).is_none(),
            "duplicate audio cue ID {id}"
        );
    }
    crate::output::json(
        &library.join(EFFECTS),
        &NativeBindings::<sound::Definition>::new(entries)?,
    )
}
