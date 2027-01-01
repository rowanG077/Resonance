//! Dependency discovery from editable runtime documents. These are semantic
//! entry points, not a persisted list of files, hashes or importer publications.
use crate::prelude::*;
use crate::prepared::ScriptSources;
use crate::{
    font::{BitmapFont, DialogueArt},
    menu::MenuArt,
};

pub const JSON_LIMIT: usize = 64 * 1024 * 1024;
pub const ASSET_LIMIT: usize = 129 * 1024 * 1024;

/// Capture source bytes before consulting the namespace's syntax cache.
pub(crate) fn capture_scripts(snapshot: &mut Snapshot, directory: &str) -> Result<()> {
    for path in snapshot.library().clone().files_under(directory)? {
        if path.ends_with(".sym") {
            snapshot.read(path, JSON_LIMIT)?;
        }
    }
    Ok(())
}

pub fn scripts(snapshot: &mut Snapshot) -> Result<ScriptSources> {
    snapshot.check()?;
    if let Some(sources) = &snapshot.scripts {
        return Ok(sources.clone());
    }
    capture_scripts(snapshot, "scripts")?;
    let sources = snapshot.captured.script_sources(Some(snapshot.library()))?;
    snapshot.scripts = Some(sources.clone());
    Ok(sources)
}

pub fn gameplay(snapshot: &mut Snapshot) -> Result<()> {
    snapshot.check()?;
    snapshot.library().check_menu()?;
    scripts(snapshot).map(drop)
}

pub fn font(snapshot: &mut Snapshot, path: &str) -> Result<BitmapFont> {
    let font = snapshot.capture_resource(&crate::font::Key::from_entry_path(path)?)?;
    snapshot
        .read(&font.texture, ASSET_LIMIT)
        .with_context(|| format!("font {path} refers to {}", font.texture))?;
    Ok(font)
}

/// Capture every declared UI image. Optional malformed menu groups retain the
/// existing diagnostic policy; cancellation is always fatal.
pub fn ui(snapshot: &mut Snapshot) -> Result<()> {
    snapshot.check()?;
    crate::input_prompts::capture(snapshot)?;
    crate::menu_screen::capture_images(snapshot)?;
    let dialogue = snapshot.document_arc::<DialogueArt>(DialogueArt::PATH)?;
    font(snapshot, &dialogue.font)?;
    dialogue.prepare_images(|path| {
        snapshot
            .read(path, ASSET_LIMIT)
            .with_context(|| format!("ui/dialogue.jsonc refers to {path}"))
    })?;
    let menu = snapshot.document_arc::<MenuArt>("ui/menu.jsonc")?;
    let library = snapshot.library().clone();
    let items = library.catalogue::<crate::items::Entry>()?.values();
    let recipes = library.catalogue::<crate::cooking::Recipe>()?.values();
    let icons: std::collections::BTreeSet<_> = items
        .flat_map(|item| {
            let portrait = item
                .properties
                .battle_form
                .as_ref()
                .and_then(|form| form.portrait.as_ref());
            [
                // Every shared icon's owner is already in this catalogue.
                match &item.icon {
                    Some(crate::items::ItemIcon::Image(icon)) => Some(&icon.image),
                    _ => None,
                },
                portrait.map(|image| &image.path),
            ]
        })
        .chain(recipes.map(|recipe| recipe.icon.as_ref().map(|icon| &icon.image)))
        .flatten()
        .collect();
    for icon in icons {
        snapshot.preload("item icon", |input| input.read(icon, ASSET_LIMIT))?;
    }
    for texture in menu.textures.values() {
        snapshot.preload("menu texture", |input| {
            input
                .read(&texture.path, ASSET_LIMIT)
                .with_context(|| format!("ui/menu.jsonc refers to {}", texture.path))
        })?;
    }
    snapshot.check()
}

/// Prepare shared gameplay and selected fields for CPU tools and behavior tests.
/// Presentation workers extend their own snapshots with audio and screen needs.
pub fn capture(
    library: &crate::library::Library,
    fields: &[crate::field::document::Key],
    cancelled: impl Fn() -> bool + Sync,
    diagnostics: Diagnostics,
) -> Result<crate::prepared::Files> {
    let mut snapshot = library.prepare(diagnostics, &cancelled);
    gameplay(&mut snapshot)?;
    crate::battle_rules::capture(&mut snapshot)?;
    for key in fields {
        crate::field::document::capture_scene(&mut snapshot, key)?;
    }
    crate::skit::document::capture(&mut snapshot)?;
    crate::prepared::Files::from_snapshot(snapshot)
}
