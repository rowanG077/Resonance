use std::{fs, path::Path, process::Command};

mod common;
use common::{FIXTURE_FILES, image};

fn import(root: &Path, args: &[&str]) -> std::process::Output {
    Command::new(env!("CARGO_BIN_EXE_resonance-import"))
        .current_dir(root)
        .arg("--save-directory")
        .arg(root.join("player"))
        .args(args)
        .output()
        .unwrap()
}

fn previous_import(root: &Path) {
    let assets = root.join("local/steam-assets");
    resonance_importer::descriptor::cook(&assets).unwrap();
    fs::write(assets.join("existing.ktx2"), b"old texture").unwrap();
}

fn fails_with(root: &Path, args: &[&str], expected: &str) {
    let result = import(root, args);
    let stderr = String::from_utf8_lossy(&result.stderr);
    assert!(
        !result.status.success() && stderr.contains(expected),
        "{args:?}: {stderr}"
    );
}

#[test]
fn failed_steam_import_preserves_the_previous_library_and_saves() {
    let directory = tempfile::tempdir().unwrap();
    let root = directory.path();
    previous_import(root);
    fs::create_dir(root.join("installation")).unwrap();
    let exe = root.join("installation/TOS.exe");
    fs::write(&exe, b"incomplete executable").unwrap();
    let saves = root.join("player/saves");
    fs::create_dir_all(&saves).unwrap();
    let slot = saves.join("slot-a-001.json");
    fs::write(&slot, b"existing save").unwrap();

    for args in [
        &["steam", "installation", "--output", "player"][..],
        &[
            "steam",
            "installation",
            "--category",
            "tables",
            "--output",
            "local/mods",
        ],
        &["steam", "installation", "--output", "installation"],
    ] {
        fails_with(root, args, "overlaps protected input");
    }

    // Reading the deliberately incomplete executable fails inside staging.
    fails_with(root, &["steam", "installation"], "read Steam executable");
    assert_eq!(fs::read(slot).unwrap(), b"existing save");
    assert_eq!(fs::read(exe).unwrap(), b"incomplete executable");
    assert_eq!(
        fs::read(root.join("local/steam-assets/existing.ktx2")).unwrap(),
        b"old texture"
    );
}

#[test]
fn reimport_preserves_installed_edits_and_rejects_overlapping_mods() {
    let directory = tempfile::tempdir().unwrap();
    let root = directory.path();
    previous_import(root);
    let layer = root.join("local/steam-assets/mods/000100-ghost-wolf");
    fs::create_dir_all(&layer).unwrap();
    fs::write(layer.join("overlay.sym"), b"author edits").unwrap();
    fails_with(
        root,
        &[
            "steam",
            "installation",
            "--mods-directory",
            "local/missing/../steam-assets/mods",
        ],
        "overlaps protected input",
    );
    assert!(root.join("local/steam-assets/existing.ktx2").is_file());
    assert!(!resonance_importer::install_ghost_wolf(&root.join("assets"), &layer).unwrap());
    assert_eq!(
        fs::read(layer.join("overlay.sym")).unwrap(),
        b"author edits"
    );
}

#[test]
fn invalid_command_combinations_fail_before_import() {
    let directory = tempfile::tempdir().unwrap();
    for args in [
        &[][..],
        &["first.iso", "second.iso"],
        &["--output", "alternate", "steam", "installation"],
        &[
            "steam",
            "installation",
            "--category",
            "tables",
            "--gamecube",
            "first.iso",
        ],
    ] {
        let result = import(directory.path(), args);
        assert_eq!(result.status.code(), Some(2), "{args:?}");
    }
    assert!(!directory.path().join("local").exists());
}

#[test]
fn prevents_replacing_directories_containing_the_requested_disc() {
    let directory = tempfile::tempdir().unwrap();
    let root = directory.path();
    previous_import(root);
    let base = "local/steam-assets/disc.rvz";
    let layer = "local/mods/000001-gamecube-augmentation/disc.rvz";
    fs::create_dir_all(root.join("local/mods/000001-gamecube-augmentation")).unwrap();
    for path in [base, layer] {
        fs::write(root.join(path), b"disc image").unwrap();
    }
    for args in [
        &["steam", "installation", "--gamecube", base][..],
        &["steam", "installation", "--gamecube", layer],
        &["augment", layer],
    ] {
        fails_with(root, args, "overlaps protected input");
    }
    for path in [base, layer] {
        assert_eq!(fs::read(root.join(path)).unwrap(), b"disc image");
    }
}

#[test]
fn failed_augmentation_preserves_the_library_and_installed_mod() -> std::io::Result<()> {
    let directory = tempfile::tempdir()?;
    let root = directory.path();
    previous_import(root);
    let layer = root.join("local/mods/000001-gamecube-augmentation");
    fs::create_dir_all(&layer)?;
    let installed = layer.join("existing.ktx2");
    fs::write(&installed, b"previous mod")?;

    // Both discs are valid sources. These synthetic images have a real
    // file table but none of the files needed to generate the mod.
    for disc in [0, 1] {
        let path = root.join("disc.iso");
        let original = image(&path, disc, &FIXTURE_FILES)?;
        fails_with(root, &["augment", "disc.iso"], "missing GameCube resource");
        assert_eq!(fs::read(path)?, original);
    }
    fs::write(root.join("invalid.rvz"), b"invalid image")?;
    for name in ["missing.iso", "invalid.rvz"] {
        fails_with(root, &["augment", name], "open disc image");
    }
    assert_eq!(fs::read(installed)?, b"previous mod");
    assert_eq!(
        fs::read(root.join("local/steam-assets/existing.ktx2"))?,
        b"old texture"
    );
    assert!(!root.join("player").exists());
    Ok(())
}

#[test]
fn compressed_images_reach_the_same_resource_check_as_iso() -> std::io::Result<()> {
    let directory = tempfile::tempdir()?;
    let root = directory.path();
    previous_import(root);
    let fixtures = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/disc-codecs");
    for name in [
        "none.rvz",
        "bzip2.rvz",
        "lzma.rvz",
        "lzma2.rvz",
        "zstd.rvz",
        "deflate.gcz",
    ] {
        fs::copy(fixtures.join(name), root.join(name))?;
        fails_with(root, &["augment", name], "missing GameCube resource");
    }
    Ok(())
}
