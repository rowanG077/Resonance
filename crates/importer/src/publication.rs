//! Convert away from the live library, then install only completed output.
use crate::prelude::*;
use crate::{installation, output::Destination};
use resonance_content::library::{BaseMembers, DESCRIPTOR, Descriptor, GAME, Library, VERSION};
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
    pub(crate) fn replace_with(
        &self,
        check: impl Fn(&Path) -> Result<()>,
        generate: impl FnOnce(&Path) -> Result<()>,
    ) -> Result<()> {
        let target = self.path();
        check(target)?;
        let work = staging(target)?;
        let name = PathBuf::from(target.file_name().context("missing output name")?);
        let stage = work.path().join("new").join(&name);
        fs::create_dir_all(&stage)?;
        generate(&stage)?;
        install(
            work,
            target.parent().unwrap(),
            std::slice::from_ref(&name),
            &[],
            |old| {
                check(&old.join(&name))?;
                Ok(Vec::new())
            },
        )
    }
}

/// Keep the backup until every installed text/audio combination resolves.
pub(crate) fn check_publication(base: &Path, mods: &[PathBuf]) -> Result<BaseMembers> {
    Library::check_paths(base, mods)
}

pub(crate) fn check_layer(target: &Path, marker: &str) -> Result<()> {
    if target.try_exists()? {
        output::inspect(target)?;
        (fs::read_dir(target)?.next().transpose()?.is_none() || target.join(marker).is_file())
            .require_with(|| {
                format!("refusing to replace unrelated mod at {}", target.display())
            })?;
    }
    Ok(())
}

pub(crate) fn check_replacement(target: &Path) -> Result<()> {
    if target.try_exists()? {
        output::inspect(target)?;
        if fs::read_dir(target)?.next().transpose()?.is_some() {
            let descriptor: Descriptor = target
                .load(DESCRIPTOR)
                .context("refusing to replace a non-library directory")?;
            (descriptor.game == GAME && descriptor.version <= VERSION)
                .require("refusing to replace an unknown library")?;
        }
    }
    Ok(())
}

/// Group the finished library before reading it as an augmentation input.
pub(crate) fn build_library(
    stage: &Path,
    cook: impl FnOnce(&Path) -> Result<()>,
) -> Result<BaseMembers> {
    cook(stage)?;
    crate::collections::group(stage, None, Vec::new())?;
    check_publication(stage, &[]).context("admit completed cooked library")
}

#[cfg(test)]
pub fn cook_library(
    source: &Path,
    library: &Path,
    cook: impl FnOnce(&Path) -> Result<()>,
) -> Result<()> {
    Destination::new(library, &[source])?.replace_with(check_replacement, |stage| {
        build_library(stage, cook).map(drop)
    })
}

/// Cook a focused update against a current library. The converter returns
/// optional logical assets that no longer exist in its input.
pub fn update_library(
    source: &Path,
    library: &Path,
    cook: impl FnOnce(output::Inputs<'_>, &Path) -> Result<Vec<String>>,
) -> Result<()> {
    let destination = Destination::new(library, &[source])?;
    let target = destination.path();
    output::check_layout(target)?;
    output::inspect(target)?;
    let members = Library::open(target, &[])
        .context("category cooking needs a current library")?
        .base_members();
    let inputs = output::Inputs {
        root: target,
        members: Some(&members),
    };
    let work = staging(target)?;
    let stage = work.path().join("new");
    fs::create_dir(&stage)?;
    let removed = cook(inputs, &stage)?;
    let batch = crate::collections::group(&stage, Some((target, &members)), removed)?;
    for path in &batch.removals {
        let current = target.join(path);
        (!current.try_exists()? || current.is_file())
            .require_with(|| format!("expected file to retire at {}", path.display()))?;
    }
    install(work, target, &batch.writes, &batch.removals, |_| {
        // A bank can shrink or repack. Only retire its former sources once
        // every other bank and language has released them too.
        let updated = check_publication(target, &[]).context("admit updated cooked library")?;
        if let Some(layer) = installation::retained_augmentation(target)? {
            check_publication(target, &[layer]).context(installation::REFRESH_HINT)?;
        }
        let mut packed = members
            .bindings()
            .map(|(_, binding)| binding.source.as_str())
            .filter(|path| path.starts_with("_packed/"))
            .collect::<HashSet<_>>();
        for (_, binding) in updated.bindings() {
            packed.remove(binding.source.as_str());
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
    validate: impl FnOnce(&Path) -> Result<Vec<PathBuf>>,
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
                (current.is_dir() == new.join(path).is_dir()).require_with(|| {
                    format!("output has the wrong file type: {}", current.display())
                })?;
                transfer(target, &old, path)?;
                moved.push(path.clone());
            }
        }
        for path in generated {
            transfer(&new, target, path)?;
            installed.push(path);
        }
        for path in validate(&old)? {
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
    use resonance_content::field::document::Definition as Field;
    use serde_json::{Value, json};

    #[track_caller]
    fn rejected(update: Result<()>, expected: &str) {
        let error = update.unwrap_err();
        assert!(error.to_string().contains(expected), "{error:#}");
    }

    scenarios! {
        setup {
            let (source, library) = (tempfile::tempdir()?, tempfile::tempdir()?);
            let (input, root) = (source.path(), library.path());
        }
        full_cook_replaces_only_recognized_libraries_after_admission {
            let previous = root.join("obsolete.ktx2");
            output::write(&previous, b"original")?;
            assert!(cook_library(input, root, crate::descriptor::cook).is_err());
            assert_eq!(fs::read(&previous)?, b"original");
            crate::descriptor::cook(root)?;
            let invalid = cook_library(input, root, |stage| stage.save_bytes(DESCRIPTOR, b"{}"));
            rejected(invalid, "admit completed");
            assert_eq!(fs::read(&previous)?, b"original");
            cook_library(input, root, crate::descriptor::cook)?;
            Library::open(root, &[])?;
            assert!(!previous.exists());
        }

        update_retires_optional_owners_only_after_success {
            let collision = "fields/example/collision.glb";
            let script = "fields/example/scenario.sym";
            let definition = "fields/example/field.jsonc";
            let french = "localization/french/fields/example/field.jsonc";
            let neighbour = "localization/french/fields/other/field.jsonc";
            cook_library(input, root, |root| {
                crate::descriptor::cook(root)?;
                root.save_bytes(script, b"// original")?;
                root.save_bytes(collision, b"mesh")?;
                root.save(
                    "fields/example/scene.jsonc",
                    &json!({"parts": [], "settings": "fields/settings.jsonc"}),
                )?;
                root.save("fields/example/actors.jsonc", &json!({}))?;
                root.save(french, &json!({"/entry/task":"example::francais", "/collision":collision}))?;
                root.save("fields/other/field.jsonc", &json!({
                    "script": script, "scene": "fields/example/scene.jsonc",
                    "actors": "fields/example/actors.jsonc",
                }))?;
                root.save(neighbour, &json!({"/collision":collision}))?;
                root.save(
                    definition,
                    &json!({
                        "script": script, "collision": collision, "entry":{"task":"example::entry"},
                        "scene": "fields/example/scene.jsonc", "actors": "fields/example/actors.jsonc",
                    }),
                )
            })?;
            let failed = update_library(input, root, |_, stage| {
                stage.save_bytes(script, b"broken")?;
                anyhow::bail!("conversion failed")
            });
            rejected(failed, "conversion failed");
            let invalid = update_library(input, root, |_, stage| {
                stage.save_bytes(definition, b"{}")?;
                stage.save_bytes(script, b"// invalid")?;
                Ok(vec![collision.into()])
            });
            rejected(invalid, "admit updated");
            // The metadata can still be valid on its own while the field loses its mesh.
            let dangling = update_library(input, root, |_, stage| {
                stage.save_bytes(script, b"// missing mesh")?;
                Ok(vec![collision.into()])
            });
            let error = dangling.unwrap_err();
            assert!(format!("{error:#}").contains(collision), "{error:#}");
            assert_eq!(fs::read(root.join(script))?, b"// original");
            assert_eq!(fs::read(root.join(collision))?, b"mesh");
            let refresh = |retired: Vec<String>| update_library(input, root, |inputs, stage| {
                crate::field_core::refresh_definition(
                    inputs, stage, &resonance_content::field::document::Key::new("fields/example")?, script.into(), None,
                )?;
                stage.save_bytes(script, b"// new")?;
                Ok(retired)
            });
            // Only the other field's French override still needs the old mesh.
            let error = refresh(vec![collision.into()]).unwrap_err();
            let message = format!("{error:#}");
            assert!(message.contains("french") && message.contains(collision), "{message}");
            assert_eq!(fs::read(root.join(script))?, b"// original");
            assert_eq!(fs::read(root.join(collision))?, b"mesh");
            refresh(vec![collision.into(), neighbour.into()])?;
            let field: Field = root.load(definition)?;
            assert_eq!(root.load::<Value>(french)?, json!({"/entry/task":"example::francais"}));
            observe!(field.collision.is_none(), field.scene => "fields/example/scene.jsonc");
            assert_eq!(fs::read(root.join(script))?, b"// new");
            assert!(!root.join(collision).exists());
        }

        focused_cook_preserves_other_members_and_rolls_back_invalid_collections {
            let item = |name| format!("items/{name}/item.jsonc");
            let french = |name| format!("localization/french/{}", item(name));
            let collection = root.join("items.collection.jsonc");
            let translations = root.join("localization/french/items.collection.jsonc");
            cook_library(input, root, |stage| {
                crate::descriptor::cook(stage)?;
                for name in ["apple", "pear", "orange"] {
                    let entry = json!({"category":"gel","price":100,"text":{"name":name}});
                    stage.save(item(name), &entry)?;
                    stage.save(french(name), &json!({"/text/name": name}))?;
                }
                Ok(())
            })?;
            assert!(!root.join("items").exists());
            let original = fs::read(&collection)?;
            // Collections are authorable. Existing rows need not be in the
            // file the current importer would have chosen for a new one.
            let moved = root.join("fruit-translations.collection.jsonc");
            fs::rename(translations, &moved)?;
            let translations = moved;
            let localized = fs::read(&translations)?;
            let invalid = update_library(input, root, |_, stage| {
                stage.save(item("apple"), &json!({}))?;
                Ok(vec![french("pear")])
            });
            observe!("rolled-back collections";
                invalid.is_err(); fs::read(&collection)? => original; fs::read(&translations)? => localized;
            );

            update_library(input, root, |inputs, stage| {
                let mut apple: Value = inputs.load(&item("apple"))?;
                apple["price"] = 200.into();
                stage.save(item("apple"), &apple)?;
                Ok(vec![french("apple"), french("pear"), item("pear")])
            })?;
            observe!(
                root.load::<Value>(&item("apple"))?["price"] => 200,
                root.load::<Value>(&item("orange"))?["price"] => 100,
                root.load::<Value>("fruit-translations.collection.jsonc")? =>
                    json!({french("orange"):{"/text/name":"orange"}}),
                root.optional_bytes(&french("apple"))?.is_none(),
                root.optional_bytes(&item("pear"))?.is_none(),
            );
            update_library(input, root, |inputs, _| {
                assert_eq!(inputs.load::<Value>(&french("orange"))?["/text/name"], "orange");
                Ok(vec![french("orange")])
            })?;
            assert!(!translations.exists());
        }

        focused_cook_replaces_a_media_bank_and_keeps_its_neighbours {
            use crate::media;
            use resonance_content::media::{Binding, Selector};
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
            cook_library(input, root, |stage| {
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
            let failed = update_library(input, root, |_, stage| {
                media::write(stage, poses, &expected)?;
                Ok(vec![])
            });
            rejected(failed, "admit updated");
            assert_eq!(fs::read(root.join(obsolete))?, b"bank");
            update_library(input, root, |inputs, stage| {
                assert_eq!(inputs.binding(&format!("{poses}#idle"))?.source.as_str(), shared);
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
            assert_eq!(root.bytes(&format!("{victory}#cheer"))?, b"bank");

            // A converter may reuse a filename still read by a different
            // bank or language. Only the new pose can see its new bytes.
            for path in [shared, localized, shared] {
                update_library(input, root, |_, stage| {
                    stage.save_bytes(path, b"new poses")?;
                    media::write(stage, poses, &[clip("idle", path)].into())?;
                    Ok(vec![])
                })?;
                assert_eq!(root.bytes(&format!("{poses}#idle"))?, b"new poses");
                for old in [shared, localized] {
                    assert_eq!(fs::read(root.join(old))?, b"bank");
                }
            }
            assert!(!root.join(idle).exists());
        }
    }
}
