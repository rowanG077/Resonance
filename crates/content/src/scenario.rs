//! Compile the selected source and its standard definitions during preparation.
//! A running VM owns the resulting program and never reads the source again.
use anyhow::{Context, Result, ensure};
use std::sync::Arc;
use symphonia_script::{Program, scenario::Analysis};
use symphonia_script_compiler::{SourceResolver, scenario::Definitions};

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
    source: &[u8],
    sources: &impl SourceResolver,
    library: Option<&crate::library::Library>,
) -> Result<Prepared> {
    ensure!(
        path.ends_with(".sym"),
        "scenario must be .sym source: {path}"
    );
    let source =
        std::str::from_utf8(source).with_context(|| format!("scenario is not UTF-8: {path}"))?;
    let mut definitions = Definitions::from_sources(sources)?;
    for descriptor in &crate::resources::registry()?.0.descriptors {
        if let (Some(family), crate::resources::Pattern::Resource { root, .. }) =
            (descriptor.family, &descriptor.pattern)
        {
            definitions.register_asset_root(family, root);
        }
    }
    let (program, analysis) =
        symphonia_script_compiler::scenario::compile_program(path, source, &definitions)
            .with_context(|| format!("compile scenario {path}"))?;
    for asset in program.assets() {
        library
            .context("named scenario assets require a content library")?
            .asset_reference(&asset.kind, &asset.path)
            .with_context(|| format!("{path}: invalid {} asset {}", asset.kind, asset.path))?;
    }
    Ok(Prepared { program, analysis })
}

fn prepared(files: &crate::prepared::Files, path: &str) -> Result<Prepared> {
    compile(
        path,
        &files.read(path)?,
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
    snapshot.read(path, crate::preparation::JSON_LIMIT)?;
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

pub fn capture_prepared(
    snapshot: &mut crate::library::Snapshot,
    path: &str,
    cancelled: &impl Fn() -> bool,
) -> Result<Prepared> {
    ensure!(!cancelled(), "scenario preparation cancelled");
    let source = snapshot.read(path, crate::preparation::JSON_LIMIT)?;
    let sources = crate::preparation::scripts(snapshot, cancelled)?;
    compile(path, &source, &sources, Some(snapshot.library()))
}
#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reentry_reloads_mod_source_and_imports_without_changing_the_active_program() -> Result<()> {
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
        let source = b"script scenario; use std::story; code_base = 4;
            data { word(4); pc(entry); word(0); word(0); }
            task entry() { native::set_event_bit(story::StoryFlag::Custom); end; }";
        write(script, b"shadowed base source")?;
        let layer = tempfile::tempdir()?;
        let selected = layer.path().join(script);
        std::fs::create_dir_all(selected.parent().unwrap())?;
        std::fs::write(&selected, source)?;
        let definition =
            |value| format!("script library; pub enum StoryFlag {{ Custom = {value} }}");
        write(definitions, definition(100).as_bytes())?;
        let library = crate::library::Library::open_paths(root.path(), &[layer.path().to_owned()])?;
        let workers = library.snapshot().concurrent();
        let bytes = capture(&mut workers.view(), script, &|| false)?;
        assert_eq!(&bytes[8..10], &[0, 100]);
        write(definitions, definition(101).as_bytes())?;
        assert_eq!(capture(&mut workers.view(), script, &|| false)?, bytes);
        let files = Arc::new(crate::prepared::Files::from_snapshot(
            workers.finish()?,
            || false,
            crate::diagnostics::Diagnostics::new(true),
        )?);
        let original = program(&files, script)?;
        let reenter = || -> Result<_> {
            let mut next = library.snapshot_with(&files)?;
            next.reuse(files.clone())?;
            capture(&mut next, script, &|| false)
        };
        assert_eq!(&reenter()?[8..10], &[0, 101]);
        std::fs::write(&selected, b"invalid source")?;
        assert!(reenter().is_err());
        assert_eq!(read(&files, script)?, bytes);
        assert!(!Arc::ptr_eq(&original, &program(&files, script)?));
        std::fs::write(&selected, source)?;
        assert_eq!(&reenter()?[8..10], &[0, 101]);
        Ok(())
    }
}
