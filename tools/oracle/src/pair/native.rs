//! A comparison may fail after both engines have produced usable evidence.
//! Complete the native stage separately and bind its inputs and outputs.
use super::*;
use std::time::SystemTime;

type Inventory = BTreeMap<String, (u64, SystemTime)>;

fn inventory(root: &Path) -> Result<Inventory> {
    fn visit(directory: &Path, prefix: &str, files: &mut Inventory) -> Result<()> {
        for entry in fs::read_dir(directory)? {
            let entry = entry?;
            let component = entry.file_name();
            let name = component.to_str().context("non-UTF-8 recording input")?;
            let name = format!("{prefix}{name}");
            let metadata = entry.metadata()?;
            if metadata.is_dir() {
                visit(&entry.path(), &format!("{name}/"), files)?;
            } else {
                metadata
                    .is_file()
                    .require_with(|| format!("expected regular file: {name}"))?;
                files.insert(name, (metadata.len(), metadata.modified()?));
            }
        }
        Ok(())
    }
    let mut files = Inventory::new();
    visit(&reject_links(root)?, "", &mut files)?;
    Ok(files)
}

pub(super) struct Cooked {
    files: Inventory,
    identity: Value,
}

impl Cooked {
    pub(super) fn read(root: &Path) -> Result<(Self, Library)> {
        let files = inventory(root)?;
        let library = Library::open(root, &[])?;
        // Include inactive languages and lazy media. A path is relative to
        // the cooked root so a byte-identical copy has the same identity.
        let hashes = content_assets::library::ordered(
            files.keys(),
            (128, 8, 16),
            "cooked hashing worker panicked",
            |name| file_hash(&root.join(name)),
        )?;
        let mut digest = Sha256::new();
        for (name, hash) in files.keys().zip(hashes) {
            digest.update((name.len() as u64).to_le_bytes());
            digest.update(name.as_bytes());
            digest.update(hash);
        }
        let identity = json!({
            "namespace":{
                "descriptor":library.descriptor(), "text":library.language(),
                "audio":library.audio_language(), "mods":[],
            },
            "cooked_sha256":hash_text(digest.finalize().into()),
        });
        Ok((Self { files, identity }, library))
    }

    pub(super) fn verify(&self, root: &Path, recording: &Value) -> Result<()> {
        (inventory(root)? == self.files).require("cooked tree changed during native replay")?;
        (recording["identity"] == self.identity["namespace"])
            .require("missing or different native replay namespace")
    }
}

pub(super) struct Stage {
    directory: PathBuf,
    binary: String,
    files: BTreeMap<String, String>,
}

impl Stage {
    pub(super) fn inspect(directory: &Path, binary: String, captures: &[&str]) -> Result<Self> {
        (binary.len() == 64 && binary.bytes().all(|b| b.is_ascii_hexdigit()))
            .require("missing or invalid native renderer hash")?;
        let mut files = BTreeMap::new();
        for name in inventory(directory)?.into_keys() {
            files.insert(name.clone(), file_hash(&directory.join(name))?);
        }
        let require_file = |name: &str| {
            files
                .contains_key(name)
                .require_with(|| format!("missing native evidence: {name}"))
        };
        for name in ["replay.json", "recording.json", "audio.wav"] {
            require_file(name)?;
        }
        for capture in captures {
            require_file(&format!("{capture}.png"))?;
            require_file(&format!("{capture}.json"))?;
        }
        Ok(Self {
            directory: directory.to_owned(),
            binary,
            files,
        })
    }

    pub(super) fn receipt(&self, pair: &Pair, bytes: &[u8], cooked: &Cooked) -> Result<Value> {
        let mut receipt = json!({
            "native_complete":true, "case_sha256":sha256(bytes),
            "native_binary_sha256":self.binary,
            "native_save_sha256":pair.native_save.sha256, "native_replay_sha256":pair.native_replay.sha256,
            "native_recording_sha256":self.files["recording.json"],
            "native_files_sha256":self.files, "content_identity":cooked.identity,
        });
        receipt["native_stage_sha256"] = json!(sha256(&serde_json::to_vec(&receipt)?));
        Ok(receipt)
    }

    pub(super) fn reuse(
        path: &Path,
        pair: &Pair,
        captures: &[&str],
        cooked: &Cooked,
    ) -> Result<Self> {
        let bytes = fs::read(reject_links(&path.join("case.json"))?)?;
        let previous: Pair = serde_json::from_slice(&bytes)?;
        (pair.native_save.sha256 == previous.native_save.sha256
            && pair.native_replay.sha256 == previous.native_replay.sha256)
            .require("native reference save/replay differs from the paired fixture")?;
        let report: Value = read_json(reject_links(&path.join("report.json"))?)?;
        (report["native_complete"] == true)
            .require("native reference has no completed native stage")?;
        let binary = report["native_binary_sha256"]
            .as_str()
            .context("missing native renderer hash")?;
        let stage = Self::inspect(&path.join("native"), binary.to_owned(), captures)?;
        let receipt = stage.receipt(pair, &bytes, cooked)?;
        for (key, value) in receipt.as_object().unwrap() {
            (report[key] == *value)
                .require_with(|| format!("native reference differs from receipt at {key}"))?;
        }
        Ok(stage)
    }

    pub(super) fn copy(&self, destination: &Path) -> Result<()> {
        for name in self.files.keys() {
            let target = destination.join(name);
            fs::create_dir_all(target.parent().unwrap())?;
            fs::copy(reject_links(&self.directory.join(name))?, target)?;
        }
        self.verify(destination)
    }

    pub(super) fn verify(&self, directory: &Path) -> Result<()> {
        inventory(directory)?
            .keys()
            .eq(self.files.keys())
            .require("native output inventory changed")?;
        for (name, expected) in &self.files {
            check_hash(&directory.join(name), expected)?;
        }
        Ok(())
    }
}

#[test]
fn failed_comparison_can_reuse_only_its_intact_native_stage() -> Result<()> {
    // Exercise the receipt boundary with a real manifest. No private save,
    // keyboard input or Dolphin state is needed to detect mixed directories.
    let bytes = include_bytes!("../../cases/iselia-boundaries-pair.json");
    let pair: Pair = serde_json::from_slice(bytes)?;
    let dir = tempfile::tempdir()?;
    let root = dir.path();
    let native = root.join("native");
    fs::create_dir(&native)?;
    fs::write(root.join("case.json"), bytes)?;
    for file in [
        "recording.json",
        "audio.wav",
        "replay.json",
        "initial.json",
        "initial.png",
    ] {
        fs::write(native.join(file), file)?;
    }
    let cooked = Cooked {
        files: Inventory::new(),
        identity: json!({"cooked_sha256":sha256(b"assets")}),
    };
    let stage = Stage::inspect(&native, sha256(b"renderer"), &["initial"])?;
    let mut report = stage.receipt(&pair, bytes, &cooked)?;
    report["complete"] = json!(true);
    report["passed"] = json!(false);
    let reuse = || Stage::reuse(root, &pair, &["initial"], &cooked);
    let save = |report: &Value| fs::write(root.join("report.json"), report.to_string());
    save(&report)?;
    reuse()?.copy(&root.join("copy"))?;
    let paths = stage.files.keys().map(|name| native.join(name));
    for path in paths.chain([root.join("case.json")]) {
        let original = fs::read(&path)?;
        fs::write(&path, [original.as_slice(), b"\n"].concat())?;
        assert!(reuse().is_err(), "accepted changed {}", path.display());
        fs::write(path, original)?;
    }
    for (key, value) in [
        ("native_complete", json!(false)),
        ("native_binary_sha256", json!(sha256(b"other renderer"))),
        ("content_identity", Value::Null),
    ] {
        let mut stale = report.clone();
        stale[key] = value;
        save(&stale)?;
        assert!(reuse().is_err(), "accepted changed {key}");
    }
    Ok(())
}
