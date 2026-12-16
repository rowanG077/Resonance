//! Publish world logic and dialogue together in the world scenario.
use anyhow::Result;
use std::{fs, path::Path};

pub fn cook(root: &Path, library: &Path) -> Result<()> {
    crate::scripts::scenario(
        root,
        library,
        "world",
        &fs::read(root.join("disc1/files/field_sil.so"))?,
        symphonia_script_compiler::scenario::Context::World,
    )
}
