//! Compile the selected source and its standard definitions during preparation.
//! A running VM owns the resulting program and never reads the source again.
use anyhow::{Context, Result, ensure};
use std::sync::Arc;
use symphonia_script::compiler::{
    SourceResolver,
    scenario::{Definitions, Source},
};
use symphonia_script::{Program, scenario::Analysis};

/// Native code and the instruction graph used to discover its dependencies.
pub struct Prepared {
    pub program: Program,
    pub analysis: Analysis,
}

impl Prepared {
    fn binary(self) -> Result<Arc<[u8]>> {
        ensure!(
            self.program.assets().is_empty(),
            "named scenario assets have no original binary encoding"
        );
        Ok(self.analysis.data)
    }
}

fn compile(
    path: &str,
    source: Source,
    sources: &impl SourceResolver,
    library: Option<&crate::library::Library>,
) -> Result<Prepared> {
    ensure!(
        path.ends_with(".sym"),
        "scenario must be .sym source: {path}"
    );
    let mut definitions = Definitions::from_sources(sources)?;
    for descriptor in &crate::resources::registry()?.0.descriptors {
        if let crate::resources::Pattern::Resource { family, root, .. } = descriptor.pattern {
            definitions.register_asset_root(family, root);
        }
    }
    let (program, analysis) = source
        .compile_program(&definitions)
        .with_context(|| format!("compile scenario {path}"))?;
    for asset in program.assets() {
        library
            .context("named scenario assets require a content library")?
            .asset_reference(&asset.kind, &asset.path)
            .with_context(|| format!("{path}: invalid {} asset {}", asset.kind, asset.path))?;
    }
    Ok(Prepared { program, analysis })
}

fn source_text<'a>(path: &str, bytes: &'a [u8]) -> Result<&'a str> {
    std::str::from_utf8(bytes).with_context(|| format!("scenario is not UTF-8: {path}"))
}

fn prepared(files: &crate::prepared::Files, path: &str) -> Result<Prepared> {
    compile(
        path,
        Source::load(path, source_text(path, &files.read(path)?)?, |part| {
            files.read(part)
        })?,
        &files.script_sources()?,
        files.library(),
    )
}

/// Compiled bytes for explicit binary inspection and dependency analysis.
pub fn read(files: &crate::prepared::Files, path: &str) -> Result<Arc<[u8]>> {
    prepared(files, path)?.binary()
}

pub fn program(files: &crate::prepared::Files, path: &str) -> Result<Arc<Program>> {
    Ok(Arc::new(prepared(files, path)?.program))
}

/// Capture inputs for consumers that compile from frozen files. Scene assembly
/// must not also run the script worker's compiler.
pub(crate) fn capture_inputs(
    snapshot: &mut crate::library::Snapshot,
    path: &str,
    cancelled: &impl Fn() -> bool,
) -> Result<()> {
    let bytes = snapshot.read(path, crate::preparation::JSON_LIMIT)?;
    let source = source_text(path, &bytes)?;
    // Most imported scenarios are a single file. Avoid lexing those again
    // while the script worker is compiling them.
    if source.contains("include") {
        capture_source(snapshot, path, source, cancelled)?;
    }
    for path in snapshot
        .files_under("scripts/std")?
        .into_iter()
        .filter(|path| path.ends_with(".sym"))
    {
        ensure!(!cancelled(), "scenario preparation cancelled");
        snapshot.read(&path, crate::preparation::JSON_LIMIT)?;
    }
    Ok(())
}

pub fn capture(
    snapshot: &mut crate::library::Snapshot,
    path: &str,
    cancelled: &impl Fn() -> bool,
) -> Result<Arc<[u8]>> {
    capture_prepared(snapshot, path, cancelled)?.binary()
}

pub fn capture_program(
    snapshot: &mut crate::library::Snapshot,
    path: &str,
    cancelled: &impl Fn() -> bool,
) -> Result<Arc<Program>> {
    Ok(Arc::new(
        capture_prepared(snapshot, path, cancelled)?.program,
    ))
}

fn capture_source(
    snapshot: &mut crate::library::Snapshot,
    path: &str,
    source: &str,
    cancelled: &impl Fn() -> bool,
) -> Result<Source> {
    Ok(Source::load(path, source, |part| {
        ensure!(!cancelled(), "scenario preparation cancelled");
        snapshot.read(part, crate::preparation::JSON_LIMIT)
    })?)
}

pub fn capture_prepared(
    snapshot: &mut crate::library::Snapshot,
    path: &str,
    cancelled: &impl Fn() -> bool,
) -> Result<Prepared> {
    ensure!(!cancelled(), "scenario preparation cancelled");
    let bytes = snapshot.read(path, crate::preparation::JSON_LIMIT)?;
    let source = source_text(path, &bytes)?;
    let source = capture_source(snapshot, path, source, cancelled)?;
    let sources = crate::preparation::scripts(snapshot, cancelled)?;
    compile(path, source, &sources, Some(snapshot.library()))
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
        let workers = library.snapshot().concurrent();
        let mut scene = workers.view();
        capture_inputs(&mut scene, script, &|| false)?;
        assert!(scene.contains_key(gate));
        drop(scene);
        let bytes = capture(&mut workers.view(), script, &|| false)?;
        assert_eq!(&bytes[8..10], &[0, 100]);
        fixture.put("base", definitions, definition(101));
        assert_eq!(capture(&mut workers.view(), script, &|| false)?, bytes);
        let files = Arc::new(crate::library::tests::prepare(workers.finish()?, true)?);
        let original = program(&files, script)?;
        let reenter = || -> Result<_> {
            let mut next = library.snapshot_with(&files)?;
            next.reuse(files.clone())?;
            capture(&mut next, script, &|| false)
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
