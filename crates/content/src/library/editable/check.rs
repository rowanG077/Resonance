//! Release checks use the same layer selection and script reader as the game.
use super::*;
use crate::preparation::JSON_LIMIT;

/// Check English and mod languages, or every installed text/audio pair.
/// Reuse the scanned layers and decoded collections for every selection.
pub fn check_mods(
    root: &Path,
    mods: &[PathBuf],
    all_languages: bool,
    mut checked: impl FnMut(&Library) -> Result<()>,
) -> Result<()> {
    Inputs::paths(root, mods)?.check_selections(all_languages, |library| {
        if (library.language(), library.audio_language()) == ENGLISH {
            check_scripts(&library.index)?;
        }
        checked(library)
    })
}

// Joining messages depends only on the text language. Check selected mod
// scripts as well as diffs, including new scripts with no matching table.
fn check_scripts(index: &Index) -> Result<()> {
    let tables = MessageTables::default();
    let supplied = index.files.iter().filter_map(|(path, file)| {
        (script_input(path)
            && public(path)
            && (file.layer.is_some_and(|layer| layer != 0)
                || index.edits.contains_key(path.as_ref())))
        .then_some(path.as_ref())
    });
    for path in supplied {
        if path.ends_with(".messages") {
            index
                .open_selected(&tables, path, JSON_LIMIT)
                .with_context(|| format!("check message table {path}"))?;
            continue;
        }
        for language in &index.languages {
            let script = index
                .read_script(&tables, path, &language.id, JSON_LIMIT)
                .with_context(|| format!("check script {path} in {}", language.id))?;
            if script.messages.is_none() {
                break;
            }
        }
    }
    Ok(())
}
