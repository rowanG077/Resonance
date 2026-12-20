//! A full import owns the base and selected numbered layers, never the mods directory.
use crate::{augment, modding_examples, prelude::*, publication};
use std::{fs, path::PathBuf};

pub const ASSETS: &str = "steam-assets";
pub const MODS: &str = "mods";
const EXAMPLE: &str = "000100-ghost-wolf";
pub(crate) const REFRESH_HINT: &str = "cannot use the updated Steam library with the retained GameCube mod. \
    Run a full Steam import with --gamecube or move that mod outside the mods folder";

/// Only an installer-owned augmentation beside the usual Steam library
/// follows base updates. Never infer ownership from a numbered folder alone.
pub(crate) fn retained_augmentation(assets: &Path) -> Result<Option<PathBuf>> {
    let Some(local) = assets.parent().filter(|_| assets.ends_with(ASSETS)) else {
        return Ok(None);
    };
    let layer = output::checked(&local.join(MODS).join(augment::MOD))?;
    if !layer.is_dir() {
        return Ok(None);
    }
    let marker = output::checked(&layer.join(augment::MARKER))?;
    Ok(marker.is_file().then_some(layer))
}

/// Prepare all requested layers against the same staged Steam library.
pub fn steam(local: &Path, source: &Path, gamecube: Option<&Path>) -> Result<()> {
    let assets = local.join(ASSETS);
    let mods = local.join(MODS);
    output::check_separate_directory(&mods, &[&assets, source])?;
    let disc = gamecube
        .map(|path| {
            output::check_separate_directory(&assets, &[path])?;
            output::check_separate_directory(&mods, &[path])?;
            augment::Disc::open(path)
        })
        .transpose()?;
    let seeded = publish(
        &output::Destination::new(&assets, &[source])?,
        |stage| crate::cook_source(Source::open(source)?.stage(stage)),
        disc.map(|disc| {
            move |inputs: output::Inputs<'_>, stage: &Path| disc.generate(inputs, stage)
        }),
    )?;
    if gamecube.is_some() {
        println!("Installed mod: {}", mods.join(augment::MOD).display());
    }
    let example = mods.join(EXAMPLE);
    if seeded {
        println!("Installed Ghost Wolf: {}", example.display());
    } else {
        println!(
            "Kept existing Ghost Wolf files in {}. To refresh after an upgrade, move this folder outside {} and rerun the full Steam import.",
            example.display(),
            mods.display()
        );
    }
    Ok(())
}

fn vacant(path: &Path) -> Result<bool> {
    let path = output::checked(path)?;
    if !path.try_exists()? {
        return Ok(true);
    }
    output::inspect(&path)?;
    Ok(fs::read_dir(path)?.next().transpose()?.is_none())
}

fn publish(
    assets: &output::Destination,
    cook: impl FnOnce(&Path) -> Result<()>,
    disc: Option<impl FnOnce(output::Inputs<'_>, &Path) -> Result<()>>,
) -> Result<bool> {
    let local = assets
        .path()
        .parent()
        .context("missing installation directory")?;
    let augmentation = Path::new(MODS).join(augment::MOD);
    let example = Path::new(MODS).join(EXAMPLE);
    let replace_disc = disc.is_some();
    let check_ownership = |root: &Path| -> Result<()> {
        publication::check_replacement(&root.join(ASSETS))?;
        if replace_disc {
            let target = output::checked(&root.join(&augmentation))?;
            publication::check_layer(&target, augment::MARKER)?;
        }
        Ok(())
    };
    check_ownership(local)?;
    let seed = vacant(&local.join(&example))?;
    let work = publication::staging(assets.path())?;
    let stage = work.path().join("new");
    let base = stage.join(ASSETS);
    fs::create_dir_all(&base)?;
    let members = publication::build_library(&base, cook)?;
    let mut generated = vec![PathBuf::from(ASSETS)];
    let mut layers = Vec::new();
    let mut admission = "check Steam library with generated layers";
    if let Some(generate) = disc {
        let layer = stage.join(&augmentation);
        fs::create_dir_all(&layer)?;
        generate(
            output::Inputs {
                root: &base,
                members: Some(&members),
            },
            &layer,
        )?;
        generated.push(augmentation.clone());
        layers.push(layer);
    } else if let Some(layer) = retained_augmentation(assets.path())? {
        layers.push(layer);
        admission = REFRESH_HINT;
    }
    drop(members);
    if seed {
        let layer = stage.join(&example);
        modding_examples::ghost_wolf(&layer)?;
        generated.push(example.clone());
        layers.push(layer);
    }
    if !layers.is_empty() {
        publication::check_publication(&base, &layers).context(admission)?;
    }
    publication::install(work, local, &generated, &[], |old| {
        // Recheck the directories actually moved. An author may have started
        // editing an empty example folder while the importer was running.
        check_ownership(old)?;
        if seed {
            vacant(&old.join(&example))?.require("Ghost Wolf changed during import")?;
        }
        Ok(Vec::new())
    })?;
    Ok(seed)
}

#[test]
fn reimport_preserves_installed_example_edits() -> Result<()> {
    use resonance_content::library::{MANIFEST, Manifest};

    fn generate(_: output::Inputs<'_>, stage: &Path) -> Result<()> {
        stage.save(MANIFEST, &Manifest::new("disc", "Disc", "New layer"))?;
        stage.save_bytes("README.md", b"Disc enhancements")?;
        stage.save_bytes(augment::MARKER, &[])
    }

    let root = tempfile::tempdir()?;
    let base = output::Destination::new(&root.path().join(ASSETS), &[])?;
    let mods = root.path().join(MODS);
    let layer = mods.join(augment::MOD);
    let marker = layer.join(augment::MARKER);
    crate::descriptor::cook(base.path())?;
    output::write(&marker, &[])?;
    let previous = [base.path().join("old.ktx2"), layer.join("old.ktx2")];
    let authored = [
        mods.join(EXAMPLE).join("overlay.sym"),
        mods.join("000200-other/notes"),
    ];
    for path in previous.iter().chain(&authored) {
        output::write(path, b"author edits")?;
    }

    // The existing installer-owned layer lacks its manifest. A Steam-only
    // refresh must leave the previous installation in place.
    let no_disc: Option<fn(output::Inputs<'_>, &Path) -> Result<()>> = None;
    let stale = publish(&base, crate::descriptor::cook, no_disc).unwrap_err();
    assert!(
        stale.to_string().contains("retained GameCube mod"),
        "{stale:#}"
    );
    let focused =
        publication::update_library(&root.path().join("source"), base.path(), |_, stage| {
            stage.save_bytes("old.ktx2", b"replaced")?;
            Ok(Vec::new())
        })
        .unwrap_err();
    assert!(focused.to_string().contains(REFRESH_HINT), "{focused:#}");

    // Both conversion and final ownership checks can fail after Steam cooking.
    let interrupted = publish(
        &base,
        crate::descriptor::cook,
        Some(|_: output::Inputs<'_>, _: &Path| bail!("disc read failed")),
    );
    assert!(
        interrupted
            .unwrap_err()
            .to_string()
            .contains("disc read failed")
    );
    for path in &previous {
        assert_eq!(fs::read(path)?, b"author edits");
    }
    let changed = publish(
        &base,
        |stage| {
            crate::descriptor::cook(stage)?;
            fs::remove_file(&marker)?;
            Ok(())
        },
        Some(generate),
    );
    let changed = changed.unwrap_err();
    assert!(changed.to_string().contains("unrelated mod"), "{changed:#}");
    for path in previous.iter().chain(&authored) {
        assert_eq!(fs::read(path)?, b"author edits");
    }

    output::write(&marker, &[])?;
    assert!(!publish(&base, crate::descriptor::cook, Some(generate))?);
    assert!(layer.join(MANIFEST).is_file() && marker.is_file());
    assert!(previous.iter().all(|path| !path.exists()));
    for path in &authored {
        assert_eq!(fs::read(path)?, b"author edits");
    }
    Ok(())
}
