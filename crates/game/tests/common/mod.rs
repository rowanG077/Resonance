//! Utilities shared by independent integration test binaries.
#![allow(dead_code)] // Each binary exercises a different subset of the fixtures.
use resonance_battle::{
    ActionId, ActionKey, ActionRequest, ActorId, Battle, BattleFrame, BattleInput,
};
use resonance_content::{
    library::Library,
    prepared::Files,
    resources::{Key, Resource},
    session::SessionData,
};
use resonance_events::{SavedProgress, party::Party};
use resonance_game::{
    Checkpoint,
    field::FieldCheckpoint,
    menu::{Menu, Page, Resources, script::Catalog},
};
use serde::de::DeserializeOwned;
use std::path::{Path, PathBuf};
use std::sync::Arc;

pub fn request(actor: ActorId, action: ActionKey, target: ActorId) -> BattleInput {
    ActionRequest {
        actor,
        action,
        target,
    }
    .into()
}

pub fn begin_action(
    battle: &mut Battle,
    actor: ActorId,
    action: ActionKey,
    target: ActorId,
) -> anyhow::Result<(ActionId, BattleFrame)> {
    use anyhow::Context;
    let frame = battle.step(request(actor, action, target))?;
    let handle = frame
        .actions
        .iter()
        .find(|(id, owner, _)| *owner == actor && battle.action_definition(*id) == Some(action))
        .with_context(|| format!("{action:?} did not start for {actor:?}"))?
        .0;
    Ok((handle, frame))
}

pub fn asset_root() -> PathBuf {
    std::env::var_os("RESONANCE_TEST_ASSETS")
        .map(PathBuf::from)
        .unwrap_or_else(|| {
            PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../local/steam-assets")
        })
}

pub fn library() -> Library {
    // Admit metadata once per test binary.
    static LIBRARY: std::sync::OnceLock<Library> = std::sync::OnceLock::new();
    LIBRARY
        .get_or_init(|| Library::open(&asset_root(), &[]).unwrap())
        .clone()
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

pub fn starting_gems(
    level: u8,
    skills: [resonance_content::ex_skills::Key; 2],
) -> [(u8, resonance_content::characters::Gem); 2] {
    let [first, second] = skills;
    [(1, first), (2, second)].map(|(slot, skill)| {
        (
            slot,
            resonance_content::characters::Gem {
                level,
                skill: Some(skill),
            },
        )
    })
}

pub fn menu_party(resources: &Resources, count: usize) -> anyhow::Result<Party> {
    let mut party = Party::new(&resources.session, Default::default())?;
    party.formation = party
        .members
        .iter()
        .take(count)
        .map(|m| m.character.clone())
        .collect();
    Ok(party)
}

pub fn opening_menu(resources: Arc<Resources>, page: Page, progress: SavedProgress) -> Menu {
    let checkpoint = Checkpoint::Field(FieldCheckpoint {
        allow_incomplete_scripts: false,
        new_game_plus: false,
        field: resources.session.initial.start_field.clone(),
        position: [0.; 3],
        heading: 0.,
        camera: None,
        played_ticks: 0,
        progress,
    });
    let mut menu = Menu::new(page, Some(checkpoint), true);
    menu.resources = Some(resources);
    menu.begin_opening();
    menu
}

/// Read current files through the admitted library namespace.
fn read(paths: &[&str]) -> Vec<Arc<[u8]>> {
    let library = library();
    let mut snapshot = library.snapshot();
    paths
        .iter()
        .map(|path| {
            snapshot
                .read(path, resonance_content::preparation::ASSET_LIMIT)
                .unwrap_or_else(|error| panic!("{path}: {error:#}"))
        })
        .collect()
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
    serde_json::from_slice(&read(&[path])[0]).unwrap_or_else(|error| panic!("{path}: {error}"))
}

pub fn field(id: u32) -> resonance_content::field::FieldAssets {
    let library = library();
    let key = library
        .native_key::<resonance_content::field::document::Definition>(id)
        .unwrap();
    resonance_content::field::document::capture_scene(&mut library.snapshot(), &key, || false)
        .unwrap()
        .1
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

pub fn technique(
    library: &Library,
    key: &resonance_content::arte::document::Key,
) -> anyhow::Result<resonance_battle::TechniqueId> {
    let catalogue = library.catalogue::<resonance_content::arte::document::Entry>()?;
    Ok(resonance_battle::TechniqueId(
        catalogue.resolve(key)?.try_into()?,
    ))
}

pub fn skits() -> resonance_content::skit::SkitCatalog {
    let library = library();
    resonance_content::skit::document::capture(&mut library.snapshot(), &|| false).unwrap()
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
    for (path, source) in resonance_script_content::menu_files() {
        let target = layer.path().join(path);
        std::fs::create_dir_all(target.parent().unwrap())?;
        std::fs::write(target, source)?;
    }
    Ok(layer)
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
    use anyhow::Context;
    let session = Arc::new(SessionData::load(&files)?);
    Ok(Arc::new(Resources {
        data: session
            .rules
            .clone()
            .context("missing session menu rules")?,
        session,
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
    *rig.current_mut() = resonance_events::camera::EntryCamera::following(1).camera;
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

/// Main bytecode terminates immediately before the fixture's idle event 42.
pub fn native_program(main: &[u16]) -> anyhow::Result<Arc<symphonia_script::Program>> {
    let event_pc = u16::try_from(main.len() + 1)?;
    let bytes = [10, 0, 0, 1, 0, 2, 0, 42, 0, event_pc]
        .into_iter()
        .chain(main.iter().copied())
        .chain([0x20ff, 0x20ff])
        .flat_map(u16::to_be_bytes)
        .collect::<Vec<_>>();
    Ok(Arc::new(symphonia_script::Program::decode(&bytes)?))
}

/// Enter the native merchant service and retain its real event continuation.
pub fn merchant_request(
    resources: &Arc<Resources>,
    selector: u16,
    party: Party,
) -> anyhow::Result<resonance_events::EventRuntime> {
    use resonance_events::{EventRuntime, GameWorld, ResourceLibrary};
    let program = native_program(&[
        0x0200, selector, 0, 0x3000, 0x4000, 0x2067, 0x3000, 0x0200, 511, 0, 0x3000, 0x4000, 0x2068,
    ])?;
    let mut world = GameWorld::default();
    world.party = Some(party);
    let mut memory = symphonia_script::vm::Memory::default();
    for address in [0x20, 0x24, 0x28] {
        memory.write(address, symphonia_script::Width::S32, 31)?;
    }
    EventRuntime::with_state(
        program,
        Arc::new(ResourceLibrary {
            library: resources.files.library().cloned(),
            session_data: Some(resources.session.clone()),
            menu_data: Some(resources.data.clone()),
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
