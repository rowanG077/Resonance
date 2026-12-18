use std::{fs, path::Path, process::Command};

mod common;
use common::{SUPPLEMENT, image};

fn import(root: &Path, args: &[&str]) -> std::process::Output {
    Command::new(env!("CARGO_BIN_EXE_resonance-import"))
        .current_dir(root)
        .arg("--save-directory")
        .arg(root.join("player"))
        .args(args)
        .output()
        .unwrap()
}

fn previous_cook(root: &Path) {
    fs::create_dir_all(root.join("local/extracted-discs/disc1/sys")).unwrap();
    fs::create_dir_all(root.join("local/all-assets")).unwrap();
    fs::write(
        root.join("local/extracted-discs/disc1/sys/main.dol"),
        b"extracted source fixture",
    )
    .unwrap();
    fs::write(root.join("local/all-assets/obsolete.ktx2"), b"old texture").unwrap();
    fs::write(root.join("local/disc1.rvz"), b"original disc fixture").unwrap();
}

#[test]
fn default_cook_reuses_extraction_and_clears_only_the_asset_library() {
    let directory = tempfile::tempdir().unwrap();
    let root = directory.path();
    previous_cook(root);
    let saves = root.join("player/saves");
    fs::create_dir_all(&saves).unwrap();
    let slot = saves.join("slot-a-001.json");
    fs::write(&slot, b"existing save").unwrap();

    let overlap = import(root, &["--output", "player"]);
    assert!(!overlap.status.success());
    assert!(String::from_utf8_lossy(&overlap.stderr).contains("overlaps protected input"));
    assert_eq!(fs::read(&slot).unwrap(), b"existing save");

    let result = import(root, &[]);

    // The deliberately incomplete executable stops conversion after cleanup.
    assert!(!result.status.success());
    assert!(String::from_utf8_lossy(&result.stderr).contains("game and interface"));
    assert_eq!(fs::read(&slot).unwrap(), b"existing save");
    assert!(!root.join("player/backups").exists());
    assert!(!root.join("local/all-assets/obsolete.ktx2").exists());
    assert_eq!(
        fs::read(root.join("local/extracted-discs/disc1/sys/main.dol")).unwrap(),
        b"extracted source fixture"
    );
    assert_eq!(
        fs::read(root.join("local/disc1.rvz")).unwrap(),
        b"original disc fixture"
    );
}

#[test]
fn recook_preserves_installed_edits_and_rejects_overlapping_mods_before_cleanup() {
    let directory = tempfile::tempdir().unwrap();
    let root = directory.path();
    previous_cook(root);
    let layer = root.join("local/all-assets/mods/000100-ghost-wolf");
    fs::create_dir_all(&layer).unwrap();
    fs::write(
        layer.join(".resonance-arte-mod"),
        b"resonance generated arte mod v1\n",
    )
    .unwrap();
    fs::write(layer.join("overlay.sym"), b"author edits").unwrap();
    let result = import(root, &["--mods-directory", "local/all-assets/mods"]);
    assert!(!result.status.success());
    assert!(String::from_utf8_lossy(&result.stderr).contains("overlaps protected input"));
    assert!(root.join("local/all-assets/obsolete.ktx2").is_file());
    assert!(!resonance_importer::install_ghost_wolf(&root.join("assets"), &layer).unwrap());
    assert_eq!(
        fs::read(layer.join("overlay.sym")).unwrap(),
        b"author edits"
    );
}

#[test]
fn migration_preserves_physical_bindings_and_backs_up_preferences_once() {
    use resonance_content::menu_data::CustomizeSettings;
    let directory = tempfile::tempdir().unwrap();
    let root = directory.path();
    let player = root.join("player");
    fs::create_dir(&player).unwrap();
    let path = player.join("config.toml");
    let mut settings = CustomizeSettings::default();
    settings.keymap.bindings[0].push(resonance_content::input::PhysicalInput::Key("KeyJ".into()));
    let old = format!(
        "button_map = [1, 0, 2, 3, 4, 5, 6]\n{}",
        toml::to_string_pretty(&settings).unwrap()
    );
    fs::write(&path, &old).unwrap();
    for _ in 0..2 {
        let output = import(root, &["migrate-saves"]);
        assert!(
            output.status.success(),
            "{}",
            String::from_utf8_lossy(&output.stderr)
        );
    }
    let actual: CustomizeSettings = toml::from_str(&fs::read_to_string(path).unwrap()).unwrap();
    settings.keymap.bindings.swap(0, 1);
    assert_eq!(actual, settings);
    let mut backups = fs::read_dir(player.join("backups")).unwrap();
    let backup = backups.next().unwrap().unwrap().path();
    assert!(backups.next().is_none());
    assert_eq!(fs::read_to_string(backup.join("config.toml")).unwrap(), old);
    assert!(!root.join("local/mods").exists());
}

#[test]
fn invalid_disc_images_leave_extraction_and_assets_alone() {
    let directory = tempfile::tempdir().unwrap();
    let root = directory.path();
    previous_cook(root);
    fs::write(root.join("local/disc2.rvz"), b"original disc 2 fixture").unwrap();

    for args in [
        &["local/disc1.rvz", "local/disc2.rvz"][..],
        &["extract", "--disc", "local/disc2.rvz"][..],
    ] {
        let result = import(root, args);

        // Invalid images fail before clearing their disc's output. Neither the
        // combined command nor an independent disc 2 extract may start a cook.
        assert!(!result.status.success());
        let stderr = String::from_utf8_lossy(&result.stderr);
        assert!(stderr.contains("open disc image"));
        assert!(!stderr.contains("Cooking asset library"));
        assert_eq!(
            fs::read(root.join("local/extracted-discs/disc1/sys/main.dol")).unwrap(),
            b"extracted source fixture"
        );
        assert_eq!(
            fs::read(root.join("local/all-assets/obsolete.ktx2")).unwrap(),
            b"old texture"
        );
        assert_eq!(
            fs::read(root.join("local/disc1.rvz")).unwrap(),
            b"original disc fixture"
        );
        assert_eq!(
            fs::read(root.join("local/disc2.rvz")).unwrap(),
            b"original disc 2 fixture"
        );
    }
}

#[test]
fn disc_images_inside_extraction_are_rejected_before_cleanup() {
    for (inside, disc_directory) in [(0, "disc1"), (1, "disc1"), (0, "disc2"), (1, "disc2")] {
        let directory = tempfile::tempdir().unwrap();
        let root = directory.path();
        previous_cook(root);
        fs::write(root.join("local/disc2.rvz"), b"original disc 2 fixture").unwrap();
        let mut discs = ["local/disc1.rvz", "local/disc2.rvz"];
        let original = fs::read(root.join(discs[inside])).unwrap();
        let scope = root.join("local/extracted-discs").join(disc_directory);
        fs::create_dir_all(&scope).unwrap();
        let protected = format!("local/extracted-discs/{disc_directory}/original.rvz");
        discs[inside] = &protected;
        fs::write(root.join(discs[inside]), &original).unwrap();

        let result = import(root, &discs);

        assert!(!result.status.success());
        let stderr = String::from_utf8_lossy(&result.stderr);
        assert!(stderr.contains("overlaps protected input"));
        assert!(!stderr.contains("Reading disc "));
        assert!(!stderr.contains("Cooking asset library"));
        assert_eq!(fs::read(root.join(discs[inside])).unwrap(), original);
        assert_eq!(
            fs::read(root.join("local/extracted-discs/disc1/sys/main.dol")).unwrap(),
            b"extracted source fixture"
        );
        assert_eq!(
            fs::read(root.join("local/all-assets/obsolete.ktx2")).unwrap(),
            b"old texture"
        );
    }
}

#[test]
fn missing_disc_image_leaves_extraction_and_assets_alone() {
    let directory = tempfile::tempdir().unwrap();
    let root = directory.path();
    previous_cook(root);

    let result = import(root, &["local/disc1.rvz", "local/missing-disc2.rvz"]);

    assert!(!result.status.success());
    assert!(
        String::from_utf8_lossy(&result.stderr).contains("open disc image local/missing-disc2.rvz")
    );
    assert!(
        root.join("local/extracted-discs/disc1/sys/main.dol")
            .is_file()
    );
    assert!(root.join("local/all-assets/obsolete.ktx2").is_file());
}

#[test]
fn supplying_only_one_disc_leaves_extraction_and_assets_alone() {
    let directory = tempfile::tempdir().unwrap();
    let root = directory.path();
    previous_cook(root);

    let result = import(root, &["local/disc1.rvz"]);

    assert!(!result.status.success());
    assert!(String::from_utf8_lossy(&result.stderr).contains("<DISC_2>"));
    assert!(
        root.join("local/extracted-discs/disc1/sys/main.dol")
            .is_file()
    );
    assert!(root.join("local/all-assets/obsolete.ktx2").is_file());
}

#[test]
fn missing_extraction_leaves_the_previous_asset_library_alone() {
    let directory = tempfile::tempdir().unwrap();
    let root = directory.path();
    fs::create_dir_all(root.join("local/all-assets")).unwrap();
    fs::write(root.join("local/all-assets/obsolete.ktx2"), b"old texture").unwrap();

    let result = import(root, &[]);

    assert!(!result.status.success());
    assert!(String::from_utf8_lossy(&result.stderr).contains("missing extracted GameCube input"));
    assert!(root.join("local/all-assets/obsolete.ktx2").is_file());
}

fn succeeds(output: std::process::Output) {
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
}

#[test]
fn either_disc_extracts_fresh_independently_and_disc_two_keeps_disc_one() -> std::io::Result<()> {
    let root = tempfile::tempdir()?;
    image(&root.path().join("first.iso"), 0, &["keep.bin"])?;
    let saves = root.path().join("player/saves");
    fs::create_dir_all(&saves)?;
    let slot = saves.join("slot-a-001.json");
    fs::write(&slot, b"existing save")?;
    let overlap = import(
        root.path(),
        &[
            "extract",
            "--disc",
            "first.iso",
            "--output",
            "player/saves",
            "--skip-save-migration",
        ],
    );
    assert!(!overlap.status.success());
    assert!(String::from_utf8_lossy(&overlap.stderr).contains("overlaps protected input"));
    assert_eq!(fs::read(slot)?, b"existing save");
    let mut files = SUPPLEMENT.to_vec();
    files.push("unused.bin");
    image(&root.path().join("second.iso"), 1, &files)?;
    succeeds(import(root.path(), &["extract", "--disc", "second.iso"]));
    assert!(!root.path().join("local/extracted-discs/disc1").exists());
    succeeds(import(root.path(), &["extract", "--disc", "first.iso"]));
    let first = root
        .path()
        .join("local/extracted-discs/disc1/files/keep.bin");
    let expected = 1u32.to_be_bytes();
    assert_eq!(fs::read(&first)?, expected);
    let second = root.path().join("local/extracted-discs/disc2");
    fs::write(second.join("stale.bin"), b"obsolete")?;
    succeeds(import(root.path(), &["extract", "--disc", "second.iso"]));
    assert_eq!(fs::read(&first)?, expected);
    assert!(!second.join("stale.bin").exists());
    assert!(!second.join("sys").exists());
    assert!(!second.join("files/unused.bin").exists());
    // The fixture stores each file's FST row number as its four-byte payload.
    for (path, row) in SUPPLEMENT
        .into_iter()
        .zip([3u32, 4, 5, 6, 7, 9, 10, 11, 12])
    {
        assert_eq!(
            fs::read(second.join("files").join(path))?,
            row.to_be_bytes(),
            "{path}"
        );
    }
    let regenerated = second.join("files/MOV/as2.h4m");
    let original = fs::read(&regenerated)?;
    fs::write(&regenerated, b"corrupt")?;
    succeeds(import(root.path(), &["extract", "--disc", "second.iso"]));
    assert_eq!(fs::read(regenerated)?, original);
    assert_eq!(fs::read(&first)?, expected);
    // A successful disc 1 is retained even when the following supplement fails.
    image(&root.path().join("incomplete.iso"), 1, &SUPPLEMENT[..8])?;
    let mut duplicate = SUPPLEMENT;
    duplicate[8] = "MOV/as2.h4m";
    image(&root.path().join("duplicate.iso"), 1, &duplicate)?;
    fs::create_dir_all(root.path().join("local/all-assets"))?;
    let asset = root.path().join("local/all-assets/existing.ktx2");
    fs::write(&asset, b"previous cook")?;
    let marker = second.join("previous-extraction.txt");
    fs::write(&marker, b"keep until validated")?;
    for (disc, error) in [
        ("incomplete.iso", "supplement is incomplete"),
        (
            "duplicate.iso",
            "duplicate disc two supplement entry: MOV/as2.h4m",
        ),
    ] {
        fs::remove_dir_all(root.path().join("local/extracted-discs/disc1"))?;
        let failed = import(root.path(), &["first.iso", disc]);
        let stderr = String::from_utf8_lossy(&failed.stderr);
        assert!(
            !failed.status.success() && stderr.contains(error),
            "{stderr}"
        );
        assert!(!stderr.contains("Cooking asset library"));
        assert_eq!(fs::read(&first)?, expected);
        assert_eq!(fs::read(&marker)?, b"keep until validated");
        assert_eq!(fs::read(second.join("files/MOV/as2.h4m"))?, original);
        assert_eq!(fs::read(&asset)?, b"previous cook");
    }
    Ok(())
}

#[test]
fn compressed_images_extract_the_same_files_as_iso() -> std::io::Result<()> {
    let root = tempfile::tempdir()?;
    image(&root.path().join("reference.iso"), 1, &SUPPLEMENT)?;
    succeeds(import(root.path(), &["extract", "--disc", "reference.iso"]));
    let output = root.path().join("local/extracted-discs/disc2/files");
    let expected: Vec<_> = SUPPLEMENT
        .iter()
        .map(|path| fs::read(output.join(path)).unwrap())
        .collect();
    let fixtures = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/disc-codecs");
    for name in [
        "none.rvz",
        "bzip2.rvz",
        "lzma.rvz",
        "lzma2.rvz",
        "zstd.rvz",
        "deflate.gcz",
    ] {
        fs::copy(fixtures.join(name), root.path().join(name))?;
        for path in SUPPLEMENT {
            fs::write(output.join(path), b"replace on fresh extraction")?;
        }
        let result = import(root.path(), &["extract", "--disc", name]);
        assert!(
            result.status.success(),
            "{name}: {}",
            String::from_utf8_lossy(&result.stderr)
        );
        for (path, expected) in SUPPLEMENT.iter().zip(&expected) {
            assert_eq!(fs::read(output.join(path))?, *expected, "{name}: {path}");
        }
        let truncated = fs::read(fixtures.join(name))?;
        fs::write(root.path().join(name), &truncated[..truncated.len() / 2])?;
        assert!(
            !import(root.path(), &["extract", "--disc", name])
                .status
                .success(),
            "{name}: accepted truncated image"
        );
    }
    Ok(())
}
