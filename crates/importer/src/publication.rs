//! Convert away from the live library, then install only completed output.
use crate::output::Destination;
use crate::prelude::*;
use resonance_content::library::{self, DESCRIPTOR, Descriptor, GAME, Library, VERSION};
use std::{collections::HashSet, fs, io, path::PathBuf};

pub(crate) fn staging(target: &Path) -> Result<tempfile::TempDir> {
    let parent = target.parent().context("missing destination parent")?;
    fs::create_dir_all(parent)?;
    Ok(tempfile::Builder::new()
        .prefix(".resonance-")
        .tempdir_in(parent)?)
}

impl Destination {
    /// Build and validate a replacement beside the live directory. The caller
    /// decides which existing files it owns or must carry over to the stage.
    pub fn replace_with<T>(&self, generate: impl FnOnce(&Path) -> Result<T>) -> Result<T> {
        let target = self.path();
        if target.try_exists()? {
            output::inspect(target)?;
        }
        let work = staging(target)?;
        let name = PathBuf::from(target.file_name().context("missing output name")?);
        let stage = work.path().join("new").join(&name);
        fs::create_dir_all(&stage)?;
        let result = generate(&stage)?;
        install(work, target.parent().unwrap(), &[name], &[], || {
            Ok(Vec::new())
        })?;
        Ok(result)
    }
}

/// Check the combined output while a failed publication can still be rolled back.
/// Gameplay can defer direct file lookups, but a cook must leave them resolvable.
pub fn check_publication(base: &Path, mods: &[PathBuf]) -> Result<Library> {
    let library = Library::open_paths(base, mods)?;
    library.check_media_references()?;
    Ok(library)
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
    destination.replace_with(|stage| {
        ensure!(
            !target.try_exists()?
                || fs::read_dir(target)?.next().is_none()
                || target.join(marker).is_file(),
            "refusing to replace unrelated mod at {}",
            target.display()
        );
        let descriptor: Descriptor = assets
            .load(DESCRIPTOR)
            .context("open Steam asset library")?;
        descriptor.validate()?;
        generate(stage)?;
        fs::write(stage.join(marker), [])?;
        check_publication(assets, &[stage.to_owned()])
            .with_context(|| format!("check Steam assets with {name}"))?;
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
    destination.replace_with(|stage| {
        if target.try_exists()? && fs::read_dir(target)?.next().transpose()?.is_some() {
            let descriptor: Descriptor = target
                .load(DESCRIPTOR)
                .context("refusing to replace a non-library directory")?;
            requirements!("refusing to replace an unknown library" =>
                descriptor.game == GAME, descriptor.version <= VERSION
            );
        }
        cook(stage)?;
        crate::collections::group(stage, None, Vec::new())?;
        check_publication(stage, &[]).context("admit completed cooked library")?;
        Ok(())
    })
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
    let mut packed = Library::open(target, &[])
        .context("category cooking needs a current library")?
        .base_packed_sources()
        .map(str::to_owned)
        .collect::<HashSet<_>>();
    let work = staging(target)?;
    let stage = work.path().join("new");
    fs::create_dir(&stage)?;
    let removed = cook(target, &stage)?;
    let retired = read_rows(
        crate::collections::group(&stage, Some(target), removed)?,
        |path| {
            library::validate_path(&path)?;
            let current = target.join(&path);
            requirements!("expected file to retire at {path}" =>
                !current.try_exists()? || current.is_file()
            );
            Ok(PathBuf::from(path))
        },
    )?;
    let generated = stage.files()?;
    for relative in &generated {
        output::asset_path(relative)?;
    }
    install(work, target, &generated, &retired, || {
        // A bank can shrink or repack. Only retire its former sources once
        // every other bank and language has released them too.
        let updated = check_publication(target, &[]).context("admit updated cooked library")?;
        for path in updated.base_packed_sources() {
            packed.remove(path);
        }
        Ok(packed.into_iter().map(PathBuf::from).collect())
    })
}

fn transfer(from: &Path, to: &Path, path: &Path) -> io::Result<()> {
    let dest = to.join(path);
    fs::create_dir_all(dest.parent().unwrap())?;
    fs::rename(from.join(path), dest)
}

/// Move only the named files or directories. Keep their predecessors until the
/// last move and any checks requiring the combined library have succeeded.
/// Validation can identify further obsolete files in the combined library.
pub(crate) fn install(
    work: tempfile::TempDir,
    target: &Path,
    generated: &[PathBuf],
    retired: &[PathBuf],
    validate: impl FnOnce() -> Result<Vec<PathBuf>>,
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
                moved.push(path.clone());
            }
        }
        for path in generated {
            transfer(&new, target, path)?;
            installed.push(path);
        }
        for path in validate()? {
            // Replaced files are already backed up, possibly under another
            // spelling on case-insensitive filesystems.
            if !old.join(&path).try_exists()? {
                transfer(target, &old, &path)?;
                moved.push(path);
            }
        }
        Ok(())
    };
    if let Err(error) = apply() {
        let mut failed = false;
        for path in installed.into_iter().rev() {
            failed |= transfer(target, &new, path).is_err();
        }
        for path in moved.into_iter().rev() {
            failed |= transfer(&old, target, &path).is_err();
        }
        if failed {
            let _ = work.keep();
            bail!(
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
    use crate::authoring::{optional_document, read_document};
    use resonance_content::field::document::Definition as Field;
    use serde_json::{Value, json};

    #[track_caller]
    fn rejected(update: Result<()>, expected: &str) {
        let error = update.unwrap_err();
        assert!(error.to_string().contains(expected), "{error:#}");
    }

    #[test]
    fn full_cook_replaces_only_recognized_libraries_after_admission() -> Result<()> {
        let (source, library) = (tempfile::tempdir()?, tempfile::tempdir()?);
        let root = library.path();
        let previous = root.join("obsolete.ktx2");
        output::write(&previous, b"original")?;
        assert!(cook_library(source.path(), root, crate::descriptor::cook).is_err());
        assert_eq!(fs::read(&previous)?, b"original");
        crate::descriptor::cook(root)?;
        let invalid = cook_library(source.path(), root, |stage| {
            stage.save_bytes(DESCRIPTOR, b"{}")
        });
        rejected(invalid, "admit completed");
        assert_eq!(fs::read(&previous)?, b"original");
        cook_library(source.path(), root, crate::descriptor::cook)?;
        Library::open(root, &[])?;
        assert!(!previous.exists());
        Ok(())
    }

    #[test]
    fn update_retires_optional_owners_only_after_success() -> Result<()> {
        let (source, library) = (tempfile::tempdir()?, tempfile::tempdir()?);
        let root = library.path();
        let collision = "fields/example/collision.glb";
        let script = "fields/example/scenario.sym";
        let definition = "fields/example/field.jsonc";
        cook_library(source.path(), root, |root| {
            crate::descriptor::cook(root)?;
            root.save_bytes(script, b"// original")?;
            root.save_bytes(collision, b"mesh")?;
            root.save(
                "fields/example/scene.jsonc",
                &json!({"parts": [], "settings": "fields/settings.jsonc"}),
            )?;
            root.save("fields/example/actors.jsonc", &json!({}))?;
            root.save(
                definition,
                &json!({
                    "script": script, "collision": collision,
                    "scene": "fields/example/scene.jsonc", "actors": "fields/example/actors.jsonc",
                }),
            )
        })?;
        let failed = update_library(source.path(), root, |_, stage| {
            stage.save_bytes(script, b"broken")?;
            anyhow::bail!("conversion failed")
        });
        rejected(failed, "conversion failed");
        let invalid = update_library(source.path(), root, |_, stage| {
            stage.save_bytes(definition, b"{}")?;
            stage.save_bytes(script, b"// invalid")?;
            Ok(vec![collision.into()])
        });
        rejected(invalid, "admit updated");
        // The metadata can still be valid on its own while the field loses its mesh.
        let dangling = update_library(source.path(), root, |_, stage| {
            stage.save_bytes(script, b"// missing mesh")?;
            Ok(vec![collision.into()])
        });
        let error = dangling.unwrap_err();
        assert!(format!("{error:#}").contains(collision), "{error:#}");
        assert_eq!(fs::read(root.join(script))?, b"// original");
        assert_eq!(fs::read(root.join(collision))?, b"mesh");
        update_library(source.path(), root, |inputs, stage| {
            let mut field: Field = inputs.load(definition)?;
            field.collision = None;
            stage.save(definition, &field)?;
            stage.save_bytes(script, b"// new")?;
            Ok(vec![collision.into()])
        })?;
        let field: Field = root.load(definition)?;
        observe!(field.collision.is_none(), field.scene => "fields/example/scene.jsonc");
        assert_eq!(fs::read(root.join(script))?, b"// new");
        assert!(!root.join(collision).exists());
        Ok(())
    }

    #[test]
    fn focused_cook_preserves_other_members_and_rolls_back_invalid_collections() -> Result<()> {
        let (source, library) = (tempfile::tempdir()?, tempfile::tempdir()?);
        let root = library.path();
        let item = |name| format!("items/{name}/item.jsonc");
        let french = |name| format!("localization/french/{}", item(name));
        let collection = root.join("items.collection.jsonc");
        let translations = root.join("localization/french/items.collection.jsonc");
        cook_library(source.path(), root, |stage| {
            crate::descriptor::cook(stage)?;
            for name in ["apple", "pear", "orange"] {
                stage.save(
                    item(name),
                    &json!({
                        "category":"gel","price":100,"text":{"name":name}
                    }),
                )?;
                stage.save(french(name), &json!({"/text/name": name}))?;
            }
            Ok(())
        })?;
        assert!(!root.join("items").exists());
        let original = fs::read(&collection)?;
        let localized = fs::read(&translations)?;
        let invalid = update_library(source.path(), root, |_, stage| {
            stage.save(item("apple"), &json!({}))?;
            Ok(vec![french("pear")])
        });
        assert!(invalid.is_err());
        assert_eq!(fs::read(&collection)?, original);
        assert_eq!(fs::read(&translations)?, localized);

        update_library(source.path(), root, |inputs, stage| {
            let mut apple: Value = inputs.load(&item("apple"))?;
            apple["price"] = 200.into();
            stage.save(item("apple"), &apple)?;
            Ok(vec![french("apple"), french("pear"), item("pear")])
        })?;
        observe!(
            root.load::<Value>(&item("apple"))?["price"] => 200,
            root.load::<Value>(&item("orange"))?["price"] => 100,
            root.load::<Value>(&french("orange"))?["/text/name"] => "orange",
            optional_document(root, &french("apple"))?.is_none(),
            optional_document(root, &item("pear"))?.is_none(),
        );
        update_library(source.path(), root, |_, _| Ok(vec![french("orange")]))?;
        assert!(!translations.exists());
        Ok(())
    }

    #[test]
    fn focused_cook_replaces_a_media_bank_and_keeps_its_neighbours() -> Result<()> {
        use crate::media;
        use resonance_content::media::{Binding, Selector};
        let (source, library) = (tempfile::tempdir()?, tempfile::tempdir()?);
        let root = library.path();
        let poses = "battle/party/lloyd/default/motions";
        let victory = "battle/party/lloyd/default/victory";
        let shared = "_packed/lloyd.glb";
        let obsolete = "_packed/run.glb";
        let localized = "_packed/jump.glb";
        let unrelated = "_packed/spare.glb";
        let clip = |name: &str, file: &str| {
            let entry = Binding {
                source: file.into(),
                selector: Selector::Clip(name.into()),
            };
            (name.to_owned(), entry)
        };
        cook_library(source.path(), root, |stage| {
            crate::descriptor::cook(stage)?;
            for file in [shared, obsolete, localized, unrelated] {
                stage.save_bytes(file, b"bank")?;
            }
            let initial = [
                clip("idle", shared),
                clip("run", obsolete),
                clip("jump", localized),
            ];
            media::write(stage, poses, &initial.into())?;
            media::write(stage, victory, &[clip("cheer", shared)].into())?;
            assert_eq!(media::read_bank(stage, poses)?.len(), 3);
            Ok(())
        })?;
        assert!(root.join("battle/party/lloyd.collection.jsonc").is_file());
        // A separate collection in an inactive language also shares a GLB.
        let french = format!("localization/french/{victory}#cheer");
        root.save(
            "french.collection.jsonc",
            &json!({french: {"source": localized, "clip": "jump"}}),
        )?;
        let idle = "_packed/idle.glb";
        let expected = BTreeMap::from([clip("idle", idle)]);
        let failed = update_library(source.path(), root, |_, stage| {
            media::write(stage, poses, &expected)?;
            Ok(vec![])
        });
        rejected(failed, "admit updated");
        assert_eq!(fs::read(root.join(obsolete))?, b"bank");
        update_library(source.path(), root, |inputs, stage| {
            assert_eq!(media::read_bank(inputs, poses)?.len(), 3);
            stage.save_bytes(idle, b"repacked")?;
            media::write(stage, poses, &expected)?;
            Ok(vec![])
        })?;
        assert!(media::read(root, &format!("{poses}#run")).is_err());
        assert!(!root.join(obsolete).exists());
        for file in [localized, unrelated] {
            assert_eq!(fs::read(root.join(file))?, b"bank");
        }
        assert_eq!(media::read_bank(root, poses)?, expected);
        assert_eq!(read_document(root, &format!("{victory}#cheer"))?, b"bank");
        Ok(())
    }
}
