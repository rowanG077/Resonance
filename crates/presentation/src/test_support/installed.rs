//! Installed game fixtures for staged scene and save tests.

use super::{await_preparation, field_checkpoint, installed_assets};
use crate::{
    loading::{Cache, Pending, Resident},
    new_game::{FieldPackage, Session},
};
use anyhow::{Context, Result};
use resonance_content::session::SessionData;
use resonance_content::{
    diagnostics::Diagnostics,
    field::document,
    library::{self, Library, Mod, init_mod},
    preparation,
    prepared::Files,
};
use resonance_game::field::FieldCheckpoint;
use std::{
    fs,
    path::{Path, PathBuf},
    sync::Arc,
};

/// A temporary set of layers over a real installation. Reopen on each edit to
/// exercise the production resolution path without altering installed bytes.
pub(crate) struct Install {
    pub root: PathBuf,
    pub base: Library,
    pub work: std::sync::LazyLock<tempfile::TempDir>,
}

impl Install {
    pub fn new() -> Result<Self> {
        Self::at(installed_assets()?)
    }

    pub fn at(root: PathBuf) -> Result<Self> {
        Self::layered(root, &[])
    }

    pub fn layered(root: PathBuf, layers: &[PathBuf]) -> Result<Self> {
        Ok(Self {
            base: Library::open_paths(&root, layers)?,
            root,
            work: std::sync::LazyLock::new(|| {
                tempfile::tempdir().expect("create isolated mod workspace")
            }),
        })
    }

    pub fn prepare_ui(&self) -> Result<Files> {
        let (files, _) = capture(&self.base, |snapshot, diagnostics| {
            preparation::ui(snapshot, diagnostics, &|| false)?;
            preparation::gameplay(snapshot, diagnostics, &|| false)
        })?;
        Ok(files)
    }

    pub fn checkpoint_options(
        &self,
        checkpoint: FieldCheckpoint,
        capture: PathBuf,
    ) -> Result<crate::RunOptions> {
        let save = self.path("checkpoint.json");
        crate::saves::prepare_checkpoint_fixture(&self.base, checkpoint, &save)?;
        let mut options = super::run_options(&self.root);
        options.capture = Some(capture);
        options.saves.directory = Some(self.path("slots"));
        options.saves.load = Some(save);
        Ok(options)
    }

    pub fn field(&self, map: u32) -> Result<FieldPackage> {
        capture_field(
            &self.base,
            &self.base.native_key(map)?,
            &mut Cache::default(),
        )
    }

    pub fn path(&self, name: &str) -> PathBuf {
        self.work.path().join(name)
    }

    pub fn open(&self, layers: &[PathBuf]) -> Result<Library> {
        Library::open_paths(&self.root, layers)
    }

    pub fn entry(
        &self,
        map: u32,
        layer: &Path,
        on: document::EntryWhen,
        source: &str,
    ) -> Result<PathBuf> {
        init_mod(layer)?;
        let key = self.base.native_key::<document::Definition>(map)?;
        let mut definition = self.base.catalogue()?.get(&key)?.clone();
        definition.entry = Some(document::EntryTask {
            module: "entry".into(),
            task: "run".into(),
            arguments: Vec::new(),
            on,
        });
        write_layer(layer, &key.entry_path(), serde_json::to_vec(&definition)?)?;
        write_layer(layer, "scripts/entry.sym", source)?;
        Ok(layer.join("scripts/entry.sym"))
    }

    pub fn load(&self, library: &Library, bytes: &[u8]) -> Result<Session> {
        load_save(&self.root, &seeded(library)?, bytes)
    }
}

pub(crate) fn seeded(library: &Library) -> Result<Resident> {
    let resident = Resident::default();
    resident.files.install(Arc::new(Files::from_snapshot(
        library.snapshot(),
        || false,
        resident.diagnostics.clone(),
    )?));
    Ok(resident)
}

pub(crate) fn write_layer(
    root: &Path,
    path: impl AsRef<Path>,
    data: impl AsRef<[u8]>,
) -> Result<()> {
    let path = root.join(path);
    fs::create_dir_all(path.parent().unwrap())?;
    fs::write(path, data)?;
    Ok(())
}

pub(crate) fn capture_field(
    library: &Library,
    key: &document::Key,
    cache: &mut Cache,
) -> Result<FieldPackage> {
    FieldPackage::capture(library, key, cache, || false, Diagnostics::new(true))
        .with_context(|| format!("prepare field {key}"))
}

pub(crate) fn capture_world(library: &Library) -> Result<crate::overworld::Package> {
    crate::overworld::Selection::default()
        .capture(
            library,
            &mut Cache::default(),
            || false,
            Diagnostics::new(true),
        )
        .context("prepare named world")
}

pub(crate) fn load_save(root: &Path, resident: &Resident, bytes: &[u8]) -> Result<Session> {
    await_preparation(&Pending::start(
        root.to_owned(),
        Some(bytes.to_vec()),
        None,
        resident,
    )?)
}

/// Own the temporary files as long as a fixture may lazily read a page.
pub(crate) struct Overlay(tempfile::TempDir);
impl Overlay {
    pub fn empty() -> Result<Self> {
        Ok(Self(tempfile::tempdir()?))
    }

    pub fn new() -> Result<Self> {
        let root = Self::empty()?;
        init_mod(root.0.path())?;
        Ok(root)
    }
    pub fn write(&self, path: impl AsRef<Path>, bytes: impl AsRef<[u8]>) -> Result<()> {
        write_layer(self.0.path(), path, bytes)
    }
    pub fn base() -> Result<Self> {
        let root = Self::empty()?;
        root.save(
            library::DESCRIPTOR,
            &library::Descriptor {
                version: library::VERSION,
                game: library::GAME.into(),
            },
        )?;
        Ok(root)
    }

    pub fn library(&self) -> Result<Library> {
        Library::open(&self.path(), &[])
    }

    pub fn modded(&self, name: &str, overlay: &Self) -> Result<Library> {
        Library::open(
            &self.path(),
            &[Mod {
                name: name.into(),
                root: overlay.path(),
            }],
        )
    }

    pub fn save(&self, path: impl AsRef<Path>, value: impl serde::Serialize) -> Result<()> {
        self.write(path, serde_json::to_vec(&value)?)
    }

    pub fn read<T: serde::de::DeserializeOwned>(&self, path: &str) -> Result<T> {
        let bytes = fs::read(self.path().join(path))?;
        serde_json::from_slice(&bytes).with_context(|| format!("read fixture {path}"))
    }

    pub fn path(&self) -> PathBuf {
        self.0.path().to_owned()
    }
    pub fn open(&self, root: &Path) -> Result<Library> {
        Library::open_paths(root, &[self.path()])
    }
}

pub(crate) fn capture<T>(
    library: &Library,
    read: impl FnOnce(&mut resonance_content::library::Snapshot, &Diagnostics) -> Result<T>,
) -> Result<(Files, T)> {
    let diagnostics = Diagnostics::new(true);
    let mut snapshot = library.snapshot();
    let loaded = read(&mut snapshot, &diagnostics)?;
    Ok((
        Files::from_snapshot(snapshot, || false, diagnostics)?,
        loaded,
    ))
}

pub(crate) fn gameplay(library: &Library) -> Result<(Files, SessionData)> {
    let (files, _) = capture(library, |s, d| preparation::gameplay(s, d, &|| false))?;
    let data = SessionData::load(&files)?;
    Ok((files, data))
}

pub(crate) fn iselia(
    library: &Library,
    diagnostics: Diagnostics,
) -> Result<(FieldPackage, FieldCheckpoint)> {
    let field = FieldPackage::capture(
        library,
        &library.native_key(332)?,
        &mut Default::default(),
        || false,
        diagnostics,
    )?;
    let checkpoint = field_checkpoint(&field.menu.files)?;
    Ok((field, checkpoint))
}

impl Session {
    pub(crate) fn iselia(library: &Library, paranoid: bool) -> Result<Self> {
        let (package, checkpoint) = iselia(library, Diagnostics::new(paranoid))?;
        Self::load_prepared(Arc::new(package), Some(&checkpoint), None)
    }
}
