//! Shared game fixtures. Every target runs the same menu, scene and battle drivers.
#![allow(dead_code)] // Each binary exercises a different subset of the fixtures.
#[macro_use]
mod steps;
pub mod action;
pub mod battle;
pub mod field_menu;
pub mod scene;
pub mod tech;
use resonance_content::{
    library::Library,
    prepared::Files,
    resources::{Key, Resource},
    session::SessionData,
    skit::{SkitCatalog, document as skits},
};
use resonance_events::{EventRuntime, GameWorld, ResourceLibrary, party::Party};
use resonance_game::menu::{Menu, Page, Resources, script::Catalog};
use serde::de::DeserializeOwned;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use symphonia_script::{NativeCall, Program};

pub fn asset_root() -> PathBuf {
    std::env::var_os("RESONANCE_TEST_ASSETS")
        .map(PathBuf::from)
        .unwrap_or_else(|| {
            PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../local/steam-assets")
        })
}

/// All installed gameplay fixtures share this immutable index. Lazy reads,
/// diagnostics and layered edits still belong to the individual capture.
pub fn try_library() -> anyhow::Result<Library> {
    static LIBRARY: std::sync::OnceLock<anyhow::Result<Library>> = std::sync::OnceLock::new();
    LIBRARY
        .get_or_init(|| Library::open(&asset_root(), &[]))
        .as_ref()
        .cloned()
        .map_err(|error| anyhow::anyhow!("{error:#}"))
}

pub fn library() -> Library {
    try_library().unwrap()
}

pub fn mod_library(name: &str, root: &Path) -> anyhow::Result<Library> {
    use resonance_content::library::Mod;
    Library::open(
        &asset_root(),
        &[Mod {
            name: name.into(),
            root: root.into(),
        }],
    )
}

pub fn original<T: Resource>(id: u32) -> Key<T> {
    library().native_key::<T>(id).unwrap()
}

/// Load an unmodified new-game save against the edited rules.
pub fn existing_save(original: &SessionData, edited: &SessionData) -> anyhow::Result<Party> {
    let bytes = serde_json::to_vec(&Party::new(original, Default::default())?)?;
    let mut saved: Party = serde_json::from_slice(&bytes)?;
    saved.bind_rules(edited);
    saved.validate(edited)?;
    Ok(saved)
}

pub const STORY_OFFSET: u16 = 0x40;

pub fn story_memory(story: i32) -> anyhow::Result<symphonia_script::vm::Memory> {
    let mut memory = symphonia_script::vm::Memory::default();
    memory.write(STORY_OFFSET, symphonia_script::Width::S32, story)?;
    Ok(memory)
}

/// A fresh story checkpoint independent of the field or world entry being tested.
pub fn progress(party: Party, story: i32) -> anyhow::Result<resonance_events::PersistentState> {
    Ok(resonance_events::PersistentState {
        memory: story_memory(story)?,
        party: Some(party),
        ..Default::default()
    })
}

/// Publish a complete edited resource through the ordinary filesystem interface.
pub fn write_mod(root: &Path, path: &str, document: &impl serde::Serialize) -> anyhow::Result<()> {
    resonance_content::library::validate_path(path)?;
    let physical = root.join(path);
    std::fs::create_dir_all(physical.parent().unwrap())?;
    std::fs::write(physical, serde_json::to_vec_pretty(document)?)?;
    Ok(())
}

// Some integration targets use only captured current documents.
pub fn cooked<T: DeserializeOwned>(path: impl AsRef<Path>) -> T {
    let path = path.as_ref().to_str().unwrap();
    let library = library();
    let bytes = library
        .snapshot()
        .read(path, resonance_content::preparation::ASSET_LIMIT)
        .unwrap_or_else(|error| panic!("{path}: {error:#}"));
    serde_json::from_slice(&bytes).unwrap_or_else(|error| panic!("{path}: {error}"))
}

fn read_field(library: &Library, id: u32) -> anyhow::Result<resonance_content::field::FieldAssets> {
    let key = library.native_key::<resonance_content::field::document::Definition>(id)?;
    Ok(
        resonance_content::field::document::capture_scene(&mut library.snapshot(), &key, || false)?
            .1,
    )
}

pub fn field(id: u32) -> resonance_content::field::FieldAssets {
    read_field(&library(), id).unwrap()
}

pub fn required_root() -> anyhow::Result<PathBuf> {
    std::env::var_os("RESONANCE_TEST_ASSETS")
        .map(PathBuf::from)
        .ok_or_else(|| anyhow::anyhow!("set RESONANCE_TEST_ASSETS"))
}

pub fn required_field(id: u32) -> anyhow::Result<resonance_content::field::FieldAssets> {
    read_field(&Library::open(&required_root()?, &[])?, id)
}

pub fn captured(
    library: &Library,
    fields: &[resonance_content::field::document::Key],
) -> anyhow::Result<Files> {
    use resonance_content::{diagnostics::Diagnostics, preparation};
    preparation::capture(library, fields, || false, Diagnostics::new(true))
}

pub fn scene_files(field: &resonance_content::field::document::Key) -> Arc<Files> {
    captured(&library(), std::slice::from_ref(field))
        .unwrap()
        .into()
}

pub fn skits() -> resonance_content::skit::SkitCatalog {
    let library = library();
    resonance_content::skit::document::capture(&mut library.snapshot(), &|| false).unwrap()
}

pub fn capture_skit(
    key: &skits::Key,
) -> anyhow::Result<(Arc<SkitCatalog>, Arc<symphonia_script::Program>, Files)> {
    let mut snapshot = library().snapshot();
    let (selected, program) = skits::capture_scenario(&mut snapshot, key, &|| false)?;
    let files = Files::capture_snapshot(
        &snapshot,
        || false,
        resonance_content::diagnostics::Diagnostics::new(true),
    )?;
    Ok((Arc::new(selected), program, files))
}

pub fn gameplay(library: &Library, strict: bool) -> anyhow::Result<Files> {
    use resonance_content::{diagnostics::Diagnostics, preparation};
    let mut snapshot = library.snapshot();
    let diagnostics = Diagnostics::new(strict);
    preparation::gameplay(&mut snapshot, &diagnostics, &|| false)?;
    Files::from_snapshot(snapshot, || false, diagnostics)
}

/// A package that goes through the same manifest checks as a player-installed mod.
pub fn temporary_mod() -> anyhow::Result<tempfile::TempDir> {
    let layer = tempfile::tempdir()?;
    resonance_content::library::init_mod(layer.path())?;
    Ok(layer)
}

/// Publish menu files for synthetic fixtures without an installed game.
pub fn published_menus() -> anyhow::Result<tempfile::TempDir> {
    let layer = temporary_mod()?;
    publish_menus(layer.path())?;
    Ok(layer)
}

pub fn publish_menus(root: &Path) -> anyhow::Result<()> {
    for (path, source) in resonance_script_content::menu_files() {
        let target = root.join(path);
        std::fs::create_dir_all(target.parent().unwrap())?;
        std::fs::write(target, source)?;
    }
    Ok(())
}

/// Use the menu rules prepared by the session from these exact captured files.
pub fn menu_resources(files: Files) -> anyhow::Result<Arc<Resources>> {
    let scripts = Arc::new(Catalog::prepare(&files)?);
    menu_resources_with_catalog(files, scripts)
}

pub fn menu_resources_with_catalog(
    files: Files,
    scripts: Arc<Catalog>,
) -> anyhow::Result<Arc<Resources>> {
    Ok(Arc::new(Resources {
        session: Arc::new(SessionData::load(&files)?),
        files: Arc::new(files),
        scripts: Some(scripts),
    }))
}

pub fn menu() -> resonance_content::menu_data::MenuData {
    let files = gameplay(&library(), true).unwrap();
    resonance_content::menu_data::MenuData::load(&files).unwrap()
}

pub fn checkpoint_camera() -> resonance_events::camera::CameraSettings {
    let mut rig = resonance_events::camera::CameraRig::default();
    *rig.current_mut() = resonance_events::camera::FieldCamera::following(1);
    rig.settings(1).unwrap()
}

pub fn game_text() -> resonance_content::session::GameText {
    let files = gameplay(&library(), true).unwrap();
    resonance_content::session::GameText::load(&files).unwrap()
}

pub fn session() -> SessionData {
    let files = gameplay(&library(), true).unwrap();
    SessionData::load(&files).unwrap()
}

// All scene fixtures use the event suite’s native ABI and record layout.
#[path = "../../../resonance-events/tests/common/bytecode.rs"]
pub mod bytecode;
pub use bytecode::{decode as decode_program, native};

pub fn empty_program() -> Arc<Program> {
    decode_program(bytecode::scenario(&[0x20ff], &[])).unwrap()
}

/// Main bytecode terminates immediately before the fixture's idle event 42.
pub fn native_program(main: &[u16]) -> anyhow::Result<Arc<Program>> {
    u16::try_from(main.len() + 1)?;
    let mut body = main.to_vec();
    body.push(0x20ff);
    Ok(decode_program(bytecode::scenario(
        &body,
        &[(2, 42, &[0x20ff])],
    ))?)
}

/// The caller marks its first resumed tick with flag 511.
pub fn scripted_request(words: &mut Vec<u16>, command: NativeCall, args: &[i32]) {
    native(words, command, args);
    words.push(0x3000);
    native(words, NativeCall::SetEventBit, &[511]);
}

/// Enter the native merchant service and retain its real event continuation.
pub fn merchant_request(
    resources: &Arc<Resources>,
    selector: u16,
    party: Party,
) -> anyhow::Result<resonance_events::EventRuntime> {
    let mut code = Vec::new();
    scripted_request(&mut code, NativeCall::OpenMenu, &[selector.into()]);
    let mut world = GameWorld::default();
    world.party = Some(party);
    menu_events(resources, native_program(&code)?, world, [0x20, 0x24, 0x28])
}

/// A real event caller sees the exact rules and namespace of the menu it opened.
pub fn menu_events(
    resources: &Resources,
    program: Arc<Program>,
    world: GameWorld,
    addresses: impl IntoIterator<Item = u16>,
) -> anyhow::Result<EventRuntime> {
    let mut memory = symphonia_script::vm::Memory::default();
    for address in addresses {
        memory.write(address, symphonia_script::Width::S32, 31)?;
    }
    EventRuntime::with_state(
        program,
        Arc::new(ResourceLibrary {
            library: resources.files.library().cloned(),
            session_data: Some(resources.session.clone()),
            ..Default::default()
        }),
        world,
        memory,
    )
    .map_err(anyhow::Error::msg)
}

// Independent expectations for the order and labels of the stock commands.
pub const MAIN_ENTRIES: [(Page, &str); 10] = [
    (Page::Tech, "tech"),
    (Page::Unison, "unison"),
    (Page::Strategy, "strategy"),
    (Page::Status, "status"),
    (Page::Synopsis, "synopsis"),
    (Page::Items, "items"),
    (Page::ExSkills, "ex_skill"),
    (Page::Equip, "equip"),
    (Page::Cooking, "cooking"),
    (Page::System, "system"),
];

pub fn selected_main_page(menu: &Menu) -> Page {
    let index = menu.ui.get("menu::main_state::selected", 0) as usize;
    menu.main_entries()
        .nth(index)
        .and_then(|(page, _)| page)
        .expect("a stock Main command")
}
