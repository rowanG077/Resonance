use resonance_battle::{
    ActionId, ActionKey, ActionRequest, ActorId, Battle, BattleFrame, BattleInput,
};
use serde::de::DeserializeOwned;
use std::path::{Path, PathBuf};

#[allow(dead_code)]
pub fn request(actor: ActorId, action: ActionKey, target: ActorId) -> BattleInput {
    ActionRequest {
        actor,
        action,
        target,
    }
    .into()
}

#[allow(dead_code)]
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

#[allow(dead_code)]
pub fn library() -> resonance_content::library::Library {
    // Admit metadata once per test binary.
    static LIBRARY: std::sync::OnceLock<resonance_content::library::Library> =
        std::sync::OnceLock::new();
    LIBRARY
        .get_or_init(|| resonance_content::library::Library::open(&asset_root(), &[]).unwrap())
        .clone()
}

#[allow(dead_code)]
pub fn mod_library(name: &str, root: &Path) -> anyhow::Result<resonance_content::library::Library> {
    use resonance_content::library::{Library, Mod};
    Library::open(
        &asset_root(),
        &[Mod {
            name: name.into(),
            root: root.into(),
        }],
    )
}

#[allow(dead_code)]
pub fn original<T: resonance_content::resources::Resource>(
    id: u32,
) -> resonance_content::resources::Key<T> {
    library().native_key::<T>(id).unwrap()
}

/// Read current files through the admitted library namespace.
fn read(paths: &[&str]) -> Vec<std::sync::Arc<[u8]>> {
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
#[allow(dead_code)]
pub fn write_mod(root: &Path, path: &str, document: &impl serde::Serialize) -> anyhow::Result<()> {
    resonance_content::library::validate_path(path)?;
    let physical = root.join(path);
    std::fs::create_dir_all(physical.parent().unwrap())?;
    std::fs::write(physical, serde_json::to_vec_pretty(document)?)?;
    Ok(())
}

// Some integration targets use only captured current documents.
#[allow(dead_code)]
pub fn cooked<T: DeserializeOwned>(path: impl AsRef<Path>) -> T {
    let path = path.as_ref().to_str().unwrap();
    serde_json::from_slice(&read(&[path])[0]).unwrap_or_else(|error| panic!("{path}: {error}"))
}

#[allow(dead_code)]
pub fn field(id: u32) -> resonance_content::field::FieldAssets {
    let library = library();
    let key = library
        .native_key::<resonance_content::field::document::Definition>(id)
        .unwrap();
    resonance_content::field::document::capture_scene(&mut library.snapshot(), &key, || false)
        .unwrap()
        .1
}

#[allow(dead_code)]
pub fn scene_files(
    field: &resonance_content::field::document::Key,
) -> std::sync::Arc<resonance_content::prepared::Files> {
    resonance_content::preparation::capture(
        &library(),
        std::slice::from_ref(field),
        || false,
        resonance_content::diagnostics::Diagnostics::new(true),
    )
    .unwrap()
    .into()
}

#[allow(dead_code)]
pub fn skits() -> resonance_content::skit::SkitCatalog {
    let library = library();
    resonance_content::skit::document::capture(&mut library.snapshot(), &|| false).unwrap()
}

#[allow(dead_code)]
pub fn gameplay(
    library: &resonance_content::library::Library,
    strict: bool,
) -> anyhow::Result<resonance_content::prepared::Files> {
    use resonance_content::{diagnostics::Diagnostics, preparation, prepared::Files};
    let mut snapshot = library.snapshot();
    let diagnostics = Diagnostics::new(strict);
    preparation::gameplay(&mut snapshot, &diagnostics, &|| false)?;
    Files::from_snapshot(snapshot, || false, diagnostics)
}

/// A package that goes through the same manifest checks as a player-installed mod.
#[allow(dead_code)]
pub fn temporary_mod() -> anyhow::Result<tempfile::TempDir> {
    let layer = tempfile::tempdir()?;
    resonance_content::library::init_mod(layer.path())?;
    Ok(layer)
}

/// Publish menu files for synthetic fixtures without an installed game.
#[allow(dead_code)]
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
#[allow(dead_code)]
pub fn menu_resources(
    files: resonance_content::prepared::Files,
) -> anyhow::Result<std::sync::Arc<resonance_game::menu::Resources>> {
    let scripts = std::sync::Arc::new(resonance_game::menu::script::Catalog::prepare(&files)?);
    menu_resources_with_catalog(files, scripts)
}

#[allow(dead_code)]
pub fn menu_resources_with_catalog(
    files: resonance_content::prepared::Files,
    scripts: std::sync::Arc<resonance_game::menu::script::Catalog>,
) -> anyhow::Result<std::sync::Arc<resonance_game::menu::Resources>> {
    use anyhow::Context;
    use std::sync::Arc;
    let session = Arc::new(resonance_content::session::SessionData::load(&files)?);
    Ok(Arc::new(resonance_game::menu::Resources {
        data: session
            .rules
            .clone()
            .context("missing session menu rules")?,
        session,
        files: Arc::new(files),
        scripts: Some(scripts),
    }))
}

#[allow(dead_code)]
pub fn menu() -> resonance_content::menu_data::MenuData {
    let library = library();
    let files = gameplay(&library, true).unwrap();
    resonance_content::menu_data::MenuData::load(&files).unwrap()
}

#[allow(dead_code)]
pub fn checkpoint_camera() -> resonance_events::camera::CameraSettings {
    let mut rig = resonance_events::camera::CameraRig::default();
    *rig.current_mut() = resonance_events::camera::EntryCamera::following(1).camera;
    rig.settings(1).unwrap()
}

#[allow(dead_code)]
pub fn game_text() -> resonance_content::session::GameText {
    let library = library();
    let files = gameplay(&library, true).unwrap();
    resonance_content::session::GameText::load(&files).unwrap()
}

#[allow(dead_code)]
pub fn session() -> resonance_content::session::SessionData {
    let library = library();
    let files = gameplay(&library, true).unwrap();
    resonance_content::session::SessionData::load(&files).unwrap()
}

/// Main bytecode terminates immediately before the fixture's idle event 42.
pub fn native_program(main: &[u16]) -> anyhow::Result<std::sync::Arc<symphonia_script::Program>> {
    let event_pc = u16::try_from(main.len() + 1)?;
    let bytes = [10, 0, 0, 1, 0, 2, 0, 42, 0, event_pc]
        .into_iter()
        .chain(main.iter().copied())
        .chain([0x20ff, 0x20ff])
        .flat_map(u16::to_be_bytes)
        .collect::<Vec<_>>();
    Ok(std::sync::Arc::new(symphonia_script::Program::decode(
        &bytes,
    )?))
}

/// Enter the native merchant service and retain its real event continuation.
#[allow(dead_code)]
pub fn merchant_request(
    resources: &std::sync::Arc<resonance_game::menu::Resources>,
    selector: u16,
    party: resonance_events::party::Party,
) -> anyhow::Result<resonance_events::EventRuntime> {
    use resonance_events::{EventRuntime, GameWorld, ResourceLibrary};
    use std::sync::Arc;
    let program = native_program(&[
        0x0200, selector, 0, 0x3000, 0x4000, 0x2067, 0x3000, 0x0200, 511, 0, 0x3000, 0x4000, 0x2068,
    ])?;
    let mut world = GameWorld::default();
    world.party = Some(party);
    let mut memory = symphonia_script_vm::Memory::default();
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
#[allow(dead_code)]
pub const MAIN_ENTRIES: [(resonance_game::menu::Page, &str); 10] = [
    (resonance_game::menu::Page::Tech, "tech"),
    (resonance_game::menu::Page::Unison, "unison"),
    (resonance_game::menu::Page::Strategy, "strategy"),
    (resonance_game::menu::Page::Status, "status"),
    (resonance_game::menu::Page::Synopsis, "synopsis"),
    (resonance_game::menu::Page::Items, "items"),
    (resonance_game::menu::Page::ExSkills, "ex_skill"),
    (resonance_game::menu::Page::Equip, "equip"),
    (resonance_game::menu::Page::Cooking, "cooking"),
    (resonance_game::menu::Page::System, "system"),
];

#[allow(dead_code)]
pub fn selected_main_page(menu: &resonance_game::menu::Menu) -> resonance_game::menu::Page {
    let index = menu.ui.get("menu::main_state::selected", 0) as usize;
    menu.main_entries()
        .nth(index)
        .and_then(|(page, _)| page)
        .expect("a stock Main command")
}
