//! Compile original-game source from the same captured generation as its constants.
//! Preparation retains the resulting program; VM execution never reads source files.
use anyhow::{Context, Result, ensure};
use std::{
    collections::BTreeMap,
    sync::{Arc, Mutex, OnceLock},
};
use symphonia_script::{Program, scenario::Analysis};
use symphonia_script_compiler::{SourceResolver, scenario::Definitions};

/// Native code and the instruction graph used to discover its dependencies.
pub struct Prepared {
    pub program: Arc<Program>,
    pub analysis: Analysis,
}

#[derive(Clone, Default)]
pub(crate) struct Cache(Arc<Generation>);

#[derive(Default)]
struct Generation {
    definitions: OnceLock<Arc<Definitions>>,
    programs: Mutex<BTreeMap<String, Arc<Prepared>>>,
}

impl Clone for Generation {
    fn clone(&self) -> Self {
        Self {
            definitions: self.definitions.clone(),
            programs: Mutex::new(self.programs.lock().unwrap().clone()),
        }
    }
}

impl Cache {
    fn define(&self, sources: &impl SourceResolver) -> Result<()> {
        if self.0.definitions.get().is_none() {
            let _guard = self.0.programs.lock().unwrap();
            if self.0.definitions.get().is_none() {
                let definitions = Definitions::from_sources(sources)?;
                let _ = self.0.definitions.set(Arc::new(definitions));
            }
        }
        Ok(())
    }

    fn prepare(&self, path: &str, source: &[u8]) -> Result<Arc<Prepared>> {
        ensure!(
            path.ends_with(".sym"),
            "scenario must be .sym source: {path}"
        );
        let mut programs = self.0.programs.lock().unwrap();
        if let Some(prepared) = programs.get(path) {
            return Ok(prepared.clone());
        }
        let source = std::str::from_utf8(source)
            .with_context(|| format!("scenario is not UTF-8: {path}"))?;
        let definitions = self
            .0
            .definitions
            .get()
            .context("unprepared scenario definitions")?;
        let (program, analysis) =
            symphonia_script_compiler::scenario::compile_program(path, source, definitions)
                .with_context(|| format!("compile scenario {path}"))?;
        let prepared = Arc::new(Prepared {
            program: Arc::new(program),
            analysis,
        });
        programs.insert(path.into(), prepared.clone());
        Ok(prepared)
    }

    pub(crate) fn invalidate(&mut self, path: &str) {
        if !path.ends_with(".sym") {
            return;
        }
        let generation = Arc::make_mut(&mut self.0);
        let programs = generation.programs.get_mut().unwrap();
        if path.starts_with("scripts/") {
            generation.definitions.take();
            programs.clear();
        } else {
            programs.remove(path);
        }
    }
}

fn prepared(files: &crate::prepared::Files, path: &str) -> Result<Arc<Prepared>> {
    let source = files.read(path)?;
    if files.captured.scenarios.0.definitions.get().is_none() {
        files.captured.scenarios.define(&files.script_sources()?)?;
    }
    files.captured.scenarios.prepare(path, &source)
}

/// Compiled bytes for explicit binary inspection and dependency analysis.
pub fn read(files: &crate::prepared::Files, path: &str) -> Result<Arc<[u8]>> {
    Ok(prepared(files, path)?.analysis.data.clone())
}

/// Reuse the program admitted during dependency discovery.
pub fn program(files: &crate::prepared::Files, path: &str) -> Result<Arc<Program>> {
    Ok(prepared(files, path)?.program.clone())
}

pub fn capture(
    snapshot: &mut crate::library::Snapshot,
    path: &str,
    cancelled: &impl Fn() -> bool,
) -> Result<Arc<[u8]>> {
    Ok(capture_prepared(snapshot, path, cancelled)?
        .analysis
        .data
        .clone())
}

pub fn capture_program(
    snapshot: &mut crate::library::Snapshot,
    path: &str,
    cancelled: &impl Fn() -> bool,
) -> Result<Arc<Program>> {
    Ok(capture_prepared(snapshot, path, cancelled)?.program.clone())
}

/// Capture a native scenario with its validated program and dependency analysis.
pub fn capture_prepared(
    snapshot: &mut crate::library::Snapshot,
    path: &str,
    cancelled: &impl Fn() -> bool,
) -> Result<Arc<Prepared>> {
    ensure!(!cancelled(), "scenario preparation cancelled");
    let source = snapshot.read(path, crate::preparation::JSON_LIMIT)?;
    if snapshot.captured.scenarios.0.definitions.get().is_none() {
        let sources = crate::preparation::scripts(snapshot, cancelled)?;
        snapshot.captured.scenarios.define(&sources)?;
    }
    snapshot.captured.scenarios.prepare(path, &source)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn selected_source_and_constants_share_one_immutable_generation() -> Result<()> {
        let root = tempfile::tempdir()?;
        let script = "fields/example/scripts/scenario.sym";
        let definitions = "scripts/std/story.sym";
        let write = |path: &str, bytes: &[u8]| -> Result<()> {
            let path = root.path().join(path);
            std::fs::create_dir_all(path.parent().unwrap())?;
            Ok(std::fs::write(path, bytes)?)
        };
        write(
            crate::library::DESCRIPTOR,
            &serde_json::to_vec(&crate::library::Descriptor {
                version: crate::library::VERSION,
                game: crate::library::GAME.into(),
            })?,
        )?;
        write(
            script,
            b"script scenario; use std::story; code_base = 4;
            data { word(4); pc(entry); word(0); word(0); }
            task entry() { native::set_event_bit(story::StoryFlag::Custom); end; }",
        )?;
        let definition =
            |value| format!("script library; pub enum StoryFlag {{ Custom = {value} }}");
        write(definitions, definition(100).as_bytes())?;
        let library = crate::library::Library::open(root.path(), &[])?;
        let workers = library.snapshot().concurrent();
        let mut worker = workers.view();
        let bytes = capture(&mut worker, script, &|| false)?;
        assert_eq!(&bytes[8..10], &[0, 100]);
        assert!(Arc::ptr_eq(
            &bytes,
            &capture(&mut worker, script, &|| false)?
        ));
        let retained = crate::prepared::Files::capture_snapshot(
            &worker,
            || false,
            crate::diagnostics::Diagnostics::new(true),
        )?;
        let original = program(&retained, script)?;
        assert!(Arc::ptr_eq(
            &original,
            &capture_program(&mut worker, script, &|| false)?
        ));
        drop(worker);
        let snapshot = workers.finish()?;
        let files = crate::prepared::Files::from_snapshot(
            snapshot,
            || false,
            crate::diagnostics::Diagnostics::new(true),
        )?;
        assert!(Arc::ptr_eq(&original, &program(&files, script)?));
        assert!(Arc::ptr_eq(&bytes, &read(&files, script)?));

        write(definitions, definition(101).as_bytes())?;
        assert_eq!(read(&files, script)?, bytes);
        assert_eq!(
            &capture(&mut library.snapshot(), script, &|| false)?[8..10],
            &[0, 101]
        );
        let mut edited = files.clone();
        edited.insert(definitions.into(), definition(102).into_bytes().into());
        assert_eq!(&read(&edited, script)?[8..10], &[0, 102]);
        assert!(!Arc::ptr_eq(&original, &program(&edited, script)?));
        edited.insert(script.into(), Arc::from(b"invalid source".as_slice()));
        assert!(program(&edited, script).is_err());
        assert!(Arc::ptr_eq(&original, &program(&files, script)?));
        Ok(())
    }
}
