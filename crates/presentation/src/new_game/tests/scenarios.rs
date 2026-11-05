//! Typed, staged gameplay checks. Each stage runs normal Rust against one live
//! fixture and must declare at least one observation before the next stage.
//! Equality pairs report both values. Bare predicates preserve negative checks.
//! Append a row pattern and cases after the fixture to exercise a matrix,
//! constructing a fresh fixture for each row.
macro_rules! observe {
    (@one $value:expr => $expected:expr) => {
        assert_eq!($value, $expected, "{}", stringify!($value))
    };
    (@one $predicate:expr) => {
        assert!($predicate)
    };
    ($($value:expr $(=> $expected:expr)?),+ $(,)?) => {
        $($crate::new_game::tests::scenarios::observe!(@one $value $(=> $expected)?);)+
    };
}

macro_rules! scenarios {
    ($reason:literal; $($case:ident $state:tt $body:tt)+) => {
        $crate::new_game::tests::scenarios::scenarios! {
            $(#[ignore = $reason] $case $state $body)+
        }
    };
    ($(
        $(#[$attr:meta])*
        $case:ident($state:pat = $fixture:expr $(; $row:pat in $rows:expr)?) {
            $({$($action:tt)*} => [$($check:expr $(=> $expected:expr)?),+ $(,)?];)+
        }
    )+) => {
        $(
            #[test]
            $(#[$attr])*
            fn $case() -> anyhow::Result<()> {
                $(for $row in ($rows).into_iter().inspect(|row| eprintln!("case {row:?}")))? {
                    let $state = &mut ($fixture);
                    $(
                        $($action)*
                        $crate::new_game::tests::scenarios::observe!($($check $(=> $expected)?),+);
                    )+
                }
                Ok(())
            }
        )+
    };
}

pub(crate) use {observe, scenarios};

use super::{Files, Library, Resident, Session, document, init_mod, installed_assets, load_save};
use anyhow::Result;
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
    pub work: tempfile::TempDir,
}

impl Install {
    pub fn new() -> Result<Self> {
        Self::at(installed_assets()?)
    }

    pub fn at(root: PathBuf) -> Result<Self> {
        Ok(Self {
            base: Library::open(&root, &[])?,
            root,
            work: tempfile::tempdir()?,
        })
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
    *resident.files.write().unwrap() = Some(Arc::new(Files::from_snapshot(
        library.snapshot(),
        || false,
        resident.diagnostics.clone(),
    )?));
    Ok(resident)
}

pub(crate) fn write_layer(root: &Path, path: &str, data: impl AsRef<[u8]>) -> Result<()> {
    let path = root.join(path);
    fs::create_dir_all(path.parent().unwrap())?;
    fs::write(path, data)?;
    Ok(())
}
