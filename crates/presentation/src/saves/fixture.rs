//! Prepare development saves through the same field initialization as loading.
use super::*;
use std::{fs, io::Write, path::Path};

pub fn prepare_checkpoint_fixture(
    root: &Path,
    checkpoint: FieldCheckpoint,
    output: &Path,
) -> Result<()> {
    ensure!(!output.exists(), "checkpoint fixture already exists");
    let library = resonance_content::library::Library::open(root, &[])?;
    let session = new_game::Session::capture_start(
        &library,
        Some(checkpoint),
        None,
        &mut Default::default(),
        Default::default(),
        || false,
    )?;
    let state = session.field().checkpoint()?;
    let header = Header {
        version: resonance_persistence::VERSION,
        label: "Oracle checkpoint".into(),
        location: format!("Field {}", state.field),
        played_ticks: state.played_ticks,
        saved_unix_seconds: 0,
    };
    let bytes = resonance_persistence::encode(&header, &SceneCheckpoint::Field(state))?;
    fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(output)?
        .write_all(&bytes)?;
    Ok(())
}
