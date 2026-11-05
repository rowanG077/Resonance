//! Install the authored Ghost Wolf layer directly from the import executable.
use anyhow::{Context, Result};
use std::{fs, path::Path};

/// Seed an empty installation without overwriting authored changes.
pub fn install_ghost_wolf(library: &Path, output: &Path) -> Result<bool> {
    let destination = crate::output::Destination::new(output, &[library])?;
    let output = destination.path();
    if output.try_exists()? {
        crate::output::inspect(output)?;
        if fs::read_dir(output)?.next().transpose()?.is_some() {
            return Ok(false);
        }
    }
    let parent = output.parent().context("missing mod output parent")?;
    std::fs::create_dir_all(parent)?;
    let staged = tempfile::Builder::new()
        .prefix(".resonance-arte-")
        .tempdir_in(parent)?;
    macro_rules! bundled {
        ($path:literal) => {
            (
                $path,
                include_bytes!(concat!("../../../mods/ghost-wolf/", $path)).as_slice(),
            )
        };
    }
    for (path, bytes) in [
        bundled!("mod.jsonc"),
        bundled!("README.md"),
        bundled!("battle/artes/ghost-wolf/action.jsonc"),
        bundled!("battle/artes/ghost-wolf/arte.jsonc"),
        bundled!("battle/artes/ghost-wolf/ghost-wolf.glb"),
        bundled!("battle/effects/ghost-wolf/finisher/effect.jsonc"),
        bundled!("battle/effects/ghost-wolf/impact/effect.jsonc"),
        bundled!("battle/effects/ghost-wolf/launch/effect.jsonc"),
        bundled!("battle/effects/ghost-wolf/release/effect.jsonc"),
        bundled!("battle/effects/ghost-wolf/vapor/effect.jsonc"),
        bundled!("battle/unison.patch.sym"),
        bundled!("characters/lloyd/learning.patch.sym"),
    ] {
        crate::output::write(&staged.path().join(path), bytes)?;
    }
    crate::publication::check_publication(library, &[staged.path().to_owned()])
        .context("check bundled Ghost Wolf mod")?;
    // Windows rename requires a vacant destination. remove_dir also guards
    // against files added while the bundled mod was being validated.
    if output.try_exists()? {
        fs::remove_dir(output)?;
    }
    fs::rename(staged.path(), output)?;
    Ok(true)
}
