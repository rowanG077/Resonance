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
    let mut inputs = Inputs::paths(root, mods)?;
    let pairs = inputs.choices.checks(all_languages);
    let selections = std::iter::repeat_n(inputs, pairs.len());
    for (i, ((text, audio), selection)) in pairs.iter().zip(selections).enumerate() {
        let library = selection
            .select(Some((text, audio)))
            .with_context(|| format!("check text {text} and audio {audio}"))?;
        if i == 0 {
            check_scripts(&library.index)?;
        }
        library
            .check_media_references()
            .with_context(|| format!("check media for text {text} and audio {audio}"))?;
        checked(&library).with_context(|| format!("check text {text} and audio {audio}"))?;
    }
    Ok(())
}

// Joining messages depends only on the text language. Check selected mod
// scripts as well as diffs, including new scripts with no matching table.
fn check_scripts(index: &Index) -> Result<()> {
    let tables = MessageTables::default();
    let supplied = index.files.iter().filter_map(|(path, file)| {
        (script_input(path)
            && public(path)
            && (file.layer.is_some_and(|layer| layer != 0)
                || index.script_patches.contains_key(path)))
        .then_some(path.as_str())
    });
    for path in supplied {
        if path.ends_with(".messages") {
            index
                .open_selected(&index.layers, &tables, path, JSON_LIMIT)
                .with_context(|| format!("check message table {path}"))?;
            continue;
        }
        for language in &index.languages {
            let script = index
                .read_script(&index.layers, &tables, path, &language.id, JSON_LIMIT)
                .with_context(|| format!("check script {path} in {}", language.id))?;
            if script.messages.is_none() {
                break;
            }
        }
    }
    Ok(())
}
