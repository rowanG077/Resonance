use resonance_script::SourceTree;
pub use resonance_script::reject_symlinks as regular;
use std::{
    collections::BTreeMap,
    path::{Path, PathBuf},
};
use symphonia_script::compiler::SourceResolver;

pub fn files(root: &Path, extension: &str) -> anyhow::Result<Vec<PathBuf>> {
    resonance_script::source_files(root, extension, false)
}

pub fn definitions(library: &Path) -> Result<BTreeMap<String, String>, Box<dyn std::error::Error>> {
    let sources = SourceTree::load(library.join("scripts"))?;
    let definitions: BTreeMap<_, _> = sources
        .modules()
        .filter(|module| module.starts_with("std::"))
        .map(|module| {
            (
                module.to_owned(),
                sources.source(module).unwrap().to_owned(),
            )
        })
        .collect();
    if definitions.is_empty() {
        return Err("library has no published standard definitions".into());
    }
    Ok(definitions)
}
