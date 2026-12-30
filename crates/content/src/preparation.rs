//! Dependency discovery from editable runtime documents. These are semantic
//! entry points, not a persisted list of files, hashes or importer publications.
use crate::{
    diagnostics::Diagnostics,
    font::{BitmapFont, DialogueArt},
    library::Snapshot,
    menu::MenuArt,
};
use anyhow::{Context, Result, ensure};
use std::collections::BTreeMap;

pub const JSON_LIMIT: usize = 64 * 1024 * 1024;
pub const ASSET_LIMIT: usize = 129 * 1024 * 1024;

/// Page inputs which still contain media/source bytes. Typed gameplay metadata
/// is already admitted once in the Library namespace and needs no aggregate file.
pub const GAMEPLAY_ROOTS: &[&str] = &[
    crate::menu_data::MONSTER_BOOK_PATH,
    crate::menu_data::MANUAL_PATH,
    crate::menu_data::FIGURINES_PATH,
    crate::menu_data::SYNOPSIS_PATH,
    crate::menu_data::CUSTOMIZE_PATH,
    crate::menu_data::RENAME_PATH,
];

pub fn scripts(
    snapshot: &mut Snapshot,
    cancelled: &impl Fn() -> bool,
) -> Result<BTreeMap<String, String>> {
    let paths = snapshot.files_under("scripts")?;
    let mut sources = BTreeMap::new();
    for path in paths.into_iter().filter(|path| path.ends_with(".sym")) {
        ensure!(!cancelled(), "script preparation cancelled");
        let bytes = snapshot.read(&path, JSON_LIMIT)?;
        let source = std::str::from_utf8(&bytes)
            .with_context(|| format!("script source is not UTF-8: {path}"))?;
        let module = path
            .strip_prefix("scripts/")
            .unwrap()
            .strip_suffix(".sym")
            .unwrap();
        sources.insert(module.replace('/', "::"), source.to_owned());
    }
    Ok(sources)
}

/// Required cheap records for the same session/save admission; no media preloads.
pub fn records(snapshot: &mut Snapshot, cancelled: &impl Fn() -> bool) -> Result<()> {
    for &path in GAMEPLAY_ROOTS {
        ensure!(!cancelled(), "gameplay preparation cancelled");
        snapshot.read(path, JSON_LIMIT)?;
    }
    Ok(())
}

pub fn gameplay(
    snapshot: &mut Snapshot,
    diagnostics: &Diagnostics,
    cancelled: &impl Fn() -> bool,
) -> Result<BTreeMap<String, String>> {
    records(snapshot, cancelled)?;
    catalogue_models(snapshot, diagnostics, cancelled)?;
    scripts(snapshot, cancelled)
}

pub fn catalogue_models(
    snapshot: &mut Snapshot,
    diagnostics: &Diagnostics,
    cancelled: &impl Fn() -> bool,
) -> Result<()> {
    menu_resources(snapshot, diagnostics, cancelled)?;
    ensure!(!cancelled(), "catalogue preparation cancelled");
    let result = crate::figurine::capture(snapshot, cancelled);
    ensure!(!cancelled(), "catalogue preparation cancelled");
    result?;
    Ok(())
}

pub fn menu_resources(
    snapshot: &mut Snapshot,
    _diagnostics: &Diagnostics,
    cancelled: &impl Fn() -> bool,
) -> Result<()> {
    snapshot.capture_catalogue::<crate::overworld::Landmark>(cancelled)?;
    ensure!(!cancelled(), "catalogue preparation cancelled");
    let result = crate::monster::capture(snapshot, cancelled);
    // Cancellation cannot become an optional page diagnostic.
    ensure!(!cancelled(), "catalogue preparation cancelled");
    result?;
    Ok(())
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
pub fn ui(
    snapshot: &mut Snapshot,
    diagnostics: &Diagnostics,
    cancelled: &impl Fn() -> bool,
) -> Result<()> {
    ensure!(!cancelled(), "UI preparation cancelled");
    crate::input_prompts::capture(snapshot)?;
    crate::menu_screen::capture_images(snapshot, diagnostics, cancelled)?;
    let dialogue = snapshot.document_arc::<DialogueArt>(DialogueArt::PATH)?;
    font(snapshot, &dialogue.font)?;
    dialogue.prepare_images(|path| {
        ensure!(!cancelled(), "UI preparation cancelled");
        snapshot
            .read(path, ASSET_LIMIT)
            .with_context(|| format!("ui/dialogue.jsonc refers to {path}"))
    })?;
    let menu = snapshot.document_arc::<MenuArt>("ui/menu.jsonc")?;
    let icons: std::collections::BTreeSet<_> = snapshot
        .catalogue::<crate::items::Entry>()?
        .values()
        .flat_map(|item| {
            let icon = item.icon.as_ref().map(|icon| &icon.image);
            let portrait = item
                .properties
                .battle_form
                .as_ref()
                .and_then(|form| form.portrait.as_ref());
            icon.into_iter().chain(portrait.map(|image| &image.path))
        })
        .chain(
            snapshot
                .catalogue::<crate::cooking::Recipe>()?
                .values()
                .filter_map(|recipe| recipe.icon.as_ref().map(|icon| &icon.image)),
        )
        .cloned()
        .collect();
    for icon in icons {
        ensure!(!cancelled(), "UI preparation cancelled");
        diagnostics.attempt("item icon", snapshot.read(&icon, ASSET_LIMIT))?;
    }
    for texture in menu.textures.values() {
        ensure!(!cancelled(), "UI preparation cancelled");
        diagnostics.attempt(
            "menu texture",
            snapshot
                .read(&texture.path, ASSET_LIMIT)
                .with_context(|| format!("ui/menu.jsonc refers to {}", texture.path)),
        )?;
    }
    ensure!(!cancelled(), "UI preparation cancelled");
    Ok(())
}

/// Prepare shared gameplay and selected fields for CPU tools and behavior tests.
/// Presentation workers extend their own snapshots with audio and screen needs.
pub fn capture(
    library: &crate::library::Library,
    fields: &[crate::field::document::Key],
    cancelled: impl Fn() -> bool,
    diagnostics: Diagnostics,
) -> Result<crate::prepared::Files> {
    let mut snapshot = library.snapshot();
    gameplay(&mut snapshot, &diagnostics, &cancelled)?;
    crate::battle_rules::capture(&mut snapshot, &cancelled)?;
    for key in fields {
        crate::field::document::capture_scene(&mut snapshot, key, &cancelled)?;
    }
    crate::skit::document::capture(&mut snapshot, &cancelled)?;
    crate::prepared::Files::from_snapshot(snapshot, cancelled, diagnostics)
}
