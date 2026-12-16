//! Install the authored Ghost Wolf layer directly from the import executable.
use anyhow::{Context, Result};
use std::{fs, path::Path};

/// A separate save migration may run on a library cooked before the layer upgrade.
pub fn upgrade_ghost_wolf(library: &Path, output: &Path) -> Result<bool> {
    install(library, output, false)
}

/// Seed an empty installation, or archive an old generated layer before replacing it.
pub fn install_ghost_wolf(library: &Path, output: &Path) -> Result<bool> {
    install(library, output, true)
}

fn install(library: &Path, output: &Path, seed: bool) -> Result<bool> {
    let destination = crate::output::Destination::new(output, &[library])?;
    let output = destination.path();
    let mut legacy = false;
    if output.try_exists()? {
        let mut has_json = false;
        crate::output::inspect_files(output, &mut |p| {
            has_json |= p.extension().is_some_and(|ext| ext == "json");
        })?;
        if fs::read_dir(output)?.next().transpose()?.is_some() {
            let marker = output.join(".resonance-arte-mod");
            // A marker alone can also survive a manual upgrade.
            legacy = has_json
                && marker.is_file()
                && fs::read(marker)? == b"resonance generated arte mod v1\n";
            if !legacy {
                return Ok(false);
            }
        }
    }
    if !legacy && !seed {
        return Ok(false);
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
    resonance_content::library::Library::open_paths(library, &[staged.path().to_owned()])?;
    // Windows rename requires a vacant destination. remove_dir also guards
    // against files added while the bundled mod was being validated.
    if legacy {
        // Keep the entire old tree, including user edits. Dot directories are
        // outside automatic mod discovery. Never let TempDir delete a backup.
        let backup = tempfile::Builder::new()
            .prefix(".before-ghost-wolf-")
            .tempdir_in(parent)?
            .keep()
            .join(output.file_name().unwrap());
        fs::rename(output, &backup)?;
        println!("Archived previous Ghost Wolf files in {}", backup.display());
        if let Err(error) = fs::rename(staged.path(), output) {
            fs::rename(&backup, output).context("restore previous Ghost Wolf directory")?;
            return Err(error.into());
        }
        return Ok(true);
    }
    if output.try_exists()? {
        fs::remove_dir(output)?;
    }
    fs::rename(staged.path(), output)?;
    Ok(true)
}
