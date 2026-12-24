use std::{
    collections::BTreeMap,
    fs,
    path::{Path, PathBuf},
};
use symphonia_script_compiler::SourceResolver;
use symphonia_script_tools::SourceTree;

pub fn regular(path: &Path) -> std::io::Result<()> {
    let mut current = PathBuf::new();
    for component in path.components() {
        current.push(component);
        if matches!(component, std::path::Component::Prefix(_)) {
            continue;
        }
        match fs::symlink_metadata(&current) {
            Ok(metadata) if metadata.file_type().is_symlink() => {
                return Err(std::io::Error::other(format!(
                    "symbolic link: {}",
                    current.display()
                )));
            }
            Ok(_) => {}
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => break,
            Err(error) => return Err(error),
        }
    }
    Ok(())
}

pub fn files(root: &Path, extension: &str) -> std::io::Result<Vec<PathBuf>> {
    regular(root)?;
    let mut pending = vec![root.to_owned()];
    let mut result = Vec::new();
    while let Some(directory) = pending.pop() {
        for entry in fs::read_dir(directory)? {
            let entry = entry?;
            let kind = entry.file_type()?;
            if kind.is_symlink() {
                return Err(std::io::Error::other(format!(
                    "symbolic link: {}",
                    entry.path().display()
                )));
            } else if kind.is_dir() {
                pending.push(entry.path());
            } else if kind.is_file()
                && entry
                    .path()
                    .extension()
                    .is_some_and(|value| value == extension)
            {
                result.push(entry.path());
            }
        }
    }
    result.sort();
    Ok(result)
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
