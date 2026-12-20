//! Prepare development saves through the same field initialization as loading.
use super::*;
use resonance_content::Required;
use std::{fs, io::Write, path::Path};

pub fn prepare_checkpoint_fixture(
    library: &resonance_content::library::Library,
    checkpoint: FieldCheckpoint,
    output: &Path,
) -> Result<()> {
    (!output.exists()).require("checkpoint fixture already exists")?;
    let bytes = field(library, checkpoint)?;
    fs::File::create_new(output)?.write_all(&bytes)?;
    Ok(())
}

pub(crate) fn field(
    library: &resonance_content::library::Library,
    checkpoint: FieldCheckpoint,
) -> Result<Vec<u8>> {
    let session = new_game::Session::start(library, Some(&checkpoint))?;
    // Restore captures the playable point before queuing the entry script.
    // Once queued, an authored event correctly prevents another checkpoint.
    let state = match session.restored_checkpoint {
        Some(saved) => std::sync::Arc::unwrap_or_clone(saved),
        None => session.field().checkpoint()?,
    };
    let location = format!("Field {}", state.field);
    encode(
        "Oracle checkpoint",
        &location,
        SceneCheckpoint::Field(state),
    )
}

pub(crate) fn encode(label: &str, location: &str, state: SceneCheckpoint) -> Result<Vec<u8>> {
    let header = Header {
        version: resonance_formats::save::VERSION,
        label: label.into(),
        location: location.into(),
        played_ticks: state.played_ticks(),
        saved_unix_seconds: 0,
    };
    resonance_formats::save::encode(&header, &state)
}
