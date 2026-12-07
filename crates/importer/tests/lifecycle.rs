use std::{fs, path::Path, process::Command};

mod common;
use common::{FIXTURE_FILES, image};

const BASE: &str = "local/steam-assets";
const EXAMPLE: &str = "local/mods/000100-ghost-wolf";
const BASE_DISC: &str = "local/steam-assets/disc.rvz";
const DISC: &str = "local/mods/000001-gamecube-augmentation/disc.rvz";

fn import(root: &Path, args: &[&str]) -> std::process::Output {
    Command::new(env!("CARGO_BIN_EXE_resonance-import"))
        .current_dir(root)
        .arg("--save-directory")
        .arg(root.join("player"))
        .args(args)
        .output()
        .unwrap()
}

// Every installed file, input and save declared by a case must remain intact.
fn preserves(files: &[(&str, &[u8])], run: impl FnOnce(&Path)) {
    let directory = tempfile::tempdir().unwrap();
    let root = directory.path();
    resonance_importer::descriptor::cook(&root.join(BASE)).unwrap();
    let texture = ("local/steam-assets/existing.ktx2", &b"old texture"[..]);
    let protected = || files.iter().chain([&texture]);
    for &(path, bytes) in protected() {
        let path = root.join(path);
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(path, bytes).unwrap();
    }
    run(root);
    for &(path, bytes) in protected() {
        assert_eq!(fs::read(root.join(path)).unwrap(), bytes, "{path}");
    }
}

#[track_caller]
fn rejects(root: &Path, args: &[&str], expected: &str) {
    let output = import(root, args);
    let stderr = String::from_utf8_lossy(&output.stderr);
    assert!(
        !output.status.success() && stderr.contains(expected),
        "{args:?}: {stderr}"
    );
}

/// Each scenario owns an isolated prior installation. Its protected files
/// become both the inputs to the CLI and the expected bytes after the run.
macro_rules! installed {
    ($($name:ident($root:ident $(, $path:expr => $bytes:expr)* $(,)?) $steps:block)+) => {$(
        #[test]
        fn $name() {
            preserves(&[$(($path, $bytes)),*], |$root| $steps);
        }
    )+};
}

installed! {
    failed_steam_import_preserves_the_previous_library_and_saves(root,
        "installation/TOS.exe" => b"incomplete executable",
        "player/saves/slot-001.json" => b"existing save",
    ) {
        for args in [
            &["steam", BASE][..],
            &["steam", "local/mods", "--category", "tables"],
        ] {
            rejects(root, args, "overlaps protected input");
        }
        rejects(root, &["steam", "installation"], "read Steam executable");
    }

    reimport_preserves_installed_example_edits(root,
        &format!("{EXAMPLE}/overlay.sym") => b"author edits",
    ) {
        let installed = resonance_importer::install_ghost_wolf(&root.join(BASE), &root.join(EXAMPLE));
        assert!(!installed.unwrap());
    }

    prevents_replacing_directories_containing_the_requested_disc(root,
        BASE_DISC => b"disc image",
        DISC => b"disc image",
    ) {
        for disc in [BASE_DISC, DISC] {
            rejects(root, &["steam", "installation", "--gamecube", disc], "overlaps protected input");
        }
        rejects(root, &["augment", DISC], "overlaps protected input");
    }

    failed_augmentation_preserves_the_library_and_installed_mod(root,
        "local/mods/000001-gamecube-augmentation/existing.ktx2" => b"previous mod",
        "invalid.rvz" => b"invalid image",
    ) {
        // Both valid ISO images have a real file table, but no mod resources.
        for disc in [0, 1] {
            let path = root.join("disc.iso");
            let original = image(&path, disc, &FIXTURE_FILES).unwrap();
            rejects(root, &["augment", "disc.iso"], "missing GameCube resource");
            assert_eq!(fs::read(path).unwrap(), original);
        }
        for name in ["missing.iso", "invalid.rvz"] {
            rejects(root, &["augment", name], "open disc image");
        }
        assert!(!root.join("player").exists());
    }

    compressed_images_reach_the_same_resource_check_as_iso(root) {
        let fixtures = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/disc-codecs");
        for name in [
            "none.rvz",
            "bzip2.rvz",
            "lzma.rvz",
            "lzma2.rvz",
            "zstd.rvz",
            "deflate.gcz",
        ] {
            fs::copy(fixtures.join(name), root.join(name)).unwrap();
            rejects(root, &["augment", name], "missing GameCube resource");
        }
    }
}

#[test]
fn invalid_command_combinations_fail_before_import() {
    let directory = tempfile::tempdir().unwrap();
    let options = [
        &[][..],
        &["first.iso", "second.iso"],
        &["steam", "installation", "--output", "alternate"],
        &["steam", "installation", "--mods-directory", "alternate"],
        &["augment", "first.iso", "--assets", "alternate"],
        &[
            "steam",
            "installation",
            "--category",
            "tables",
            "--gamecube",
            "first.iso",
        ],
    ];
    for args in options {
        let result = import(directory.path(), args);
        assert_eq!(result.status.code(), Some(2), "{args:?}");
    }
    assert!(!directory.path().join("local").exists());
}
