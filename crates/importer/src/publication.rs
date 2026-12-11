//! Convert away from the live library, then install only completed output.
use crate::output::{self, Destination};
use anyhow::{Context, Result, ensure};
use resonance_content::library::{self, DESCRIPTOR, Descriptor, GAME, Library, VERSION};
use std::{
    collections::BTreeSet,
    fs, io,
    path::{Path, PathBuf},
};

pub(crate) fn staging(target: &Path) -> Result<tempfile::TempDir> {
    let parent = target.parent().context("missing destination parent")?;
    fs::create_dir_all(parent)?;
    Ok(tempfile::Builder::new()
        .prefix(".resonance-")
        .tempdir_in(parent)?)
}

/// Refresh only a layer owned by the installer, after opening it over the base.
pub fn install_mod(
    assets: &Path,
    mods: &Path,
    name: &str,
    marker: &str,
    generate: impl FnOnce(&Path) -> Result<()>,
) -> Result<()> {
    let destination = Destination::new(&mods.join(name), &[assets])?;
    let target = destination.path();
    if target.try_exists()? {
        output::inspect(target)?;
        ensure!(
            fs::read_dir(target)?.next().is_none() || target.join(marker).is_file(),
            "refusing to replace unrelated mod at {}",
            target.display()
        );
    }
    let descriptor: Descriptor =
        crate::authoring::read_json(assets, DESCRIPTOR).context("open Steam asset library")?;
    descriptor.validate()?;
    let work = staging(target)?;
    let stage = work.path().join("new").join(name);
    fs::create_dir_all(&stage)?;
    generate(&stage)?;
    fs::write(stage.join(marker), [])?;
    Library::open_paths(assets, &[stage])
        .with_context(|| format!("open Steam assets with {name}"))?;
    install(work, target.parent().unwrap(), &[name.into()], &[], || {
        Ok(())
    })?;
    println!("Installed mod: {}", target.display());
    Ok(())
}

/// Replace a full library only after the runtime admits its new named resources.
pub fn cook_library(
    source: &Path,
    library: &Path,
    cook: impl FnOnce(&Path) -> Result<()>,
) -> Result<()> {
    let destination = Destination::new(library, &[source])?;
    let target = destination.path();
    if target.try_exists()? && fs::read_dir(target)?.next().transpose()?.is_some() {
        output::inspect(target)?;
        let descriptor: Descriptor = crate::authoring::read_json(target, DESCRIPTOR)
            .context("refusing to replace a non-library directory")?;
        ensure!(
            descriptor.game == GAME && descriptor.version <= VERSION,
            "refusing to replace an unknown library"
        );
    }
    let work = staging(target)?;
    let name = PathBuf::from(target.file_name().context("missing library name")?);
    let stage = work.path().join("new").join(&name);
    fs::create_dir_all(&stage)?;
    cook(&stage)?;
    output::inspect(&stage)?;
    Library::open(&stage, &[]).context("admit completed cooked library")?;
    install(work, target.parent().unwrap(), &[name], &[], || Ok(()))
}

/// Cook a focused update against a current library. The converter returns
/// optional logical assets that no longer exist in its input.
pub fn update_library(
    source: &Path,
    library: &Path,
    cook: impl FnOnce(&Path, &Path) -> Result<Vec<String>>,
) -> Result<()> {
    let destination = Destination::new(library, &[source])?;
    let target = destination.path();
    output::check_layout(target)?;
    output::inspect(target)?;
    Library::open(target, &[]).context("category cooking needs a current library")?;
    let work = staging(target)?;
    let stage = work.path().join("new");
    fs::create_dir(&stage)?;
    let retired = cook(target, &stage)?
        .into_iter()
        .map(|path| {
            library::validate_path(&path)?;
            let current = target.join(&path);
            ensure!(
                !current.try_exists()? || current.is_file(),
                "expected file to retire at {path}"
            );
            Ok(PathBuf::from(path))
        })
        .collect::<Result<Vec<_>>>()?;
    let mut generated = Vec::new();
    output::inspect_files(&stage, &mut |file| generated.push(file.to_owned()))?;
    for file in &mut generated {
        let relative = file.strip_prefix(&stage)?;
        output::asset_path(relative)?;
        *file = relative.to_owned();
    }
    install(work, target, &generated, &retired, || {
        Library::open(target, &[]).context("admit updated cooked library")?;
        Ok(())
    })
}

fn transfer(from: &Path, to: &Path, path: &Path) -> io::Result<()> {
    let dest = to.join(path);
    fs::create_dir_all(dest.parent().unwrap())?;
    fs::rename(from.join(path), dest)
}

/// Move only the named files or directories. Keep their predecessors until the
/// last move and any checks requiring the combined library have succeeded.
pub(crate) fn install(
    work: tempfile::TempDir,
    target: &Path,
    generated: &[PathBuf],
    retired: &[PathBuf],
    validate: impl FnOnce() -> Result<()>,
) -> Result<()> {
    let new = work.path().join("new");
    let old = work.path().join("old");
    let replace = generated.iter().chain(retired).collect::<BTreeSet<_>>();
    let mut moved = Vec::new();
    let mut installed = Vec::new();
    let apply = || -> Result<()> {
        for path in replace {
            let current = target.join(path);
            if current.try_exists()? {
                ensure!(
                    current.is_dir() == new.join(path).is_dir(),
                    "output has the wrong file type: {}",
                    current.display()
                );
                transfer(target, &old, path)?;
                moved.push(path);
            }
        }
        for path in generated {
            transfer(&new, target, path)?;
            installed.push(path);
        }
        validate()
    };
    if let Err(error) = apply() {
        let mut failed = false;
        for path in installed.into_iter().rev() {
            failed |= transfer(target, &new, path).is_err();
        }
        for path in moved.into_iter().rev() {
            failed |= transfer(&old, target, path).is_err();
        }
        if failed {
            let _ = work.keep();
            anyhow::bail!(
                "install failed ({error}), unfinished restore, previous files saved at {}",
                old.display()
            );
        }
        return Err(error);
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn full_cook_replaces_only_recognized_libraries_after_admission() -> Result<()> {
        let source = tempfile::tempdir()?;
        let library = tempfile::tempdir()?;
        let root = library.path();
        let previous = root.join("obsolete.ktx2");
        output::write(&previous, b"original")?;
        assert!(cook_library(source.path(), root, crate::descriptor::cook).is_err());
        assert_eq!(fs::read(&previous)?, b"original");
        crate::descriptor::cook(root)?;
        let invalid = cook_library(source.path(), root, |stage| {
            output::write(&stage.join(DESCRIPTOR), b"{}")
        });
        assert!(invalid.unwrap_err().to_string().contains("admit completed"));
        assert_eq!(fs::read(&previous)?, b"original");
        cook_library(source.path(), root, crate::descriptor::cook)?;
        Library::open(root, &[])?;
        assert!(!previous.exists());
        Ok(())
    }

    #[test]
    fn update_retires_optional_owners_only_after_success() -> Result<()> {
        let source = tempfile::tempdir()?;
        let library = tempfile::tempdir()?;
        let root = library.path();
        let collision = "fields/example/collision.glb";
        let script = "fields/example/scenario.sym";
        let definition = "fields/example/field.jsonc";
        crate::descriptor::cook(root)?;
        output::write(&root.join(script), b"// original")?;
        output::write(&root.join(collision), b"mesh")?;
        output::json(
            &root.join(definition),
            &serde_json::json!({
                "script": script, "collision": collision,
                "scene": "fields/example/scene.jsonc", "actors": "fields/example/actors.jsonc",
            }),
        )?;
        let failed = update_library(source.path(), root, |_, stage| {
            output::write(&stage.join(script), b"broken")?;
            anyhow::bail!("conversion failed")
        });
        assert!(
            failed
                .unwrap_err()
                .to_string()
                .contains("conversion failed")
        );
        let invalid = update_library(source.path(), root, |_, stage| {
            output::write(&stage.join(definition), b"{}")?;
            output::write(&stage.join(script), b"// invalid")?;
            Ok(vec![collision.into()])
        });
        assert!(invalid.unwrap_err().to_string().contains("admit updated"));
        assert_eq!(fs::read(root.join(script))?, b"// original");
        assert!(root.join(collision).is_file());
        update_library(source.path(), root, |inputs, stage| {
            let mut field: resonance_content::field::document::Definition =
                crate::authoring::read_json(inputs, definition)?;
            field.collision = None;
            output::json(&stage.join(definition), &field)?;
            output::write(&stage.join(script), b"// new")?;
            Ok(vec![collision.into()])
        })?;
        let field: resonance_content::field::document::Definition =
            crate::authoring::read_json(root, definition)?;
        assert!(field.collision.is_none());
        assert_eq!(field.scene, "fields/example/scene.jsonc");
        assert_eq!(fs::read(root.join(script))?, b"// new");
        assert!(!root.join(collision).exists());
        Ok(())
    }
}
