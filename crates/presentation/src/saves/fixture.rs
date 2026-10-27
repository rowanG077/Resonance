//! Prepare development saves through the same field initialization as loading.
use super::*;
use std::{fs, io::Write, path::Path};

pub fn prepare_checkpoint_fixture(
    library: &resonance_content::library::Library,
    checkpoint: FieldCheckpoint,
    output: &Path,
) -> Result<()> {
    ensure!(!output.exists(), "checkpoint fixture already exists");
    let session = new_game::Session::capture_start(
        library,
        Some(checkpoint),
        None,
        &mut Default::default(),
        Default::default(),
        || false,
    )?;
    let state = session.field().checkpoint()?;
    let header = Header {
        version: resonance_formats::save::VERSION,
        label: "Oracle checkpoint".into(),
        location: format!("Field {}", state.field),
        played_ticks: state.played_ticks,
        saved_unix_seconds: 0,
    };
    let bytes = resonance_formats::save::encode(&header, &SceneCheckpoint::Field(state))?;
    fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(output)?
        .write_all(&bytes)?;
    Ok(())
}
