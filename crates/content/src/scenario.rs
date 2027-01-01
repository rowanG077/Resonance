//! Compile the selected source and its standard definitions during preparation.
//! A running VM owns the resulting program and never reads the source again.
use crate::prelude::*;
use crate::{
    preparation::scripts,
    prepared::{Files, ScriptSources},
};
use symphonia_script::compiler::scenario::Source;
use symphonia_script::{Program, scenario::Analysis};

/// Native code and the instruction graph used to discover its dependencies.
pub struct Prepared {
    pub program: Program,
    pub analysis: Analysis,
}

impl Prepared {
    fn binary(self) -> Result<Arc<[u8]>> {
        self.program
            .assets()
            .is_empty()
            .require("named scenario assets have no original binary encoding")?;
        Ok(self.analysis.data)
    }
}

fn compile(
    path: &str,
    source: Source,
    sources: &ScriptSources,
    library: Option<&crate::library::Library>,
) -> Result<Prepared> {
    let (program, analysis) = source
        .compile_program(sources.definitions()?)
        .with_context(|| format!("compile scenario {path}"))?;
    for asset in program.assets() {
        library
            .context("named scenario assets require a content library")?
            .asset_reference(&asset.kind, &asset.path)
            .with_context(|| format!("{path}: invalid {} asset {}", asset.kind, asset.path))?;
    }
    Ok(Prepared { program, analysis })
}

fn load(path: &str, mut read: impl FnMut(&str) -> Result<Arc<[u8]>>) -> Result<Source> {
    path.ends_with(".sym")
        .require_with(|| format!("scenario must be .sym source: {path}"))?;
    let bytes = read(path)?;
    let source =
        std::str::from_utf8(&bytes).with_context(|| format!("scenario is not UTF-8: {path}"))?;
    Ok(Source::load(path, source, read)?)
}

fn prepared(files: &Files, path: &str) -> Result<Prepared> {
    let source = load(path, |part| files.read(part))?;
    compile(path, source, &files.script_sources()?, files.library())
}

/// Compiled bytes for explicit binary inspection and dependency analysis.
pub fn read(files: &Files, path: &str) -> Result<Arc<[u8]>> {
    prepared(files, path)?.binary()
}

pub fn program(files: &Files, path: &str) -> Result<Arc<Program>> {
    Ok(Arc::new(prepared(files, path)?.program))
}

/// Capture inputs for consumers that compile from frozen files. Scene assembly
/// must not also run the script worker's compiler.
pub(crate) fn capture_inputs(snapshot: &mut Snapshot, path: &str) -> Result<()> {
    let bytes = snapshot.read(path, JSON_LIMIT)?;
    let source =
        std::str::from_utf8(&bytes).with_context(|| format!("scenario is not UTF-8: {path}"))?;
    // Most imported scenarios are a single file. Avoid lexing those again
    // while the script worker is compiling them.
    if source.contains("include") {
        Source::load(path, source, |part| snapshot.read(part, JSON_LIMIT))?;
    }
    crate::preparation::capture_scripts(snapshot, "scripts/std")
}

pub fn capture(snapshot: &mut Snapshot, path: &str) -> Result<Arc<[u8]>> {
    capture_prepared(snapshot, path)?.binary()
}

pub fn capture_program(snapshot: &mut Snapshot, path: &str) -> Result<Arc<Program>> {
    Ok(Arc::new(capture_prepared(snapshot, path)?.program))
}

pub fn capture_prepared(snapshot: &mut Snapshot, path: &str) -> Result<Prepared> {
    let source = load(path, |part| snapshot.read(part, JSON_LIMIT))?;
    compile(path, source, &scripts(snapshot)?, Some(snapshot.library()))
}
#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reentry_reloads_mod_source_and_imports_without_changing_the_active_program() -> Result<()> {
        let fixture = crate::library::tests::Fixture::new();
        let mods = fixture.packages(["mod"])?;
        let script = "fields/example/scripts/scenario.sym";
        let definitions = "scripts/std/story.sym";
        let source = br#"script scenario; use std::story; events { entry entry; }
            include "puzzles/gate.sym";"#;
        let gate = "fields/example/scripts/puzzles/gate.sym";
        fixture.put(
            "base",
            gate,
            b"task entry() { native::set_event_bit(1); end; }\n",
        );
        fixture.put("base", script, b"shadowed base source");
        fixture.put("mod", script, source);
        let edit_gate = |value| {
            let diff = format!(
                "--- a/{gate}\n+++ b/{gate}\n@@ -1 +1 @@\n\
                -task entry() {{ native::set_event_bit(1); end; }}\n\
                +task entry() {{ native::set_event_bit({value}); end; }}\n"
            );
            fixture.put("mod", &format!("{gate}.patch"), diff)
        };
        edit_gate("story::StoryFlag::Custom");
        let definition =
            |value| format!("script library; pub enum StoryFlag {{ Custom = {value} }}");
        fixture.put("base", definitions, definition(100));
        let library = fixture.open_packages(&mods)?;
        let workers = library
            .prepare(crate::diagnostics::Diagnostics::new(true), &|| false)
            .concurrent();
        let mut scene = workers.view();
        assert!(scene.diagnostics().paranoid());
        capture_inputs(&mut scene, script)?;
        assert!(scene.contains_key(gate));
        drop(scene);
        let bytes = capture(&mut workers.view(), script)?;
        assert_eq!(&bytes[8..10], &[0, 100]);
        fixture.put("base", definitions, definition(101));
        assert_eq!(capture(&mut workers.view(), script)?, bytes);
        let files = Arc::new(Files::from_snapshot(workers.finish()?)?);
        let original = program(&files, script)?;
        let reenter = || -> Result<_> {
            let mut next = library.snapshot().with_common(&files)?;
            next.reuse(files.clone())?;
            capture(&mut next, script)
        };
        assert_eq!(&reenter()?[8..10], &[0, 101]);
        edit_gate("102");
        assert_eq!(&reenter()?[8..10], &[0, 102]);
        fixture.put("mod", script, b"invalid source");
        assert!(reenter().is_err());
        assert_eq!(read(&files, script)?, bytes);
        assert!(!Arc::ptr_eq(&original, &program(&files, script)?));
        fixture.put("mod", script, source);
        assert_eq!(&reenter()?[8..10], &[0, 102]);
        Ok(())
    }
}
