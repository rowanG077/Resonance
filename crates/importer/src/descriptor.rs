//! The library's small game and layout-version marker.
use crate::output::Stage;
use anyhow::Result;
use resonance_content::library::{self, Descriptor};
use std::path::Path;

pub fn cook(library: &Path) -> Result<()> {
    let descriptor = Descriptor {
        game: library::GAME.into(),
        version: library::VERSION,
    };
    library.save(library::DESCRIPTOR, &descriptor)?;
    Ok(())
}
