//! Original assets remain local. This is behavior evidence, not image/audio acceptance.
use resonance_events::input::{Button, Buttons};
#[path = "common/action.rs"]
mod action;
mod common;
#[macro_use]
#[path = "common/steps.rs"]
mod steps;
#[path = "common/tech.rs"]
mod tech;
use action::{Action, Action::*};
use common::{cooked, scene_files};
use resonance_content::{
    field::FieldAssets,
    menu_data::MenuData,
    prepared::Files,
    session::SessionData,
    skit::{SkitCatalog, document as skits},
};
use resonance_events::{
    Actor, PersistentState,
    party::{Ailments, Party, Poison, StatBuff},
};
use resonance_game::field::{
    FieldCheckpoint, FieldEntry, FieldInput, FieldSession, PreparedProgram,
};
use resonance_game::menu::{
    Menu, Page, Resources,
    script::{Catalog, UiState},
};
use std::sync::{Arc, OnceLock};

fn session_data() -> Arc<SessionData> {
    Arc::new(SessionData::load(&menu_files()).unwrap())
}

#[track_caller]
fn menu_fixture(members: &[u32]) -> (Arc<SessionData>, MenuData, Party) {
    let data = session_data();
    let menus = common::menu();
    menus.validate().unwrap();
    let party = new_party(&data, members);
    (data, menus, party)
}

fn character(id: u32) -> resonance_content::characters::Key {
    common::original(id)
}
#[track_caller]
fn bindings<T: resonance_content::characters::CharacterBound>(
    data: &SessionData,
    owner: u32,
) -> &resonance_content::resources::NativeBindings<T> {
    character(owner)
        .bindings::<T>(data.namespace.as_ref().unwrap())
        .unwrap()
        .unwrap()
}

fn item(id: u32) -> resonance_content::items::Key {
    common::original(id)
}
fn arte(id: u32) -> resonance_content::arte::document::Key {
    common::original(id)
}
fn recipe(id: u32) -> resonance_content::cooking::Key {
    common::original(id)
}
fn ui_item(data: &MenuData, original: u32) -> u16 {
    data.item_ui_handle(&item(original)).unwrap()
}
fn ui_arte(data: &MenuData, original: u32) -> u16 {
    data.arte_ui_handle(&arte(original)).unwrap()
}
fn formation(ids: &[u32]) -> Vec<resonance_content::characters::Key> {
    ids.iter().copied().map(character).collect()
}
fn new_party(data: &SessionData, members: &[u32]) -> Party {
    let mut party = Party::new(data, Default::default()).unwrap();
    if !members.is_empty() {
        party.formation = formation(members);
    }
    party
}
fn fields(ids: &[u32]) -> resonance_content::field::document::Catalogue {
    common::library()
        .catalogue()
        .unwrap()
        .select(ids.iter().copied().map(common::original))
        .unwrap()
}
fn menu_files() -> Arc<Files> {
    scene_files(&common::original(340))
}

// All scenes in this fixture share the same admitted menu namespace.
fn menu_scripts(files: &Files) -> Arc<Catalog> {
    static SCRIPTS: OnceLock<Arc<Catalog>> = OnceLock::new();
    SCRIPTS
        .get_or_init(|| Arc::new(Catalog::prepare(files).unwrap()))
        .clone()
}

fn classroom(mut entry: FieldEntry) -> FieldSession {
    entry.menu_files = menu_files();
    let data = entry
        .data
        .get_or_insert_with(|| Arc::new(SessionData::load(&entry.menu_files).unwrap()))
        .clone();
    if entry.persistent.party.is_none() {
        entry.persistent.party = Some(Party::new(&data, Default::default()).unwrap());
    }
    entry.menu_data = Some(Arc::new(MenuData::load(&entry.menu_files).unwrap()));
    entry.text = Arc::new(resonance_content::session::GameText::load(&entry.menu_files).unwrap());
    let assets: FieldAssets = entry.menu_files.field(&common::original(340)).unwrap();
    entry.attachments =
        resonance_game::field::attachments::prepare(&assets, &*entry.menu_files).unwrap();
    enter_scene(&assets, entry)
}

fn enter_scene(assets: &FieldAssets, mut entry: FieldEntry) -> FieldSession {
    let files = &entry.menu_files;
    entry.menu_scripts = Some(menu_scripts(files));
    let script = resonance_content::scenario::program(files, &assets.script).unwrap();
    FieldSession::enter_prepared(&PreparedProgram::new((*script).clone()), assets, entry).unwrap()
}

const STORY_OFFSET: u16 = 0x40;

fn story_memory(story: i32) -> symphonia_script::vm::Memory {
    let mut memory = symphonia_script::vm::Memory::default();
    memory
        .write(STORY_OFFSET, symphonia_script::Width::S32, story)
        .unwrap();
    memory
}

/// Callers choose when initialization has reached their checkpoint.
fn classroom_entry(data: &Arc<SessionData>, party: Party, story: i32) -> FieldEntry {
    FieldEntry {
        data: Some(data.clone()),
        persistent: PersistentState {
            memory: story_memory(story),
            party: Some(party),
            ..Default::default()
        },
        position: [-52., -619., 0.],
        ..Default::default()
    }
}

fn playable_classroom(data: &Arc<SessionData>, party: Party, story: i32) -> FieldSession {
    let mut session = classroom(classroom_entry(data, party, story));
    advance_to(&mut session, FieldSession::player_has_control, |_, _| false);
    session
}

#[track_caller]
fn reload_classroom(data: &Arc<SessionData>, saved: FieldCheckpoint) -> FieldSession {
    let assets = common::field(340);
    classroom(saved.entry(&assets, data.clone(), fields(&[340])).unwrap())
}

#[track_caller]
fn reload_after_menu(session: &FieldSession, data: &Arc<SessionData>) -> (FieldCheckpoint, Party) {
    assert!(session.player_has_control());
    let saved: FieldCheckpoint = roundtrip(&session.checkpoint().unwrap());
    let mut restored = reload_classroom(data, saved.clone());
    let party = restored.events.world.party.take().unwrap();
    party.validate(data).unwrap();
    (saved, party)
}

fn native_calls<const N: usize>(
    calls: impl IntoIterator<Item = (symphonia_script::NativeCall, [i32; N])>,
) -> Arc<symphonia_script::Program> {
    let mut code = Vec::new();
    for (call, arguments) in calls {
        for value in arguments {
            code.extend([0x0200, value as u16, (value >> 16) as u16, 0x3000, 0x4000]);
        }
        code.push(0x2000 | u16::from(call as u8));
    }
    common::native_program(&code).unwrap()
}

fn roundtrip<T: serde::Serialize + serde::de::DeserializeOwned>(value: &T) -> T {
    serde_json::from_slice(&serde_json::to_vec(value).unwrap()).unwrap()
}

#[track_caller]
fn snapshot(value: impl serde::Serialize) -> serde_json::Value {
    serde_json::to_value(value).unwrap()
}

#[track_caller]
fn assert_saved_eq(a: &impl serde::Serialize, b: &impl serde::Serialize) {
    assert_eq!(snapshot(a), snapshot(b));
}

fn readable(page: &resonance_game::dialogue::DialoguePlayer) -> bool {
    !page.closed && !page.persistent && page.fully_revealed()
}

fn checkpoint_menu(page: Page, checkpoint: FieldCheckpoint, session: Arc<SessionData>) -> Menu {
    let mut menu = Menu::new(
        page,
        Some(resonance_game::Checkpoint::Field(checkpoint)),
        false,
    );
    let files = menu_files();
    menu.resources = Some(Arc::new(Resources {
        data: session.rules.clone().unwrap(),
        session,
        scripts: Some(menu_scripts(&files)),
        files,
    }));
    menu
}

// All field-menu paths go through the ordinary input edge, release and transition.
trait FieldControls {
    fn actor(&self, id: i32) -> &Actor;
    fn place(&mut self, id: i32, position: [f32; 3]);
    fn hold(&mut self, key: Action, updates: usize);
    fn play(&mut self, keys: impl IntoIterator<Item = Action>) -> &Self;
    fn menu(&self) -> &Menu;
    fn party(&self) -> &Party;
    fn party_mut(&mut self) -> &mut Party;
    fn tap(&mut self, key: Action);
    fn value(&self, panel: &str, field: &str) -> i32;
}

impl FieldControls for FieldSession {
    #[track_caller]
    fn actor(&self, id: i32) -> &Actor {
        &self.events.world.actors[&id]
    }
    #[track_caller]
    fn place(&mut self, id: i32, position: [f32; 3]) {
        let actor = self.events.world.actors.get_mut(&id).unwrap();
        actor.position = position;
        actor.face(180.);
    }
    #[track_caller]
    fn hold(&mut self, key: Action, updates: usize) {
        for _ in 0..updates {
            self.step(key.input()).unwrap();
        }
    }

    #[track_caller]
    fn play(&mut self, keys: impl IntoIterator<Item = Action>) -> &Self {
        for key in keys {
            self.tap(key);
        }
        self
    }

    #[track_caller]
    fn menu(&self) -> &Menu {
        self.menu.as_ref().expect("expected an open menu")
    }

    #[track_caller]
    fn party(&self) -> &Party {
        self.events.world.party.as_ref().unwrap()
    }

    #[track_caller]
    fn party_mut(&mut self) -> &mut Party {
        self.events.world.party.as_mut().unwrap()
    }

    #[track_caller]
    fn tap(&mut self, key: Action) {
        self.step(key.input()).unwrap();
        self.step(Default::default()).unwrap();
        settle_menu_motion(self);
    }

    fn value(&self, panel: &str, field: &str) -> i32 {
        self.menu()
            .ui
            .get(&format!("menu::{panel}_state::{field}"), -1)
    }
}

fn checkpoint_party_mut(menu: &mut Menu) -> &mut Party {
    &mut menu.checkpoint.as_mut().unwrap().progress_mut().party
}

#[track_caller]
fn book_value(menu: &Menu, field: &str) -> i32 {
    let module = match menu.page() {
        Page::Manual => "manual_state",
        Page::Collection => "collection_state",
        page => panic!("unexpected book {page:?}"),
    };
    menu.script_frame()
        .unwrap()
        .instance_value(&format!("menu::{module}::view.{field}"))
        .unwrap()
}

fn list_position(ui: &UiState, page: &str) -> (i32, i32) {
    let list = match page {
        "figurines" => "menu::book_state::view.",
        "synopsis" => "menu::synopsis_state::view.",
        _ => panic!("unexpected list {page}"),
    };
    (
        ui.value(&format!("{list}row")).unwrap(),
        ui.value(&format!("{list}first")).unwrap(),
    )
}

// Preview models keep animating independently of the page transition.
fn press_preview(menu: &mut Menu, action: Action) -> Option<i16> {
    action::press_for(menu, action, 32)
}

fn press_menu(menu: &mut Menu, action: Action) -> Option<i16> {
    let cue = menu.step(action.input());
    for _ in 0..40 {
        menu.step(Default::default());
        if menu.closed || menu.settled() {
            assert!(
                !menu.closed || menu.notice.is_none(),
                "unexpected menu error {:?}",
                menu.notice
            );
            return cue;
        }
    }
    panic!("menu transition did not finish");
}

fn settle_menu_motion(session: &mut FieldSession) {
    for _ in 0..40 {
        if session.menu.as_ref().is_none_or(Menu::settled) {
            return;
        }
        let tick = session.events.tick();
        assert!(session.checkpoint().is_err());
        session.step(Default::default()).unwrap();
        assert_eq!(
            session.events.tick(),
            tick,
            "menu motion must pause the field"
        );
    }
    panic!("menu transition did not finish");
}

#[test]
#[ignore = "requires locally cooked school grounds and menus; no devices"]
fn party_order_and_field_leader_survive_menu_close_and_field_restart() {
    let data = session_data();
    let menus: Arc<MenuData> = Arc::new(common::menu());
    let assets = common::field(332);
    let enter = |mut entry: FieldEntry| {
        entry.menu_data = Some(menus.clone());
        entry.menu_files = scene_files(&assets.key);
        enter_scene(&assets, entry)
    };
    let party = new_party(&data, &[1, 2, 3]);
    let available_fields = fields(&[330, 332, 340]);
    let mut field = enter(FieldEntry {
        data: Some(data.clone()),
        persistent: PersistentState {
            memory: story_memory(2500),
            party: Some(party),
            event_flags: [520].into(), // The memory-circle tutorial has been read.
            ..Default::default()
        },
        position: [1968., 1005., 0.],
        heading: 276.,
        available_fields,
        ..Default::default()
    });
    advance_to(&mut field, |f| f.checkpoint().is_ok(), |_, _| false);

    run_steps!(|key| field.tap(key);
        [OpenMenu, Down, Down, Down, Accept] field.menu().page() => Page::Party;
        [] field.party().field_leader => Some(character(2));
        [] field.events.world.controlled_actor => 1, "the field stays frozen until menu close";
        [OpenMenu, Up, Accept, OpenMenu, Down, Cancel] field.party().formation => formation(&[2, 1, 3]);
        [] field.party().field_leader => Some(character(2));
        [] field.value("main", "swap") => -1;
        [Down, Accept, Cancel, Cancel] field.menu.is_none();
        [] field.events.world.controlled_actor => 3;
        [] !field.actor(1).visible;
        [] field.actor(3).character => Some(character(3));
    );
    let costume = &field.party().member(&character(3)).unwrap().costume;
    assert_eq!(
        field.actor(3).model_resource(),
        Some(field.events.resources().costume_model(costume).unwrap())
    );
    let checkpoint = field.checkpoint().unwrap();
    assert_eq!(checkpoint.position, [1968., 1005., 0.]);
    assert_eq!(checkpoint.heading, 276.);
    let checkpoint: FieldCheckpoint = roundtrip(&checkpoint);
    let restore = |saved: FieldCheckpoint| {
        let entry = saved
            .entry(&assets, data.clone(), fields(&[330, 332, 340]))
            .unwrap();
        let mut restored = enter(entry);
        advance_to(&mut restored, |f| f.checkpoint().is_ok(), |_, _| false);
        restored
    };
    let camera_actor = |field: &FieldSession| {
        let camera = field.events.world.field_camera.as_ref().unwrap();
        camera.current().actor
    };
    let restored = restore(checkpoint.clone());
    assert_eq!(restored.events.world.controlled_actor, 3);
    let restored_save = restored.checkpoint().unwrap();
    let party = &restored_save.progress.party;
    assert_eq!(party.formation, formation(&[2, 1, 3]));
    assert_eq!(party.field_leader, Some(character(3)));
    assert_eq!(camera_actor(&restored), 3);

    // Loading an incapacitated leader selects the first mobile member, even
    // when manual selection is locked. Revival does not undo that selection.
    let mut knocked_out_save = restored_save;
    let party = &mut knocked_out_save.progress.party;
    party.leader_locked = true;
    party.members[2].hp = 0;
    party.members[1].ailments.petrified = true;
    let mut restored = restore(knocked_out_save);
    restored.step(Default::default()).unwrap();
    assert_eq!(restored.events.world.controlled_actor, 1);
    let saved = restored.checkpoint().unwrap();
    assert_eq!(saved.progress.party.field_leader, Some(character(1)));
    assert_eq!(saved.position, checkpoint.position);
    assert_eq!(saved.heading, checkpoint.heading);
    assert_eq!(camera_actor(&restored), 1);
    let party = restored.party_mut();
    party.members[2].hp = 1;
    restored.step(Default::default()).unwrap();
    assert_eq!(restored.events.world.controlled_actor, 1);
    // If nobody can lead, keep the current actor rather than inventing one.
    let party = restored.party_mut();
    for member in &mut party.members {
        member.ailments.petrified = true;
    }
    restored.step(Default::default()).unwrap();
    assert_eq!(restored.events.world.controlled_actor, 1);

    // Reserve members scroll independently of the battle's four active slots.
    let mut menu = checkpoint_menu(Page::Party, checkpoint, data.clone());
    let party = checkpoint_party_mut(&mut menu);
    party.formation = (1..=8).map(character).collect();
    party.validate(&data).unwrap();
    let press = |menu: &mut Menu, action: Action| {
        let cue = menu.step(action.input());
        menu.step(Default::default());
        cue
    };
    run_steps!(|key| press(&mut menu, key);
        [Next => Some(0x26)] menu.character => 4;
        [] menu.ui.get("menu::main_state::first", -1) => 4;
        [Down, Down, Down, Down] menu.character => 7;
        [OpenMenu, Previous, OpenMenu];
    );
    let party = checkpoint_party_mut(&mut menu);
    assert_eq!(party.formation, formation(&[1, 2, 3, 8, 5, 6, 7, 4]));
    assert_eq!(party.field_leader, Some(character(3)));
    party.leader_locked = true;
    assert_eq!(press(&mut menu, Accept), Some(4));
    let party = checkpoint_party_mut(&mut menu);
    party.leader_locked = false;
    for (hp, petrified) in [(0, false), (1, true)] {
        let member = &mut checkpoint_party_mut(&mut menu).members[7];
        member.hp = hp;
        member.ailments.petrified = petrified;
        assert_eq!(press(&mut menu, Accept), Some(4));
        let party = menu.party();
        assert_eq!(party.field_leader, Some(character(3)));
    }
}

#[test]
#[ignore = "requires locally imported Steam menus/classroom; no devices"]
fn customization_drafts_commit_and_confirm_destructive_changes() {
    use resonance_content::{
        arte::elemental,
        input::{ArteBinding, InputChord},
        menu_data::{self, CUSTOMIZE_PATH},
    };
    fn forget_prompt(menu: &Menu) -> (i32, i32) {
        (
            menu.ui.get("menu::customize_state::panel", 0),
            menu.ui.get("menu::customize_state::yes", 0),
        )
    }
    let data = session_data();
    let options = cooked::<resonance_content::options::Document>(CUSTOMIZE_PATH);
    let defaults = options.validated_defaults().unwrap();
    let mut party = new_party(&data, &[]);
    party.settings.preferences.message_speed = 5;
    let original = party.settings.preferences.clone();
    let mut session = classroom(classroom_entry(&data, party, 2000));
    advance_to(&mut session, |s| s.checkpoint().is_ok(), |_, _| false);

    run_steps!(|key| session.tap(key);
        [OpenMenu, Left, Accept, Down, Down, Accept] session.menu().page() => Page::Customize;
        [] session.menu().customize.draft => original;
        [] session.menu().customize_data().unwrap().defaults => defaults;
        [Right, Up, Accept] session.menu().customize.draft => original, "Cancel discards edits";
    );
    // Display preview and editor navigation have their own integration tests.
    session.play([Down, Right, Down, Right]);
    let row = |s: &FieldSession| s.menu().ui.get("menu::customize_state::row", -1) as usize;
    for target in [
        menu_data::FLEXIBLE_BATTLE_PARTY_OPTION,
        menu_data::COMBINED_BATTLES_OPTION,
        menu_data::LEARN_ELEMENTAL_ARTES_OPTION,
        menu_data::LEARN_BOTH_ARTE_PATHS_OPTION,
    ] {
        for _ in row(&session)..target {
            session.play([Down]);
        }
        assert_eq!(row(&session), target);
        session.play([Left]);
    }
    let expected = session.menu().customize.draft.clone();
    assert!(expected.flexible_battle_party && expected.combined_battles);
    assert!(expected.learn_elemental_artes && expected.learn_both_arte_paths);
    assert_eq!(expected.message_speed, 6);
    assert_eq!(expected.battle_rank, 1);
    run_steps!(|key|session.tap(key);
        [] session.party().settings.preferences => original, "edits remain a draft until B exits";
        [Cancel] session.menu().page() => Page::Main;
        [] session.party().settings.preferences => expected;
        [] session.party().settings.battle_controls => [1, 2, 2, 2];
    );
    let mut learned = session.party().clone();
    let menus = common::menu();
    let mut forgotten = Vec::new();
    let mut assist = None;
    for (index, member) in learned.members.iter_mut().enumerate() {
        let definition = &data.characters[&member.character];
        let mut shortcuts = member.active_shortcuts();
        for id in &definition.allowed_techniques {
            if menus.techniques[id].elemental {
                member.techniques.insert(id.clone());
                member
                    .technique_uses
                    .insert(id.clone(), elemental::LEARNING_USES);
                shortcuts[0] = Some(id.clone());
                forgotten.push((index, id.clone(), elemental::LEARNING_USES));
            }
        }
        let opposite = if member.technique_balance <= 0 { 2 } else { 1 };
        if let Some(id) = definition
            .allowed_techniques
            .iter()
            .find(|id| menus.techniques[*id].route == opposite)
        {
            member.techniques.insert(id.clone());
            member.technique_uses.insert(id.clone(), 50);
            shortcuts[1] = Some(id.clone());
            forgotten.push((index, id.clone(), 50));
            assist.get_or_insert((member.character.clone(), id.clone()));
        }
        member.set_active_shortcuts(shortcuts);
        member.arte_bindings.push(ArteBinding {
            chord: InputChord::shortcut(4).unwrap(),
            caster: Some(character(1)),
            technique: arte(elemental::LIGHTNING_TIGER.into()),
        });
    }
    let (owner, opposite) = assist.unwrap();
    for member in &mut learned.members {
        member.arte_bindings.push(ArteBinding {
            chord: InputChord::shortcut(5).unwrap(),
            caster: Some(owner.clone()),
            technique: opposite.clone(),
        });
    }
    assert!(
        forgotten
            .iter()
            .any(|(i, _, _)| { !learned.formation.contains(&learned.members[*i].character) })
    );
    learned.validate(&data).unwrap();
    session.events.world.party = Some(learned.clone());
    let menu = session.menu.as_mut().unwrap();
    *checkpoint_party_mut(menu) = learned;
    // Restore defaults in the draft, then cancel that reset before committing.
    run_steps!(|key| session.tap(key);
        [Accept, Down, Down, Accept, Up, Right, Accept] session.menu().customize.draft => defaults;
        [Cancel] forget_prompt(session.menu()) => (-1, 0), "defaults also require confirmation";
        [] session.menu().customize.forget_confirmation_key() => Some("forget_artes");
        [Accept] session.menu().ui.get("menu::customize_state::panel", -2) => 0;
        [] session.menu().customize.draft.learn_elemental_artes;
        [] session.menu().customize.draft.learn_both_arte_paths;
    );
    let party = session.party();
    assert!(party.settings.preferences.learn_elemental_artes);
    for (index, id, _) in &forgotten {
        assert!(party.members[*index].techniques.contains(id));
    }
    assert!(
        party
            .members
            .iter()
            .all(|member| member.shortcut(4).is_some())
    );
    session.play([Left, Accept, Cancel, Accept, Down, Down, Accept]);
    for confirm in [false, true] {
        let draft = &mut session.menu.as_mut().unwrap().customize.draft;
        if confirm {
            assert!(draft.learn_elemental_artes && draft.learn_both_arte_paths);
        }
        draft.learn_elemental_artes = false;
        draft.learn_both_arte_paths = false;
        if confirm {
            assert_eq!(session.play([Cancel, Up, Accept]).menu().page(), Page::Main);
        } else {
            run_steps!(|key| session.tap(key);
                [Cancel] forget_prompt(session.menu()) => (-1,0);
                [Cancel];
            );
        }
    }
    let party = session.party();
    assert!(!party.settings.preferences.learn_elemental_artes);
    assert!(!party.settings.preferences.learn_both_arte_paths);
    for (index, id, uses) in &forgotten {
        let member = &party.members[*index];
        assert!(!member.techniques.contains(id));
        assert!(!member.active_shortcuts().contains(&Some(id.clone())));
        assert_eq!(member.technique_uses[id], *uses);
    }
    assert!(
        party
            .members
            .iter()
            .all(|member| member.assist_shortcuts() == [None, None])
    );
    session.step(Cancel.input()).unwrap();
    settle_menu_motion(&mut session);
    let checkpoint = session.checkpoint().unwrap();
    let restored: FieldCheckpoint = roundtrip(&checkpoint);
    assert_eq!(
        restored.progress.party.settings.preferences.battle_rank,
        expected.battle_rank
    );
    restored.progress.party.validate(&data).unwrap();
    let mut invalid = restored.progress.party;
    let bindings = &mut invalid.settings.preferences.keymap.bindings[0];
    bindings.push(bindings[0].clone());
    assert!(
        invalid.validate(&data).is_err(),
        "duplicate bindings must be rejected on load"
    );

    // Title preferences also affect existing saves when they are loaded later.
    let mut title = Menu::title_customize(expected, options).unwrap();
    title.install_scripts(menu_scripts(&menu_files())).unwrap();
    press_menu(&mut title, Idle);
    title.customize.draft.learn_both_arte_paths = false;
    run_steps!(|key| press_menu(&mut title, key);
        [Cancel] title.customize.forget_confirmation_key() => Some("forget_arte_paths");
        [Cancel] title.customize.draft.learn_both_arte_paths;
    );
    title.customize.draft.learn_elemental_artes = false;
    run_steps!(|key| press_menu(&mut title, key);
        [Cancel] forget_prompt(&title) => (-1, 0);
        [Cancel] title.customize.draft.learn_elemental_artes;
        [] !title.closed;
    );
    title.customize.draft.learn_elemental_artes = false;
    run_steps!(|key| press_menu(&mut title, key);
        [Cancel, Up, Accept] title.closed;
        [] !title.customize.draft.learn_elemental_artes;
        [] title.customize.draft.learn_both_arte_paths;
    );
}

#[test]
#[ignore = "requires locally cooked GQSEAF recipes; no devices"]
fn rested_luck_survives_save_and_improves_cooking_odds() {
    let data: SessionData = common::session();
    let menus = common::menu();
    let mut hungry = Party::new(&data, Default::default()).unwrap();
    let luck = |party: &Party| {
        party
            .members
            .iter()
            .map(|member| member.luck)
            .collect::<Vec<_>>()
    };
    let initial_luck = luck(&hungry);
    let mut random = resonance_events::GameplayRandom::new(41);
    hungry.heal(|| random.next_u32());
    let rested_luck = luck(&hungry);
    assert!(rested_luck.iter().all(|&value| value < 100));
    assert_ne!(rested_luck, initial_luck);

    let mut restored: Party = roundtrip(&hungry);
    restored.validate(&data).unwrap();
    assert_eq!(luck(&restored), rested_luck);
    restored.heal(|| random.next_u32());
    assert!(luck(&restored).iter().all(|&value| value < 100));
    assert_ne!(luck(&restored), rested_luck);

    hungry.formation = formation(&[1]);
    hungry.change_item(&data, &item(121), 3).unwrap();
    let chef = &mut hungry.members[0];
    chef.equipment = [Some(item(135)), Some(item(274)), None, None, None, None];
    chef.ex_skills = std::array::from_fn(|_| None);
    chef.compound_ex_skills.clear();
    chef.overlimit = 0;

    // Compare outcomes across the roll domain without coupling the test to
    // the chance formula or the number and order of random requests.
    let mut successes = [0; 2];
    for roll in 0..100 {
        let outcomes = [0, 99].map(|luck| {
            let mut party = hungry.clone();
            party.members[0].luck = luck;
            party.cook(&menus, || roll).unwrap().success
        });
        assert!(
            !outcomes[0] || outcomes[1],
            "higher luck reduced cooking odds"
        );
        for (total, success) in successes.iter_mut().zip(outcomes) {
            *total += usize::from(success);
        }
    }
    assert!(successes[1] > successes[0]);
}

#[test]
#[ignore = "requires locally cooked GQSEAF recipes; no devices"]
fn cooking_consumption_recovery_training_and_recipe_scripts() {
    use resonance_content::menu_data::MealEffect;
    use resonance_events::{EventRuntime, GameWorld, ResourceLibrary, party::CookingError};
    use symphonia_script::{NativeCall, Width};
    let (data, menus, mut party) = menu_fixture(&[1, 2, 3]);
    assert_eq!(
        party
            .cook(&menus, || panic!("rejected meal drew RNG"))
            .unwrap_err(),
        CookingError::MissingIngredients
    );
    party.change_item(&data, &item(121), 3).unwrap();
    for member in &mut party.members {
        member.hp = 1;
        member.luck = 0;
    }
    let hungry = party.clone();
    let mut draws = 0;
    let meal = party
        .cook(&menus, || {
            draws += 1;
            0
        })
        .unwrap();
    assert_eq!(draws, 3);
    assert!(meal.success);
    assert_eq!(meal.ingredients, [item(121)]);
    assert_eq!(meal.effects, [(MealEffect::HpRecovery, 7)].into());
    assert_eq!(party.items[&item(121)], 2);
    assert_eq!(party.members[0].cooking[&recipe(0)], 1);
    for id in &party.formation {
        let member = party.member(id).unwrap();
        assert_eq!(member.hp, 1 + member.maximum_vitals()[0] * 7 / 100);
    }
    let saved = snapshot(&party);
    assert_eq!(
        party
            .cook(&menus, || panic!("full party drew RNG"))
            .unwrap_err(),
        CookingError::Full
    );
    assert_eq!(snapshot(&party), saved);
    let loaded: Party = serde_json::from_value(saved).unwrap();
    loaded.validate(&data).unwrap();
    assert!(loaded.cooking.full);
    assert_eq!(loaded.members[0].cooking[&recipe(0)], 1);
    for (last_draw, expected) in [(0, None), (20, Some(1)), (99, Some(4))] {
        let mut failed = hungry.clone();
        let mut random = [99, 0, last_draw].into_iter();
        let meal = failed.cook(&menus, || random.next().unwrap()).unwrap();
        assert!(!meal.success);
        assert_eq!(meal.effects.get(&MealEffect::HpRecovery).copied(), expected);
        assert_eq!(failed.members[0].cooking[&recipe(0)], 2);
        assert_eq!(failed.items[&item(121)], 2);
    }
    let mut bonus = hungry.clone();
    bonus.members[2].ex_gems[0] = 2;
    bonus.members[2].ex_skills[0] = menus.cooking.bonus_skill.clone();
    for (formation_ids, recovery) in [(&[1, 2, 3][..], 12), (&[1, 2], 7)] {
        bonus.cooking.full = false;
        bonus.formation = formation(formation_ids);
        let meal = bonus.cook(&menus, || 0).unwrap();
        assert_eq!(
            meal.effects[&MealEffect::HpRecovery],
            recovery,
            "formation {formation_ids:?}"
        );
    }
    // Exercise every authored character/grade variant, including empty extras,
    // category alternatives, revival/cures and effects for the next battle.
    let mut stock = hungry.clone();
    stock.cooking.known = menus.cooking.recipes.keys().cloned().collect();
    for (id, entry) in &menus.items {
        if entry.category.inventory_tab() == Some(symphonia_constants::InventoryTab::Food) {
            stock.change_item(&data, id, 10).unwrap();
        }
    }
    for recipe in menus.cooking.recipes.keys() {
        for chef in 0..9 {
            for grade in 0..3 {
                for roll in [0, 99] {
                    let mut attempt = stock.clone();
                    attempt.cooking.recipe = Some(recipe.clone());
                    attempt.cooking.chef = character(chef as u32 + 1);
                    attempt.formation = vec![character(chef as u32 + 1)];
                    attempt.field_leader = Some(character(chef as u32 + 1));
                    attempt.members[chef]
                        .cooking
                        .insert(recipe.clone(), grade * 3);
                    let meal = attempt.cook(&menus, || roll).unwrap();
                    assert!(!meal.ingredients.is_empty());
                    assert!(attempt.cooking.full);
                    attempt.validate(&data).unwrap();
                }
            }
        }
    }
    use resonance_content::{
        cooking::{Key, Recipe},
        resources::NativeBindings,
    };
    let layer = tempfile::tempdir().unwrap();
    let extra = Key::new("cooking/recipes/sign-bit-fixture").unwrap();
    let base = common::library();
    let template = base.catalogue().unwrap().get(&recipe(0)).unwrap();
    common::write_mod(layer.path(), &extra.entry_path(), template).unwrap();
    let binding_path = "bindings/recipes.jsonc";
    let mut bindings: std::collections::BTreeMap<_, _> = base
        .document::<NativeBindings<Recipe>>(binding_path)
        .unwrap()
        .iter()
        .map(|(id, key)| (id, key.clone()))
        .collect();
    bindings.insert(31, extra.clone());
    common::write_mod(layer.path(), binding_path, &bindings).unwrap();
    let library = common::mod_library("sign-bit", layer.path()).unwrap();
    let files = common::gameplay(&library, true).unwrap();
    let data = Arc::new(SessionData::load(&files).unwrap());
    let program = native_calls([
        (NativeCall::ForgetRecipe, [0]),
        (NativeCall::LearnRecipe, [2]),
        (NativeCall::LearnRecipe, [31]),
        (NativeCall::HasRecipe, [31]),
    ]);
    let mut world = GameWorld::default();
    world.party = Some(hungry);
    let events = EventRuntime::with_state(
        program,
        Arc::new(ResourceLibrary {
            library: Some(library),
            session_data: Some(data.clone()),
            ..Default::default()
        }),
        world,
        Default::default(),
    )
    .unwrap();
    let party = events.world.party.as_ref().unwrap();
    assert_eq!(party.cooking.known, [recipe(2), extra].into());
    assert!(party.cooking.recipe.is_none());
    party.validate(&data).unwrap();
    assert_eq!(events.memory().read(0x20, Width::S32).unwrap(), i32::MIN);
}

#[test]
#[ignore = "requires locally cooked GQSEAF recipes/classroom; no devices"]
fn cooking_menu_commits_party_and_rng_and_preserves_them_in_saves() {
    let selection = |session: &FieldSession| {
        let menu = session.menu();
        let frame = menu.script_frame().unwrap();
        let chef = frame.value("menu::cooking_state::view.chef").unwrap() as usize;
        let recipe = frame.value("menu::cooking_state::view.recipe").unwrap();
        (
            menu.party().formation[chef].clone(),
            menu.cooking_recipes().get(recipe as usize).cloned(),
        )
    };
    let data = session_data();
    let mut party = new_party(&data, &[1, 2, 3]);
    party.change_item(&data, &item(121), 3).unwrap();
    let mut session = classroom(classroom_entry(&data, party, 2000));
    advance_to(&mut session, |s| s.checkpoint().is_ok(), |_, _| false);

    run_steps!(|key| session.tap(key);
        [OpenMenu, Right, Right, Right, Down, Accept, Accept, Right]
            selection(&session) => (character(2), Some(recipe(0)));
        [Up, Down] selection(&session) => (character(2), Some(recipe(0)));
        [Cancel] selection(&session) => (character(1), Some(recipe(0)));
        [Accept, Right, Accept] session.party().cooking.chef => character(2);
        [Down, Accept, Right, Accept] session.value("cooking", "view.popup") => 4, "unknown recipe";
        [Cancel] session.value("cooking", "view.focus") => 2, "recipe list";
        [Next] session.value("cooking", "view.first") => 14;
        [Previous, Up] session.value("cooking", "view.row") => 1;
    );
    let menu = session.play([Cancel]).menu();
    let mut expected = menu.checkpoint.as_ref().unwrap().progress().clone();
    let meal = expected
        .cook(&menu.resources.as_ref().unwrap().data)
        .unwrap();
    // Effects may advance while the menu is open. Committing a meal must not
    // restore the field generator captured when the menu opened.
    session.events.world.random();
    let field_random = session.events.world.random_state;
    let check_rng = |s: &FieldSession| {
        assert_eq!(s.events.world.random_state, field_random);
        assert_eq!(s.events.world.gameplay_random, expected.gameplay_random);
    };
    run_steps!(|key|session.tap(key);
        [Alternate] session.value("cooking", "view.popup") => 1, "meal";
    );
    check_rng(&session);
    assert_saved_eq(session.party(), &expected.party);
    let displayed = session.menu().drafts().cooked_meal.as_ref().unwrap();
    assert_saved_eq(displayed, &meal);
    run_steps!(|key|session.tap(key);
        [Accept, Alternate] session.value("cooking", "view.popup") => 2, "full";
    );
    check_rng(&session);
    run_steps!(|key|session.tap(key);
        [Accept,Cancel] session.menu().page() => Page::Main;
        [Accept] session.menu().page() => Page::Cooking;
        [] session.menu().ui.get("menu::cooking_state::choose_recipe",0) => 1;
        [Cancel];
    );
    session.step(Cancel.input()).unwrap();
    settle_menu_motion(&mut session);
    let saved = session.checkpoint().unwrap();
    let loaded: FieldCheckpoint = roundtrip(&saved);
    assert_eq!(loaded.progress.random_state, field_random);
    assert_eq!(loaded.progress.gameplay_random, expected.gameplay_random);
    assert_saved_eq(&loaded.progress.party, &expected.party);
    let (world, _) = loaded.progress.into_state(&data).unwrap().into_world();
    assert_eq!(world.gameplay_random, expected.gameplay_random);
}

#[test]
#[ignore = "requires locally cooked Steam synopsis/classroom; no devices"]
fn synopsis_script_records_variants_paging_and_saved_metadata() {
    let synopsis = |menu: &Menu, field: &str| {
        menu.ui
            .get(&format!("menu::synopsis_state::view.{field}"), -1)
    };
    use resonance_content::menu_data::SYNOPSIS_TEXT_ROWS;
    use resonance_events::{EventRuntime, GameWorld, ResourceLibrary};
    use symphonia_script::NativeCall;
    let data = session_data();
    let party = new_party(&data, &[1, 2, 3]);
    let level = party.members[0].level;
    // Use the actual native ABI, including overwriting and hiding an entry.
    let edits = (0..26).map(|id| (id, 1)).chain([(1, 0), (4, 2), (25, 3)]);
    let program =
        native_calls(edits.map(|(id, value)| (NativeCall::SetSynopsisRecord, [id, value, 7])));
    let memory = story_memory(2000);
    let mut world = GameWorld::default();
    world.party = Some(party);
    world.tick = 101;
    world.calendar_time = Some(1_700_000_000);
    // The script repeats this entry alongside newly unlocked lower IDs.
    world.event_records.insert(
        25,
        resonance_events::EventRecord {
            value: 1,
            extra: 7,
            tick: 90,
            level: None,
            recorded_at: None,
        },
    );
    let resources = ResourceLibrary {
        library: Some(common::library()),
        ..Default::default()
    };
    let mut events = EventRuntime::with_state(program, Arc::new(resources), world, memory).unwrap();
    let record = &events.world.event_records[&4];
    assert_eq!(events.world.event_records[&25].tick, 90);
    assert_eq!(events.world.event_records[&24].tick, 101);
    assert_eq!(
        (record.value, record.extra, record.level, record.recorded_at),
        (2, 7, Some(level), Some(1_700_000_000))
    );
    events
        .world
        .party
        .as_mut()
        .unwrap()
        .raise_level(&data, 0, level + 1, None, || 0)
        .unwrap();
    let progress = roundtrip::<resonance_events::SavedProgress>(&events.save_progress().unwrap());
    let mut session = classroom(FieldEntry {
        persistent: progress.into_state(&data).unwrap(),
        data: Some(data.clone()),
        position: [-52., -619., 0.],
        ..Default::default()
    });
    advance_to(&mut session, |s| s.checkpoint().is_ok(), |_, _| false);
    let tick = session.events.tick();
    let menu = session
        .play([OpenMenu, Right, Right, Right, Right, Accept])
        .menu();
    assert_eq!(menu.page(), Page::Synopsis);
    assert_eq!(menu.synopsis_records().len(), 25);
    assert!(!menu.synopsis_records().contains(&1));
    assert_eq!(
        menu.synopsis_entry_at(synopsis(menu, "row") as usize)
            .unwrap()
            .1
            .level,
        Some(level),
        "journal level followed the current party level"
    );
    session.step(Accept.input()).unwrap();
    session.step(Next.input()).unwrap();
    assert_eq!(synopsis(session.menu(), "line"), 0);
    assert_eq!(synopsis(session.menu(), "opacity"), 21);
    run_steps!(|key| session.tap(key);
        [Idle, Next] synopsis(session.menu(), "line") => 13;
        [Next] synopsis(session.menu(), "line") => 13;
        [Up, Previous] synopsis(session.menu(), "line") => 0;
        [Cancel, Next] list_position(&session.menu().ui, "synopsis") => (12, 12);
        [Next, Next] synopsis(session.menu(), "row") => 24;
    );
    let menu = session
        .play([Previous, Previous, Down, Down, Down, Accept])
        .menu();
    let row = synopsis(menu, "row") as usize;
    assert_eq!(menu.synopsis_records()[row], 4);
    let (entry, record) = menu.synopsis_entry_at(row).unwrap();
    assert_eq!(record.value, 2);
    assert_eq!(entry.lines(record.value), entry.updates[&2].as_slice());
    assert!((1..=SYNOPSIS_TEXT_ROWS).contains(&entry.lines(1).len()));
    assert!(entry.lines(record.value).len() > SYNOPSIS_TEXT_ROWS);
    run_steps!(|key| session.tap(key);
        [Next] synopsis(session.menu(),"line") as usize => SYNOPSIS_TEXT_ROWS;
        [] session.events.tick() => tick, "reading the journal advanced the field";
        [Cancel];
    );
    let before = list_position(&session.menu().ui, "synopsis");
    run_steps!(|key| session.tap(key);
        [Cancel,Accept] list_position(&session.menu().ui,"synopsis") => before;
        [Cancel,Cancel];
    );
    let saved = session.checkpoint().unwrap();
    let record = &saved.progress.event_records[&4];
    assert_eq!(
        (record.level, record.recorded_at, record.tick),
        (Some(level), Some(1_700_000_000), 101)
    );
    let restored = reload_classroom(&data, saved);
    assert_eq!(
        restored.events.world.event_records[&4].recorded_at,
        Some(1_700_000_000)
    );
}

#[test]
#[ignore = "requires locally cooked GQSEAF strategy/classroom; no devices"]
fn strategy_edit_pauses_the_field_and_survives_reload() {
    let data = session_data();
    let menus = common::menu();
    let mut party = new_party(&data, &[]);
    party.set_strategy(&menus.strategy, 0, 0, 1, None).unwrap();
    let mut session = playable_classroom(&data, party, 2000);
    let tick = session.events.world.tick;
    run_steps!(|key|session.tap(key);
        [OpenMenu, Right, Right, Accept, Accept, Accept, Down, Accept] session.menu().page() => Page::Strategy;
        [] session.party().members[0].strategy[0] => 2;
        [] session.events.world.tick => tick, "Strategy advanced the field";
        [Cancel,Cancel,Cancel];
    );
    let (_, party) = reload_after_menu(&session, &data);
    assert_eq!(party.members[0].strategy[0], 2);
}

#[test]
#[ignore = "requires locally cooked GQSEAF techniques/classroom; no devices"]
fn technique_actions_shortcuts_and_ai_settings_survive_reload() {
    use resonance_content::input::{ArteBinding, InputChord, PhysicalInput};
    use resonance_events::party::TechniqueShortcut;
    use tech::{Focus, TestTech};
    let (data, menus, mut party) = menu_fixture(&[1, 2, 3, 4]);
    let learn = |party: &mut Party, member: usize, techniques: &[u16]| {
        party.members[member]
            .techniques
            .extend(techniques.iter().map(|id| arte(u32::from(*id))));
    };
    learn(&mut party, 0, &[1, 2, 3]);
    learn(&mut party, 1, &[35]);
    learn(&mut party, 2, &[66]);
    party.members[0].technique_uses.insert(arte(2), 500);
    party.members[0].disabled_techniques.insert(arte(2));
    let shortcut = |owner: usize, technique: u16| {
        Some(TechniqueShortcut {
            character: character(owner as u32 + 1),
            technique: arte(technique.into()),
        })
    };
    party.assign_technique(0, 0, shortcut(0, 1)).unwrap();
    party.forget_technique(&menus, 0, &arte(2)).unwrap();
    // Existing custom bindings must survive a visit to the stock editor.
    let binding = ArteBinding {
        caster: None,
        technique: arte(1),
        chord: InputChord(vec![PhysicalInput::Key("F11".into())]),
    };
    party
        .assign_arte_binding(0, binding.technique.clone(), binding.chord.clone())
        .unwrap();
    learn(&mut party, 3, &[98, 101, 121]);
    party.members[3].base_stats[1] = 100;
    party.members[3].tp = 100;
    party.formation = formation(&[1, 2, 3]);
    party.validate(&data).unwrap();
    let mut session = playable_classroom(&data, party, 2000);
    let tick = session.events.world.tick;
    run_steps!(|key| session.tap(key);
        [OpenMenu, Accept, Accept] session.menu().page() => Page::Tech;
        [] session.menu().tech_focus() => Focus::Shortcuts;
        [] session.menu().tech_columns() => 1;
        [] session.menu().selected_technique() => shortcut(0, 1);
        [Accept] session.menu().tech_focus() => Focus::List;
        [Accept] session.menu().tech_focus() => Focus::Shortcuts, "unchanged assignment returns to slots";
        [] !session.menu().needs_physical_capture();
    );

    let select = |session: &mut FieldSession, character: usize, technique: u16| {
        let menu = session.menu();
        let row = menu
            .technique_list()
            .iter()
            .position(|&id| id == ui_arte(&menus, technique.into()))
            .unwrap();
        let current = menu.ui.get("menu::tech_state::row", 0) as usize;
        let direction = if row < current { Left } else { Right };
        for _ in 0..row.abs_diff(current) {
            session.play([direction]);
        }
        assert_eq!(
            session.menu().selected_technique(),
            shortcut(character, technique)
        );
    };
    session.play([Down, Accept]);
    select(&mut session, 0, 1);
    // Assist belongs to the owner, but uses another member's list.
    run_steps!(|key| session.tap(key);
        [Accept] session.party().members[0].shortcut(1) => shortcut(0, 1);
        [Down, Down, Down, Accept] session.menu().tech_focus() => Focus::AssistCharacter;
        [Right, Accept] session.menu().tech_focus() => Focus::AssistList;
        [] (session.menu().character, session.value("tech", "assist")) => (0, 1);
    );
    select(&mut session, 1, 35);
    run_steps!(|key| session.tap(key);
        [Accept] session.party().members[0].shortcut(4) => shortcut(1, 35);
        [Next] (session.menu().character, session.menu().tech_focus()) => (1, Focus::List);
        [] session.menu().tech_columns() => 2;
    );
    // Menu toggles AI use on the automatic character's two-column list.
    select(&mut session, 1, 35);
    run_steps!(|key| session.tap(key);
        [OpenMenu] session.party().members[1].disabled_techniques.contains(&arte(35));
        [Cancel] session.menu().tech_focus() => Focus::Character;
        [Up, Left] session.party().settings.battle_controls[1] => 1;
        [] session.events.world.tick => tick, "Tech menu advanced the field";
        [] session.menu().tech_focus() => Focus::Control;
        [Cancel] session.menu().page() => Page::Main;
        [Cancel];
    );
    settle_menu_motion(&mut session);
    let (_, party) = reload_after_menu(&session, &data);
    // Both stock directions and the physical chord can invoke the same arte.
    let owner = &party.members[0];
    assert!(owner.recorded_bindings().eq([&binding]));
    for slot in [0, 1] {
        assert_eq!(owner.shortcut(slot), shortcut(0, 1));
        assert!(owner.arte_bindings.contains(&ArteBinding {
            chord: InputChord::shortcut(slot).unwrap(),
            ..binding.clone()
        }));
    }
    assert!(party.members[1].disabled_techniques.contains(&arte(35)));
    assert_eq!(party.settings.battle_controls[1], 1);
    assert_eq!(party.members[0].technique_uses[&arte(2)], 500);

    assert!(!party.members[0].techniques.contains(&arte(2)));
    assert_eq!(owner.shortcut(4), shortcut(1, 35));
    assert!(owner.arte_bindings.contains(&ArteBinding {
        caster: Some(character(2)),
        technique: arte(35),
        chord: InputChord::shortcut(4).unwrap(),
    }));

    let mut checkpoint = session.checkpoint().unwrap();
    let party = &mut checkpoint.progress.party;
    party.formation.push(character(4));
    party.members[0].hp = 1;
    party.members[1].hp = 0;
    party.members[3].equipment[3] = None;
    party.members[3].tp = 56;
    let mut menu = checkpoint_menu(Page::Tech, checkpoint, data);
    menu.character = 3;
    menu.prime_page().unwrap();
    assert_eq!(menu.tech_focus(), Focus::List);
    // Confirm executes the highlighted arte for an automatic character.
    assert_eq!(menu.tech_columns(), 2);
    let healing = menu.selected_technique().unwrap();
    assert_eq!(menu.step(Accept.input()), Some(2));
    assert_eq!(menu.selected_technique(), Some(healing.clone()));
    let target = |m: &Menu| (m.tech_focus(), m.ui.get("menu::tech_state::target", -1));
    run_steps!(|key| press_menu(&mut menu, key);
        [] target(&menu) => (Focus::Target, 0);
        [Up => None, Accept => Some(104), Down, Accept => Some(4), Cancel]
            menu.selected_technique() => Some(healing);
    );
    let row = menu
        .technique_list()
        .iter()
        .position(|&id| menu.resources.as_ref().unwrap().data.arte_ui_key(id) == Some(&arte(121)))
        .unwrap();
    menu.ui.set_instance("menu::tech_state::row", row as i32);
    run_steps!(|key| press_menu(&mut menu, key);
        [Accept] target(&menu) => (Focus::Target, 1);
        [Accept => Some(132)] menu.tech_focus() => Focus::List;
        [] menu.party().members[1].hp > 0;
        [] menu.party().members[1].ailments.is_empty();
        [] menu.party().members[3].tp => 0;
        [Accept => Some(4)] menu.tech_focus() => Focus::List;
    );
}

#[test]
#[ignore = "requires locally cooked GQSEAF equipment/classroom; no devices"]
fn equipment_preview_optimization_and_menu_transfers_survive_reload() {
    use resonance_game::menu::equipment::equipment_items_for;
    let data = session_data();
    let menus = common::menu();
    let mut party = new_party(&data, &[1, 2, 3]);
    for id in [155, 156, 275, 454] {
        party.change_item(&data, &item(id), 1).unwrap();
    }
    let mut owners = party.clone();
    let mut tied = party.clone();
    for id in [283, 284] {
        tied.change_item(&data, &item(id), 1).unwrap();
    }
    tied.optimize_equipment(&data, &menus, 8, false).unwrap();
    assert_eq!(tied.members[8].equipment[1], Some(item(283)));
    for id in [236, 284, 327, 363] {
        owners.change_item(&data, &item(id), 1).unwrap();
        let kind = data.items[&item(id)].equipment_kind.unwrap();
        let slot = owners.members[8].preferred_equipment_slot(kind);
        assert!(
            !owners.equip_slot(&data, 5, slot, Some(&item(id))).unwrap(),
            "Zelos-only gear fitted Kratos"
        );
        assert!(owners.equip_slot(&data, 8, slot, Some(&item(id))).unwrap());
    }
    let mut full = party.clone();
    full.change_item(&data, &item(274), data.items[&item(274)].stack_limit.into())
        .unwrap();
    let full_before = snapshot(&full);
    assert!(full.optimize_equipment(&data, &menus, 0, false).is_err());
    assert_eq!(
        snapshot(&full),
        full_before,
        "a failed armor swap partially optimized the weapon"
    );
    let before = snapshot(&party);
    let preview = party.members[0]
        .with_equipment(0, Some(&item(155)))
        .stats(&menus);
    assert_eq!(preview.slash, party.members[0].base_stats[2] / 10 + 930);
    assert_eq!(snapshot(&party), before, "preview modified the party");
    run_steps!(|alternate| party.optimize_equipment(&data,&menus,0,alternate).unwrap();
        [false => true] party.members[0].equipment[0] => Some(item(155));
        [] party.members[0].equipment[1] => Some(item(275));
        [] party.items.get(&item(454)) => Some(&1), "optimization consumed an accessory";
        [true => true] party.members[0].equipment[0] => Some(item(156));
        [] party.items.get(&item(155)) => Some(&1);
        [true => false];
    );
    let mut session = playable_classroom(&data, party, 2000);
    let tick = session.events.world.tick;
    run_steps!(|key| session.tap(key);
        [OpenMenu, Down, Right, Right, Accept, Accept] session.menu().page() => Page::Equip;
        [Alternate] session.party().members[0].equipment[0] => Some(item(156)), "weapon could be removed";
        [Down, Alternate] session.party().members[0].equipment[1] => None;
        [Accept] session.value("equip", "focus") => 2, "equipment list";
    );
    let menu = session.menu();
    assert_eq!(
        equipment_items_for(
            menu.party(),
            &data,
            &menus,
            menu.member_index(),
            menu.ui.get("menu::equip_state::slot", -1) as usize,
            menu.ui.get("menu::equip_state::parameter", 0) != 0,
        ),
        [ui_item(&menus, 275), ui_item(&menus, 274)],
        "alphabetical list order"
    );
    run_steps!(|key| session.tap(key);
        [Next] session.value("equip", "row") => 0, "shoulders cannot page the equipment list";
        [Down, Accept] session.party().members[0].equipment[1] => Some(item(274));
        [] session.party().items.get(&item(275)) => Some(&1);
        [] session.events.world.tick => tick, "equipment menu advanced the field";
        [Cancel, Cancel, Cancel];
    );
    settle_menu_motion(&mut session);
    let (_, party) = reload_after_menu(&session, &data);
    assert_eq!(
        party.members[0].equipment[0..2],
        [Some(item(156)), Some(item(274))]
    );
    assert_eq!(party.items.get(&item(275)), Some(&1));
    assert_eq!(party.items.get(&item(155)), Some(&1));
}

#[test]
#[ignore = "requires locally cooked GQSEAF items/classroom; no devices"]
fn inventory_actions_preserve_party_state_and_menu_healing_survives_reload() {
    const LIST: i32 = 1;
    const TARGET: i32 = 2;
    const TRANSFORM: i32 = 3;
    const DISCARD_NO: i32 = 4;
    let listed_inventory = |menu: &Menu| {
        let transforming = menu.ui.get("menu::items_state::focus", LIST) == TRANSFORM
            && menu.ui.get("menu::items_state::target_closing", 0) == 0;
        menu.inventory_items(
            menu.ui.get("menu::items_state::category", 1) as usize,
            transforming,
        )
    };
    let collection = |menu: &Menu| menu.collection_items(book_value(menu, "category") as usize);
    let (data, menus, mut party) = menu_fixture(&[1, 2, 3, 4, 5]);
    for id in [1, 8, 10, 11, 22, 26, 27, 454] {
        party.change_item(&data, &item(id), 3).unwrap();
    }
    let use_item =
        |party: &mut Party, id, target| party.use_item(&data, &menus, &item(id), target).unwrap();
    let inventory = party.items.clone();
    assert_eq!(use_item(&mut party, 1, 0), None);
    assert_eq!(party.items, inventory, "a healthy target consumed a gel");
    let mut group = party.clone();
    // Healthy, one knockout, then two. A group item may only be spent once.
    use symphonia_constants::ServiceCue::Recovery;
    for (knocked_out, target, cue) in [
        (None, 0, None),
        (Some(1), 1, Some(Recovery)),
        (Some(0), 1, None),
    ] {
        if let Some(index) = knocked_out {
            group.members[index as usize].hp = 0;
        }
        assert_eq!(group.can_use_group_item(&menus, &item(8)), cue.is_some());
        assert_eq!(use_item(&mut group, 8, target), cue);
        if knocked_out.is_some() {
            assert_eq!(group.items[&item(8)], inventory[&item(8)] - 1);
        }
        if knocked_out == Some(1) {
            assert_eq!(group.members[1].hp, 0);
        }
    }
    party.members[1].hp = 0;
    party.members[1].tp = 0;
    assert_eq!(use_item(&mut party, 1, 1), None);
    assert!(use_item(&mut party, 11, 1).is_some());
    let revived = &party.members[1];
    let recovered =
        |i: usize, percent: u32| (u32::from(revived.base_stats[i]) * percent / 100) as u16;
    assert_eq!(
        (revived.hp, revived.tp),
        (recovered(0, 30), recovered(1, 15))
    );
    party.members[1].ailments = Ailments {
        poison: Poison::Both,
        paralysis: true,
        petrified: true,
        curse: true,
    };
    party.members[1].queued_buffs.insert(StatBuff::AccuracyUp);
    use_item(&mut party, 10, 1);
    assert!(party.members[1].ailments.is_empty());
    assert_eq!(party.members[1].queued_buffs, [StatBuff::AccuracyUp].into());
    let base = party.members[0].base_stats;
    use_item(&mut party, 26, 0);
    use_item(&mut party, 27, 0);
    assert_eq!(party.members[0].base_stats[0], base[0] + base[0] / 20);
    assert_eq!(party.members[0].base_stats[2], base[2] + 10);
    party.members[0].hp = 1;
    party.members[2].hp = 1;
    let tablets = party.items[&item(8)];
    use_item(&mut party, 8, 0);
    assert!(party.members[0].hp > 1 && party.members[2].hp > 1);
    assert_eq!(
        party.items[&item(8)],
        tablets - 1,
        "a party item was consumed once per target"
    );
    party
        .change_item(&data, &item(2), data.items[&item(2)].stack_limit.into())
        .unwrap();
    let before = party.items.clone();
    let transform = |party: &mut Party| {
        party
            .transform_item(&data, &menus, &item(22), &item(1))
            .unwrap()
    };
    assert!(!transform(&mut party));
    assert_eq!(
        party.items, before,
        "a full transformation target consumed ingredients"
    );
    party.change_item(&data, &item(2), -1).unwrap();
    assert!(transform(&mut party));
    assert_eq!(party.items[&item(1)], before[&item(1)] - 1);
    assert_eq!(party.items[&item(22)], before[&item(22)] - 1);
    assert_eq!(party.items[&item(2)], before[&item(2)]);
    party.equip_slot(&data, 0, 3, Some(&item(454))).unwrap();
    party.members[0].hp = party.members[0].maximum_vitals()[0];
    party.validate(&data).unwrap();
    party.unequip(&data, 0, 3).unwrap();
    assert_eq!(party.members[0].hp, party.members[0].base_stats[0]);
    party.members[0].hp = 1;
    party.members[4].hp = 1;
    party.items.retain(|id, _| *id == item(1));
    party.items.insert(item(1), 2);
    let mut session = playable_classroom(&data, party, 2000);
    let field_tick = session.events.world.tick;
    run_steps!(|key|session.tap(key);
        [OpenMenu, Down, Accept] session.menu().page() => Page::Items;
    );
    let before_discard = session.party().items.clone();
    run_steps!(|key| session.tap(key);
        [Alternate] session.value("items", "focus") => DISCARD_NO;
        [Accept] session.value("items", "focus") => LIST;
        [] session.party().items => before_discard, "confirming the default No must preserve the item";
        [Accept] session.value("items", "focus") => TARGET;
        [Cancel] session.value("items", "focus") => LIST;
        [] session.party().items => before_discard;
        [Accept] session.value("items", "focus") => TARGET;
        [Right] session.value("items", "target") => 4;
        [] session.menu().character => 0;
        [Accept];
    );
    let reserve_hp = 1 + (u32::from(session.party().members[4].base_stats[0]) * 30 / 100) as u16;
    run_steps!(|key| session.tap(key);
        [] session.party().members[4].hp => reserve_hp;
        [Down] session.value("items", "target") => 4;
        [Left] session.value("items", "target") => 0;
        [Down] session.value("items", "target") => 1;
        [Right] session.value("items", "target") => 1;
        [Up] session.value("items", "target") => 0;
        [Accept] session.value("items", "focus") => LIST;
    );
    let party = session.party();
    assert!(!party.items.contains_key(&item(1)));
    let restored_hp = 1 + (u32::from(party.members[0].base_stats[0]) * 30 / 100) as u16;
    assert_eq!(party.members[0].hp, restored_hp);
    assert_eq!(party.members[4].hp, reserve_hp);
    assert_eq!(session.events.world.tick, field_tick);
    for _ in 0..4 {
        if session.menu.is_some() {
            session.play([Cancel]);
        }
    }
    settle_menu_motion(&mut session);
    let (checkpoint, party) = reload_after_menu(&session, &data);
    assert_eq!(party.members[0].hp, restored_hp);
    assert_eq!(party.members[4].hp, reserve_hp);
    assert_eq!(
        party.items.get(&item(1)),
        None,
        "the last gel returned after loading"
    );
    let mut book = checkpoint_menu(Page::Items, checkpoint, data.clone());
    checkpoint_party_mut(&mut book)
        .change_item(&data, &item(121), 1)
        .unwrap();
    book.ui.set("menu::items_state::category", 7);
    run_steps!(|key| press_menu(&mut book, key);
        [Alternate, Up, Accept] book.ui.get("menu::items_state::notice", 0) != 0;
        [] book.party().items[&item(121)] => 1;
        [Cancel => Some(2)] !book.party().items.contains_key(&item(121));
    );
    book.ui.set("menu::items_state::category", 8);
    let party = checkpoint_party_mut(&mut book);
    party.change_item(&data, &item(70), 1).unwrap();
    party.found_items.extend(
        menus
            .items
            .iter()
            .filter(|(_, entry)| entry.inventory_category().is_some())
            .map(|(id, _)| id.clone()),
    );
    let figurine_book = menus
        .items
        .iter()
        .find(|(_, entry)| entry.view == Some(resonance_content::menu_data::ItemView::FigurineBook))
        .map(|(key, _)| menus.item_ui_handle(key).unwrap())
        .unwrap();
    assert!(!book.collection_items(7).0[..6].contains(&figurine_book));
    checkpoint_party_mut(&mut book)
        .figurines
        .insert(common::original(0));
    assert_eq!(book.collection_items(7).0[1], figurine_book);
    checkpoint_party_mut(&mut book).figurines.clear();
    let before = snapshot(&book.checkpoint);
    assert_eq!(press_menu(&mut book, Accept), Some(2));
    assert_eq!(book.page(), Page::Collection);
    for category in 0..8 {
        assert_eq!(book_value(&book, "category"), category);
        let (items, total) = collection(&book);
        assert_eq!(
            items.len(),
            total,
            "category completion must include discovered items no longer held"
        );
        assert!(!items.is_empty());
        press_menu(&mut book, Next);
    }
    press_menu(&mut book, Cancel);
    press_menu(&mut book, Cancel);
    assert_eq!(book.page(), Page::Items);
    assert_eq!(snapshot(&book.checkpoint), before);

    let mut rune = key_item_menu(70);
    rune.ui.set("menu::items_state::category", 1);
    let party = checkpoint_party_mut(&mut rune);
    party.items = [
        (item(1), 1),
        (item(2), data.items[&item(2)].stack_limit),
        (item(22), 2),
    ]
    .into();
    rune.ui.set("menu::items_state::row", 2);
    let value = |m: &Menu, field: &str| m.ui.get(&format!("menu::items_state::{field}"), -1);
    let before = rune.party().items.clone();
    run_steps!(|key| press_menu(&mut rune, key);
        [Accept] listed_inventory(&rune) => [ui_item(&menus, 1)];
        [Cancel] value(&rune, "focus") => LIST;
        [] value(&rune, "row") => 2;
        [] rune.party().items => before;
        [Accept, Accept => Some(4)] value(&rune, "result") => -1;
        [Cancel] rune.party().items => before;
    );
    checkpoint_party_mut(&mut rune)
        .change_item(&data, &item(2), -1)
        .unwrap();
    let before = rune.party().items.clone();
    let transformed = [(item(2), data.items[&item(2)].stack_limit), (item(22), 1)].into();
    run_steps!(|key| press_menu(&mut rune, key);
        [Accept => Some(2)] value(&rune, "result") => i32::from(ui_item(&menus, 1));
        [] rune.party().items => before, "transformation committed before acknowledgment";
        [Cancel] value(&rune, "focus") => LIST;
        [] value(&rune, "row") => 1;
        [] rune.party().items => transformed;
        [Accept => Some(4), Accept];
    );
    checkpoint_party_mut(&mut rune).items = [(item(22), 1), (item(398), 1)].into();
    rune.ui.set("menu::items_state::row", 0);
    run_steps!(|key| press_menu(&mut rune, key);
        [Accept] listed_inventory(&rune) => [ui_item(&menus, 398)];
        [Accept, Accept] value(&rune, "focus") => LIST;
        [] listed_inventory(&rune).is_empty();
    );
    assert_eq!(rune.step(Accept.input()), None);
    assert_eq!(rune.party().items, [(item(399), 1)].into());

    let mut equipment = key_item_menu(70);
    checkpoint_party_mut(&mut equipment)
        .change_item(&data, &item(155), 1)
        .unwrap();
    let category = menus.items[&item(155)].inventory_category().unwrap();
    select_inventory_item(&mut equipment, category, &item(155));
    let before = snapshot(equipment.party());
    run_steps!(|key| press_menu(&mut equipment, key);
        [Accept => Some(2)] value(&equipment, "focus") => TARGET;
        [Cancel => Some(3)] value(&equipment, "focus") => LIST;
        [] snapshot(equipment.party()) => before;
        [Accept => Some(2), Accept => Some(2)] value(&equipment, "focus") => LIST;
        [] equipment.party().members[0].equipment[0] => Some(item(155));
        [] !equipment.party().items.contains_key(&item(155));
    );
    let equipped = snapshot(equipment.party());
    press_menu(&mut equipment, Cancel);
    assert_eq!(snapshot(equipment.party()), equipped);
}

#[test]
#[ignore = "requires locally cooked menu/classroom data; no devices"]
fn rename_gem_preserves_names_through_cancel_save_and_dialogue() {
    use resonance_events::{EventRuntime, GameWorld, ResourceLibrary, dialogue::TextToken};
    let mut menu = key_item_menu(70);
    let rename_gem = item(499);
    let data = menu.resources.as_ref().unwrap().session.clone();
    let press = |menu: &mut Menu, action: Action| {
        menu.step(Idle.input());
        menu.step(action.input())
    };
    let type_keys = |menu: &mut Menu, keys: &[Action]| {
        for &key in keys {
            press(menu, key);
        }
    };
    let settle = |menu: &mut Menu| {
        for _ in 0..30 {
            menu.step(Idle.input());
        }
    };
    menu.start_at(Page::Status);
    assert!(!menu.can_rename());
    assert_eq!(press(&mut menu, Accept), None);
    checkpoint_party_mut(&mut menu)
        .change_item(&data, &rename_gem, 1)
        .unwrap();

    let mut modded = menu.clone();
    let resources = Arc::make_mut(modded.resources.as_mut().unwrap());
    let name = "ÉLLoydTheSecond";
    Arc::make_mut(&mut resources.data)
        .initial_names
        .insert(character(1), name.into());
    let mut rename = |keys: &[Action]| {
        press(&mut modded, Accept);
        settle(&mut modded);
        assert_eq!(modded.drafts().rename.value, name);
        type_keys(&mut modded, keys);
        settle(&mut modded);
    };
    rename(&[Up, Accept]);
    rename(&[Right, Alternate, Up, Right, Right, Accept]);
    rename(&[Right, Alternate, Accept, Right, Accept, Cancel, Up, Accept]);
    assert_eq!(modded.character_name(0), "ÉMoydTheSeco");
    modded.party().validate(&data).unwrap();

    assert_eq!(press(&mut menu, Accept), Some(2));
    settle(&mut menu);
    assert_eq!(menu.page(), Page::Rename);
    type_keys(&mut menu, &[Accept, Right, Accept]);
    assert_eq!(menu.drafts().rename.value, "Mloyd");
    type_keys(&mut menu, &[Cancel, Up, Accept]);
    settle(&mut menu);
    assert_eq!(menu.page(), Page::Status);
    assert_eq!(menu.character_name(0), "Mloyd");
    assert_eq!(menu.full_name(0).unwrap(), "Mloyd Irving");
    let saved = snapshot(menu.checkpoint.as_ref().unwrap());
    press(&mut menu, Accept);
    settle(&mut menu);
    type_keys(&mut menu, &[Alternate; 6]);
    assert_eq!(menu.drafts().rename.value, "");
    run_steps!(|key| press(&mut menu, key);
        [Up, Accept => Some(4)] menu.ui.get("menu::rename_state::view.focus", -1) => 2, "commands";
    );
    type_keys(&mut menu, &[Right, Accept, Right, Accept]);
    settle(&mut menu);
    assert_eq!(snapshot(menu.checkpoint.as_ref().unwrap()), saved);
    menu.start_at(Page::Items);
    select_inventory_item(&mut menu, 0, &rename_gem);
    for _ in 0..2 {
        press(&mut menu, Accept);
        settle(&mut menu);
    }
    assert_eq!(menu.page(), Page::Rename);
    type_keys(&mut menu, &[OpenMenu, Accept]);
    type_keys(&mut menu, &[Accept; 12]);
    assert_eq!(menu.ui.get("menu::rename_state::view.position", -1), 5);
    type_keys(&mut menu, &[Cancel, Up, Right, Right, Accept]);
    settle(&mut menu);
    assert_eq!(menu.page(), Page::Items);
    let resonance_game::Checkpoint::Field(restored) = serde_json::from_value(saved).unwrap() else {
        panic!("field menu must retain its field checkpoint");
    };
    restored.progress.party.validate(&data).unwrap();
    assert_eq!(restored.progress.party.items[&rename_gem], 1);
    let (program, _) = symphonia_script_compiler::scenario::compile_program(
        "renamed",
        r#"script scenario;
        events { entry entry; auxiliary lines; }
        task entry() { native::configure_dialogue(0, 0, -2, 4, 0, 0, name, name); end; }
        lines: messages32 { name = message_control(1, 1) + j"\0"; }"#,
        &Default::default(),
    )
    .unwrap();
    let program = Arc::new(program);
    let library = ResourceLibrary {
        library: Some(common::library()),
        text: Arc::new(common::game_text()),
        ..Default::default()
    };
    let mut world = GameWorld::default();
    world.party = Some(restored.progress.party.clone());
    let events =
        EventRuntime::with_state(program, Arc::new(library), world, Default::default()).unwrap();
    let dialogue = &events.world.dialogue[&0];
    for message in [&dialogue.speaker, &dialogue.body] {
        assert!(matches!(&message.tokens[..], [TextToken::Text { text }] if text == "Mloyd"));
    }
    let mut invalid = restored.progress.party;
    invalid.members[0].name = Some("Bad\nName".into());
    assert!(invalid.validate(&data).is_err());
}

// Exercise the actual paint program without a renderer. Only inventory labels
// and Tech descriptions receive text handles. Unrelated primitives return zero.
fn select_inventory_item(menu: &mut Menu, category: usize, item: &resonance_content::items::Key) {
    let data = &menu.resources.as_ref().unwrap().data;
    let row = menu
        .inventory_items(category, false)
        .iter()
        .position(|&id| data.item_ui_key(id) == Some(item))
        .unwrap();
    menu.ui.set("menu::items_state::category", category as i32);
    menu.ui.set("menu::items_state::row", row as i32);
}

fn key_item_menu(original: u16) -> Menu {
    let data = session_data();
    data.rules.as_ref().unwrap().validate().unwrap();
    let party = new_party(&data, &[]);
    let session = playable_classroom(&data, party, 2000);
    let checkpoint = roundtrip(&session.checkpoint().unwrap());
    let mut menu = checkpoint_menu(Page::Items, checkpoint, data.clone());
    checkpoint_party_mut(&mut menu)
        .change_item(&data, &item(original.into()), 1)
        .unwrap();
    select_inventory_item(&mut menu, 8, &item(original.into()));
    menu
}

#[test]
#[ignore = "requires locally cooked GQSEAF menu/classroom data; no devices"]
fn figurine_book_filters_saved_ownership_and_preserves_the_checkpoint() {
    let mut menu = key_item_menu(72);
    assert_eq!(press_preview(&mut menu, Accept), Some(4));
    assert_eq!(menu.page(), Page::Items);
    checkpoint_party_mut(&mut menu).figurines = (0..13)
        .chain([53, 108, 118, 125, 172, 287])
        .map(common::original)
        .collect();
    let before = snapshot(&menu.checkpoint);
    use resonance_game::menu::preview::PreviewId;
    let row = |m: &Menu| m.ui.get("menu::book_state::view.row", -1) as usize;
    run_steps!(|key| press_preview(&mut menu, key);
        [Accept] menu.figurine_records()[row(&menu)].name => "Lloyd Irving";
        [PageDown => Some(38)] list_position(&menu.ui, "figurines") => (12, 12);
        [PageDown => None, Down, Down, Down, Down, Down, Down]
            menu.figurine_records()[row(&menu)].number => 288;
        [] menu.preview().unwrap().id => PreviewId::Figurine(common::original(287));
        [Cancel] menu.page() => Page::Items;
        [] snapshot(&menu.checkpoint) => before;
    );
}

#[test]
#[ignore = "requires locally cooked GQSEAF menu/classroom data; no devices"]
fn training_manual_filters_learned_topics_and_bounds_each_reading_page() {
    let mut menu = key_item_menu(73);
    assert_eq!(menu.step(Accept.input()), Some(2));
    assert_eq!(menu.step(Down.input()), None);
    press_menu(&mut menu, Idle);
    assert_eq!(menu.page(), Page::Manual);
    assert!(menu.manual_chapters().is_empty());
    assert_eq!(press_menu(&mut menu, Accept), None);
    let progress = menu.checkpoint.as_mut().unwrap().progress_mut();
    progress.event_flags.extend([104, 108, 114]);
    let chapters = menu.manual_chapters();
    observe!("read manual after learning three topics";
        chapters.iter().map(|(chapter,_)| chapter.name.as_str()).collect::<Vec<_>>()
            => ["Battle Basics", "Status Effects"];
        chapters[0].1.iter().map(|topic|topic.name.as_str()).collect::<Vec<_>>()
            => ["Movement","Targeting"];
    );
    let before = snapshot(&menu.checkpoint);
    run_steps!(|key| press_menu(&mut menu, key);
        [Accept => Some(2), PageUp => None, PageDown => Some(38)] book_value(&menu, "paragraph") => 1;
        [PageDown => None, Cancel, Cancel] menu.page() => Page::Items;
        [] snapshot(&menu.checkpoint) => before;
    );
}

#[test]
#[ignore = "requires locally cooked GQSEAF menu/classroom data; no devices"]
fn world_map_directory_uses_saved_visits_and_preserves_inventory() {
    let map = |menu: &Menu, field: &str| {
        menu.ui
            .get(&format!("menu::world_map_state::view.{field}"), -1)
    };
    let mut menu = key_item_menu(69);
    let locations = |menu: &Menu| {
        let world = menu.ui.get("menu::world_map_state::world", 0) as usize;
        menu.map_locations(world)
            .into_iter()
            .map(|(key, _)| key)
            .collect::<Vec<_>>()
    };
    let menus = menu.resources.as_ref().unwrap().data.clone();
    let party = menu.party();
    assert_eq!(party.travel.current_location, Some(common::original(2)));
    assert_eq!(party.travel.visited_locations, [common::original(2)].into());
    run_steps!(|key| press_menu(&mut menu, key);
        [Accept => Some(2)] menu.page() => Page::WorldMap;
        [] locations(&menu) => [common::original(2)];
    );
    run_steps!(|key:Action| menu.step(key.input());
        [Accept => Some(2)] map(&menu, "focus") => 1, "shops";
        [] map(&menu, "shops_opacity") => 0;
        [Accept => None];
    );
    run_steps!(|key| press_menu(&mut menu, key); [Idle, Accept => Some(4)];);
    checkpoint_party_mut(&mut menu)
        .travel
        .visited_shops
        .insert(common::original(1));
    let before = snapshot(&menu.checkpoint);
    run_steps!(|key| press_menu(&mut menu, key);
        [Accept => Some(2)] map(&menu, "focus") => 2, "items";
        [Cancel, Cancel, Cancel] menu.page() => Page::Items;
        [] snapshot(&menu.checkpoint) => before;
    );
    for location in menus.world_map.locations.values() {
        for variant in &location.shop_variants {
            let mut globals = vec![0; 256];
            globals[variant.global] = variant.at_least - 1;
            assert_eq!(location.shops(&globals), location.shops);
            globals[variant.global] += 1;
            assert_eq!(location.shops(&globals), variant.shops);
        }
    }
    let towns: Vec<resonance_content::overworld::landmarks::Key> =
        (1..=6).map(common::original).collect();
    checkpoint_party_mut(&mut menu)
        .travel
        .visited_locations
        .extend(towns.iter().cloned());
    assert_eq!(locations(&menu), towns);
}

#[test]
#[ignore = "requires locally cooked GQSEAF menu/classroom data; no devices"]
fn monster_list_filters_discoveries_and_scanned_variants() {
    let book =
        |menu: &Menu, field: &str| menu.ui.get(&format!("menu::book_state::view.{field}"), -1);
    use resonance_events::party::MonsterKnowledge;
    let mut menu = key_item_menu(71);
    let party = checkpoint_party_mut(&mut menu);
    party.monsters = (0..16)
        .map(|id| (common::original(id), MonsterKnowledge::default()))
        .collect();
    party.monsters.insert(
        resonance_content::monster::Key::new("monsters/removed-mod").unwrap(),
        MonsterKnowledge::default(),
    );
    party
        .monsters
        .get_mut(&common::original(3))
        .unwrap()
        .variant = 1;
    use resonance_game::menu::preview::PreviewId;
    let row = |menu: &Menu| book(menu, "row") as usize;
    run_steps!(|key| press_preview(&mut menu, key);
        [Accept => Some(2)] menu.page() => Page::Monsters;
        [Right, Right, Right] menu.monster_records()[row(&menu)].0.number => 4;
        [] menu.preview().unwrap().id => PreviewId::Monster(common::original(3));
        [Down => None]; // Unscanned repeat statistics stay hidden.
    );
    checkpoint_party_mut(&mut menu)
        .monsters
        .get_mut(&common::original(3))
        .unwrap()
        .scanned = true;
    let before = snapshot(&menu.checkpoint);
    run_steps!(|key| press_preview(&mut menu, key);
        [Down => Some(1)] book(&menu, "variant") => 1;
        [Cancel] menu.page() => Page::Items;
        [] snapshot(&menu.checkpoint) => before;
    );
    checkpoint_party_mut(&mut menu).monsters.clear();
    run_steps!(|key| press_preview(&mut menu, key);
        [Accept] menu.page() => Page::Monsters;
        [] menu.monster_records().get(row(&menu)).is_none();
        [Alternate => None, Cancel => Some(3)];
    );
}

#[test]
#[ignore = "requires locally cooked GQSEAF menu/classroom data; no devices"]
fn status_title_changes_survive_menu_close_and_save_reload_and_change_growth() {
    use resonance_content::menu_data::Element;
    let (data, menus, mut party) = menu_fixture(&[1, 2, 3]);
    use resonance_content::{costumes, titles};
    let second_title = bindings::<titles::Entry>(&data, 1)
        .target(2)
        .unwrap()
        .clone();
    let second_costume = bindings::<costumes::Entry>(&data, 1)
        .target(2)
        .unwrap()
        .clone();
    let labels = &menus.items_text().unwrap().items;
    let item = |name| {
        labels
            .iter()
            .find_map(|(key, caption)| (caption.as_ref()?.name == name).then(|| key.clone()))
            .unwrap()
    };
    let mut equipped = party.members[0].clone();
    equipped.equipment = [
        Some(item("Flamberge")),
        None,
        None,
        Some(item("Aquamarine")),
        Some(item("Garnet")),
        None,
    ];
    let traits = equipped.equipment_traits(&menus);
    assert_eq!(traits.attack_element, Some(Element::Water));
    assert_eq!(traits.resistance[Element::Fire as usize], 2);
    assert_eq!(traits.resistance[Element::Water as usize], 2);
    equipped.equipment[4] = Some(item("Aquamarine"));
    assert_eq!(
        equipped.equipment_traits(&menus).resistance[Element::Water as usize],
        4
    );
    for (first, second, effect) in [
        (
            "Poison Charm",
            "Krona Symbol",
            "Nullify all physical ailments",
        ),
        ("Emerald Ring", "Faerie Ring", "Consume 1/2 less TP"),
    ] {
        for (a, b) in [(first, second), (second, first)] {
            equipped.equipment = [None, None, None, Some(item(a)), Some(item(b)), None];
            let effects = equipped.equipment_captions(&menus).unwrap();
            assert_eq!(effects.len(), 1);
            assert_eq!(
                menus.status_text().unwrap().equipment_effects[effects[0]],
                effect
            );
        }
    }
    party.members[0].titles.insert(second_title.clone());
    party.members[0].costume = second_costume.clone();
    let mut session = playable_classroom(&data, party, 2000);
    let field_tick = session.events.world.tick;
    let effect_tick = session.effect_clock.tick();
    let played = session.play_time.total();
    run_steps!(|key|session.tap(key);
        [OpenMenu,Right,Right,Right,Accept] common::selected_main_page(session.menu()) => Page::Status;
        [Accept,Down,Accept] session.menu().page() => Page::Titles;
        [Down,Accept] session.party().members[0].title => second_title;
        [] session.events.world.tick => field_tick, "field scripts advanced under the menu";
        [] u64::from(session.effect_clock.tick()-effect_tick) => session.play_time.total()-played,
            "effect phase must advance while field scripts are paused";
        [Cancel,Cancel] session.events.world.tick => field_tick;
    );
    let (saved, mut party) = reload_after_menu(&session, &data);
    assert_eq!(party.members[0].title, second_title);
    assert_eq!(party.members[0].costume, second_costume);
    let before = party.members[0].base_stats;
    let growth = menus.titles[&second_title].growth;
    party
        .raise_level(&data, 0, party.members[0].level + 1, Some(growth), || 0)
        .unwrap();
    for i in 0..7 {
        assert_eq!(
            party.members[0].base_stats[i],
            before[i]
                + u16::from(data.characters[&party.members[0].character].growth[i].base)
                + u16::from(growth[i])
        );
    }
    party.validate(&data).unwrap();

    // The title and costume selectors must commit independently, including
    // story overrides for Colette and Presea.
    for (owner, angel, recovered, default) in [
        (2, 0, false, 0),
        (2, 1000, false, 3),
        (7, 0, false, 3),
        (7, 0, true, 0),
    ] {
        let mut checkpoint = saved.clone();
        let progress = &mut checkpoint.progress;
        progress.script_globals[usize::from(resonance_content::appearance::ANGEL_PROGRESS / 4)] =
            angel;
        progress.event_flags.remove(&28);
        if recovered {
            progress.event_flags.insert(28);
        }
        let costumes = bindings::<costumes::Entry>(&data, owner);
        let owner = character(owner);
        progress.party.formation = vec![owner.clone()];
        progress.party.field_leader = Some(owner.clone());
        let index = progress.party.member_index(&owner).unwrap();
        let member = &mut progress.party.members[index];
        let outfit = costumes.target(2).unwrap();
        let (title, _) = menus
            .titles
            .iter()
            .find(|(_, t)| t.character == owner && t.costume.as_ref() == Some(outfit))
            .unwrap();
        member.titles = [title.clone()].into();
        member.title = title.clone();
        member.costume = outfit.clone();
        let stats = member.base_stats;
        let mut menu = checkpoint_menu(Page::Status, checkpoint, data.clone());
        run_steps!(|key| press_menu(&mut menu,key);
            [Down,Down,Accept,Down,Cancel] menu.page() => Page::Status;
            [] &menu.member().costume => outfit;
        );
        for (row, expected) in [(0, costumes.target(default).unwrap()), (1, outfit)] {
            assert_eq!(press_menu(&mut menu, Accept), Some(2));
            assert_eq!(menu.page(), Page::Titles);
            menu.ui.set("menu::status_state::row", row);
            assert_eq!(press_menu(&mut menu, Accept), Some(2));
            let restored: Party = roundtrip(menu.party());
            let member = &restored.members[index];
            assert_eq!(&member.costume, expected);
            assert_eq!(&member.title, title);
            assert_eq!(member.base_stats, stats);
        }
    }
}

fn after_lesson() -> FieldSession {
    let mut session = classroom(Default::default());
    advance_to(
        &mut session,
        |s| s.events.world.input_enabled,
        |s, _| ready(s),
    );
    session
}

fn toward_player(session: &FieldSession, id: i32) -> f32 {
    let [x, y, _] = session.actor(1).position;
    let [sx, sy, _] = session.actor(id).position;
    (x - sx).atan2(sy - y).to_degrees().rem_euclid(360.)
}

fn ready(session: &FieldSession) -> bool {
    session.dialogue.values().any(readable)
}

fn confirm_if(pressed: bool) -> FieldInput {
    if pressed { Accept } else { Idle }.input()
}

fn skip_movie(session: &mut FieldSession) {
    if let Some(movie) = &session.events.world.movie
        && movie.operation.is_pending()
    {
        movie.operation.complete(None).unwrap();
    }
}

fn advance_to(
    session: &mut FieldSession,
    reached: impl Fn(&FieldSession) -> bool,
    mut accept: impl FnMut(&FieldSession, u32) -> bool,
) {
    for update in 0..20_000 {
        if reached(session) {
            return;
        }
        skip_movie(session);
        let interact = accept(session, update);
        session.step(confirm_if(interact)).unwrap();
        session.events.world.audio_commands.clear();
    }
    assert!(
        reached(session),
        "field {} checkpoint not reached: {:?}",
        session.field,
        session.checkpoint().err()
    );
}

fn capture_skit(
    key: &skits::Key,
) -> anyhow::Result<(Arc<SkitCatalog>, Arc<symphonia_script::Program>, Files)> {
    let mut snapshot = common::library().snapshot();
    let (selected, program) = skits::capture_scenario(&mut snapshot, key, &|| false)?;
    let files = Files::capture_snapshot(
        &snapshot,
        || false,
        resonance_content::diagnostics::Diagnostics::new(true),
    )?;
    Ok((Arc::new(selected), program, files))
}

#[test]
#[ignore = "requires locally imported Steam classroom assets; no devices"]
fn skit_playback_suspends_field_and_persists_viewed_state() {
    let skits = Arc::new(common::skits());
    let data = session_data();
    let party = new_party(&data, &[1, 2, 3]);
    let mut session = classroom(FieldEntry {
        skits: Some(skits.clone()),
        ..classroom_entry(&data, party, 2000)
    });
    advance_to(&mut session, |s| s.checkpoint().is_ok(), |_, _| false);
    assert!(session.skit_prompt().is_none());
    advance_to(&mut session, |s| s.skit_prompt().is_some(), |_, _| false);
    let prompt = session.skit_prompt().expect("timed notification missing");
    let key = skits.native_skit(600).unwrap().clone();
    assert_eq!((prompt.key, prompt.title), (&key, "It'll Be Fine"));
    assert!(prompt.opacity > 0);
    session.party_mut().settings.preferences.skit_notifications = false;
    let prompt = session.skit_prompt().expect("skit button stays visible");
    assert!(
        !prompt.title_visible,
        "disabled setting hides only the title"
    );
    session.party_mut().settings.preferences.skit_notifications = true;
    assert!(session.skit_prompt().unwrap().title_visible);
    advance_to(
        &mut session,
        |s| s.skit_prompt().is_some_and(|prompt| prompt.opacity == 255),
        |_, _| false,
    );
    assert_eq!(session.skit_prompt().unwrap().opacity, 255);

    let checkpoint = session.checkpoint().unwrap();
    session.step(OpenMenu.input()).unwrap();
    assert!(session.skit_prompt().is_none());
    assert!(session.checkpoint().is_err());
    settle_menu_motion(&mut session);
    session.step(Cancel.input()).unwrap();
    settle_menu_motion(&mut session);
    assert_eq!(session.skit_prompt().unwrap().opacity, 255);
    session.party_mut().formation.pop();
    session.step(Default::default()).unwrap();
    assert!(
        session.skit_prompt().is_none(),
        "required party member is absent"
    );

    let assets = common::field(340);
    let reload = |checkpoint: FieldCheckpoint| {
        let mut entry = checkpoint
            .entry(&assets, data.clone(), fields(&[340]))
            .unwrap();
        entry.skits = Some(skits.clone());
        classroom(entry)
    };
    let mut restored = reload(checkpoint);
    advance_to(&mut restored, |s| s.checkpoint().is_ok(), |_, _| false);
    assert_eq!(restored.story_progress().unwrap(), 2000);
    assert!(
        restored.skit_prompt().is_none(),
        "save restore should restart the notification timer"
    );
    advance_to(&mut restored, |s| s.skit_prompt().is_some(), |_, _| false);
    let before_playback = restored.checkpoint().unwrap();
    let open = Skit.input();
    restored.step(open).unwrap();
    assert!(restored.active_skit.is_none());
    assert_eq!(restored.pending_skit().unwrap().key, key);
    let (selected, program, files) = capture_skit(&key).unwrap();
    let load = |catalog, files: &Files| {
        resonance_game::skit::Prepared::load_one(
            catalog,
            files,
            restored.events.resources(),
            &key,
            program.clone(),
        )
    };
    assert!(
        load(skits.clone(), &menu_files())
            .err()
            .unwrap()
            .to_string()
            .contains("media scope"),
        "metadata without selected media must not activate a skit"
    );
    assert_eq!(
        restored.pending_skit().unwrap().key,
        key,
        "a failed preparation must retain the pending request"
    );
    let prepared = load(selected, &files).unwrap();
    restored.party_mut().settings.preferences.skit_notifications = false;
    restored.activate_skit(prepared.clone()).unwrap();
    assert!(!restored.player_has_control());
    assert!(
        restored
            .checkpoint()
            .unwrap_err()
            .to_string()
            .contains("skit")
    );
    let field_tick = restored.events.tick();
    let mut subtitles = Vec::new();
    for _ in 0..2400 {
        if restored.active_skit.is_none() {
            break;
        }
        restored.step(Default::default()).unwrap();
        assert_eq!(
            restored.events.tick(),
            field_tick,
            "field advanced during skit"
        );
        if let Some(skit) = &restored.active_skit {
            let scene = skit.events.world.skit.as_ref().unwrap();
            if !scene.subtitle.is_empty() && subtitles.last() != Some(&scene.subtitle) {
                subtitles.push(scene.subtitle.clone());
            }
            assert_eq!(scene.portraits.len(), 3);
        }
    }
    assert!(restored.active_skit.is_none(), "skit never completed");
    // Skit 600 shows all five localized lines once, in message-table order.
    assert_eq!(subtitles.len(), 5);
    for (index, subtitle) in subtitles.iter().enumerate() {
        let [symphonia_script::message::Token::Text { text }] =
            program.messages()[index].tokens.as_slice()
        else {
            panic!("expected plain text in skit 600 message {index}");
        };
        assert_eq!(subtitle, text, "skit 600 message {index}");
    }
    let saved = restored.checkpoint().unwrap();
    let viewed = &saved.progress.party.viewed_skits;
    assert!(viewed.contains(&common::original(600)));
    restored.hold(Idle, 1200);
    assert!(
        restored.skit_prompt().is_none(),
        "viewed skit was announced again"
    );
    let mut skipped = reload(before_playback);
    advance_to(&mut skipped, |s| s.skit_prompt().is_some(), |_, _| false);
    skipped.step(open).unwrap();
    skipped.activate_skit(prepared).unwrap();
    let skip = OpenMenu.input();
    skipped.step(skip).unwrap();
    assert!(
        skipped.active_skit.is_some(),
        "skip was accepted before the opening guard"
    );
    skipped.hold(Idle, 119);
    skipped.step(skip).unwrap();
    assert!(skipped.active_skit.is_none());
    let saved = skipped.checkpoint().unwrap();
    assert!(saved.progress.party.viewed_skits.contains(&key));
}

#[test]
#[ignore = "requires locally cooked GQSEAF classroom assets; no devices"]
fn classroom_examination_and_rewards_survive_repeated_interaction_and_reload() {
    use std::collections::BTreeMap;
    let data = session_data();
    let reward_title = bindings::<resonance_content::titles::Entry>(&data, 2)
        .target(3)
        .unwrap();
    let interact = |session: &mut FieldSession, id| {
        let position = session.actor(id).position;
        let approach = [position[0], position[1] - 80., position[2]];
        assert!(
            session.collision().ground_surface(approach).is_some(),
            "target has no reachable approach"
        );
        session.place(session.events.world.controlled_actor, approach);
        assert_eq!(session.interaction_target(), Some(id));
        // Teleporting to a probe can queue an aisle touch handler. Let it
        // retire before sending the interaction that this fixture measures.
        for _ in 0..4 {
            session.step(Idle.input()).unwrap();
            if session.player_has_control() {
                break;
            }
        }
        assert!(
            session.player_has_control(),
            "probe {id}, story {} did not settle: {:?}",
            session.story_progress().unwrap(),
            session.events.pending_operations()
        );
        assert_eq!(session.interaction_target(), Some(id), "settled probe {id}");
        if id == 202 {
            assert_eq!(
                session.action_prompt().map(|p| p.action),
                Some(resonance_game::field::FieldAction::Examine),
                "the hole must advertise its interaction before confirmation"
            );
        }
        session.step(Accept.input()).unwrap();
        assert!(
            !session.player_has_control(),
            "probe {id}, story {} did not start at {:?}",
            session.story_progress().unwrap(),
            session.events.world.actors[&session.events.world.controlled_actor].position
        );
        assert!(session.action_prompt().is_none());
        let mut pages = BTreeMap::new();
        for tick in 0..2000 {
            for p in session.dialogue.values().filter(|p| !p.closed) {
                pages.insert((p.operation.id(), p.page), p.current().text());
            }
            session.step(confirm_if(tick % 30 == 10)).unwrap();
            session.events.world.audio_commands.clear();
            if session.player_has_control() {
                return pages.into_values().collect::<Vec<_>>();
            }
        }
        panic!("interaction {id} did not return control");
    };
    for story in [1000, 2000] {
        let party = new_party(&data, if story == 1000 { &[1] } else { &[1, 2, 3] });
        let mut session = playable_classroom(&data, party, story);
        assert!(!session.actor(202).visible);
        // Consecutive source positions across the hole's interaction boundary.
        for (y, target) in [(492., None), (496., Some(202))] {
            session.place(1, [-441., y, 0.]);
            session.step(Idle.input()).unwrap();
            assert_eq!(session.interaction_target(), target);
            assert_eq!(
                session.action_prompt().map(|p| p.action),
                target.map(|_| resonance_game::field::FieldAction::Examine)
            );
        }
        let hole = interact(&mut session, 202);
        assert_eq!(hole[0], "When did this hole get here?");
        if story == 1000 {
            assert_eq!(hole.len(), 1);
            assert!(!session.party().members[1].titles.contains(reward_title));
            continue;
        }
        assert!(hole.iter().any(|p| p.contains("Klutz")));
        assert!(session.party().members[1].titles.contains(reward_title));
        assert!(
            interact(&mut session, 303)
                .iter()
                .any(|p| p == "Acquired Magic Lens.")
        );
        assert_eq!(session.party().items[&item(37)], 1);
        let checkpoint = session.checkpoint().unwrap();
        let mut restored = reload_classroom(&data, checkpoint);
        advance_to(&mut restored, FieldSession::player_has_control, |_, _| {
            false
        });
        assert!(
            !interact(&mut restored, 202)
                .iter()
                .any(|p| p.contains("obtained the title"))
        );
        assert!(
            !interact(&mut restored, 303)
                .iter()
                .any(|p| p.starts_with("Acquired"))
        );
        assert_eq!(restored.party().items[&item(37)], 1);
        assert!(restored.party().members[1].titles.contains(reward_title));
    }
}

#[test]
#[ignore = "requires locally imported Steam skits; scenario/resource coverage, no devices"]
fn cooked_skit_scenarios_have_complete_native_and_portrait_resources() {
    use resonance_events::{EventRuntime, GameWorld, ResourceLibrary};
    let library = common::library();
    let catalog = Arc::new(common::skits());
    // Steam supplies 471 scenarios with native bindings.
    assert_eq!(catalog.bindings.iter().count(), 471);
    assert_eq!(catalog.definitions.len(), 471);
    let traitors_key = catalog
        .native_skit(symphonia_constants::SkitId::Traitors as u32)
        .unwrap();
    assert_eq!(traitors_key.as_str(), "skits/traitors");
    let debugger_key = catalog
        .native_skit(symphonia_constants::SkitId::EmptyId5 as u32)
        .unwrap();
    let text: Arc<resonance_content::session::GameText> = Arc::new(common::game_text());
    let mut failures = Vec::new();
    let data = session_data();
    let idle: Vec<_> = [4u16, 0, 0, 0, 0x20ff]
        .into_iter()
        .flat_map(u16::to_be_bytes)
        .collect();
    let idle = Arc::new(symphonia_script::Program::decode(&idle).unwrap());
    for (key, _) in catalog.definitions.iter() {
        let result = (|| -> anyhow::Result<()> {
            let (selected, program, files) = capture_skit(key)?;
            let resources = Arc::new(ResourceLibrary {
                library: Some(library.clone()),
                skits: Some(selected.clone()),
                text: text.clone(),
                session_data: Some(data.clone()),
                menu_data: data.rules.clone(),
                actor_names: ResourceLibrary::character_names(),
                ..Default::default()
            });
            let prepared = resonance_game::skit::Prepared::load_one(
                selected.clone(),
                &files,
                &resources,
                key,
                program,
            )?;
            let mut world = GameWorld::default();
            world.skit = Some(Default::default());
            world.party = Some(Party::new(&data, Default::default())?);
            let mut parent =
                EventRuntime::with_state(idle.clone(), resources, world, Default::default())?;
            let mut playback =
                resonance_game::skit::Playback::start(&prepared, &mut parent, true, false, None)?;
            if key == debugger_key {
                // The interactive portrait debugger polls held Right to exit.
                playback.events.world.input.held = [Button::Right].into();
            }
            // Steam's Traitors moves Zelos 620 pixels to the right in 30 ticks.
            let traitors = key == traitors_key;
            let mut zelos_departed = None;
            let mut zelos_arrived = None;
            for tick in 0..36_000 {
                if playback.step(
                    &mut parent,
                    resonance_game::skit::Input {
                        confirm: tick % 30 == 10,
                        ..Default::default()
                    },
                )? {
                    anyhow::ensure!(
                        !traitors
                            || zelos_departed
                                .zip(zelos_arrived)
                                .is_some_and(|(first, last)| last - first + 1 == 30),
                        "Zelos must reach (1040, 200) over 30 updates, observed {zelos_departed:?} to {zelos_arrived:?}"
                    );
                    return Ok(());
                }
                parent.world.audio_commands.clear();
                let scene = playback.events.world.skit.as_ref().unwrap();
                for portrait in scene.portraits.values() {
                    if traitors && portrait.id == symphonia_constants::CharacterId::Zelos as i32 {
                        let [x, y, _] = portrait.position;
                        if x > 420. {
                            zelos_departed.get_or_insert(tick);
                        }
                        if (x - 1040.).abs() < 1. && (y - 200.).abs() < 1. {
                            zelos_arrived.get_or_insert(tick);
                        }
                    }
                    let asset = &selected.portraits[&portrait.resource];
                    let blocks = |[width, height]: [u32; 2]| {
                        let size = resonance_content::skit::TILE_SIZE;
                        width.div_ceil(size) * height.div_ceil(size)
                    };
                    anyhow::ensure!(
                        portrait.tiles.len() == blocks(asset.size) as usize,
                        "incorrect number of portrait tiles"
                    );
                    for tile in &portrait.tiles {
                        let image = asset.images.get(usize::from(tile.image)).ok_or_else(|| {
                            anyhow::anyhow!("unknown portrait image {}", tile.image)
                        })?;
                        anyhow::ensure!(
                            tile.block < blocks(image.size),
                            "portrait references an uncooked image block"
                        );
                    }
                }
            }
            anyhow::bail!(
                "skit never completed: {:?}",
                playback.events.pending_operations()
            )
        })();
        if let Err(error) = result {
            failures.push(format!("skit {key}: {error:#}"));
        }
    }
    assert!(failures.is_empty(), "{}", failures.join("\n"));
}

#[test]
#[ignore = "requires locally cooked GQSEAF classroom assets; no devices"]
fn steady_keyboard_walking_keeps_the_walk_clip_across_loops() {
    let mut session = classroom(Default::default());
    advance_to(
        &mut session,
        |s| s.events.world.input_enabled,
        |_, tick| tick % 120 == 0,
    );
    assert!(session.events.world.input_enabled);
    let player = session.events.world.controlled_actor;
    session.place(player, [-52., -619., 0.]);
    session.hold(Idle, 240);
    let mut binding = None;
    let mut previous_sample = 0.;
    let mut loops = 0;
    for update in 0..535 {
        // Recorded near-camera Dolphin route: down to the front wall, then
        // repeated left/right passes across the classroom's guarded triggers.
        let direction = match update {
            10..40 => Down,
            90..150 | 310..430 => Right,
            170..290 | 450..535 => Left,
            _ => Idle,
        };
        session.step(direction.input()).unwrap();
        session.events.world.audio_commands.clear();
        if matches!(direction, Idle | Down) {
            binding = None;
            continue;
        }
        assert!(
            session.events.world.input_enabled,
            "spurious input lock at update {update}"
        );
        let animation = session.actor(player).animation.as_ref().unwrap();
        assert_eq!(animation.slot, 36, "walk interrupted at update {update}");
        if let Some(start) = binding {
            assert_eq!(
                animation.start_tick, start,
                "walk restarted at update {update}"
            );
        }
        binding = Some(animation.start_tick);
        let sample = animation.sample(session.events.tick(), 0, animation.duration_ticks as f32);
        loops += u32::from(sample < previous_sample);
        previous_sample = sample;
    }
    assert!(loops >= 6);
}

#[test]
#[ignore = "requires locally imported Steam classroom assets; no devices"]
fn eraser_impact_plays_sound_and_dust_grows_fades_and_expires() {
    use resonance_events::{AudioCommand, NamedAudioCommand};
    let impact_sound: resonance_content::sound::Key = common::original(2317);
    let is_impact = |command: &AudioCommand| matches!(command, AudioCommand::Named(NamedAudioCommand::Sound { sound, .. }) if sound == &impact_sound);
    let mut session = classroom(Default::default());
    for _ in 0..20_000 {
        skip_movie(&mut session);
        let interact = ready(&session);
        session.events.world.audio_commands.clear();
        session.step(confirm_if(interact)).unwrap();
        if session.events.world.audio_commands.iter().any(is_impact)
            || !session.events.world.billboards.is_empty()
        {
            break;
        }
    }
    let world = &session.events.world;
    assert_eq!(world.billboards.len(), 8);
    assert_eq!(
        world
            .audio_commands
            .iter()
            .filter(|command| is_impact(command))
            .count(),
        1
    );
    let dust = world.billboards.clone();
    let impact_tick = world.tick;
    let animation = world.actors[&100].animation.as_ref().unwrap();
    let impact_slot = animation.slot;
    let impact_sample = animation.sample(world.tick, 0, animation.duration_ticks as f32);
    for particle in dust.values() {
        assert!(particle.position.iter().all(|value| value.is_finite()));
        assert!(particle.rotation.iter().all(|value| value.is_finite()));
        assert!(
            particle
                .size
                .iter()
                .all(|value| value.is_finite() && *value > 0.)
        );
        assert!((0. ..=255.).contains(&particle.alpha(impact_tick)));
        assert!(particle.alpha(impact_tick) > 0.);
        assert!((1..=600).contains(&particle.lifetime));
    }

    session.hold(Idle, 10);
    assert!(dust.iter().any(|(id, initial)| {
        session.events.world.billboards.get(id).is_some_and(|p| {
            p.position != initial.position
                || p.size != initial.size
                || p.rotation != initial.rotation
        })
    }));
    session.hold(Idle, 10);
    let world = &session.events.world;
    let animation = world.actors[&100].animation.as_ref().unwrap();
    assert_eq!(animation.slot, impact_slot);
    assert!(animation.sample(world.tick, 0, animation.duration_ticks as f32) > impact_sample);
    for (id, initial) in &dust {
        let particle = &world.billboards[id];
        assert!(
            particle
                .size
                .iter()
                .zip(initial.size)
                .all(|(&now, before)| now > before)
        );
        assert!(particle.alpha(world.tick) < initial.alpha(impact_tick));
        assert!(particle.alpha(world.tick) > 0.);
        assert_ne!(particle.rotation, initial.rotation);
    }

    let expires_at = dust
        .values()
        .map(|particle| particle.born + particle.lifetime)
        .max()
        .unwrap();
    let mut deadlines = [expires_at + 1, impact_tick + 250];
    deadlines.sort_unstable();
    for deadline in deadlines {
        while session.events.world.tick < deadline {
            session.step(FieldInput::default()).unwrap();
        }
        assert!(
            dust.keys()
                .all(|id| !session.events.world.billboards.contains_key(id))
        );
    }
}

#[test]
#[ignore = "requires locally cooked GQSEAF classroom assets; no devices"]
fn raine_walk_reaches_the_walk_targets_and_climbs_the_ramp() {
    let mut session = classroom(Default::default());
    let first_target = [208., 429., 0.];
    let ramp_target = [-60., 445., 27.];
    for target in [first_target, ramp_target] {
        advance_to(
            &mut session,
            |s| {
                s.events
                    .world
                    .actors
                    .get(&4)
                    .and_then(|actor| actor.motion.as_ref())
                    .is_some_and(|motion| motion.target == target)
            },
            |s, _| ready(s),
        );
    }
    let start = session.actor(4).position;
    let mut previous = start;
    let mut climbed = false;
    let mut climbed_facing_path = false;
    for _ in 0..600 {
        session.step(Default::default()).unwrap();
        let actor = session.actor(4);
        assert!(actor.position[0] <= previous[0], "walk reversed direction");
        climbed |= actor.position[2] > previous[2];
        previous = actor.position;
        if let Some(motion) = &actor.motion {
            assert_eq!(motion.target, ramp_target);
            let [x, y, _] = std::array::from_fn(|axis| ramp_target[axis] - actor.position[axis]);
            let distance = x.hypot(y);
            if distance > 1. {
                let (sin, cos) = actor.heading.to_radians().sin_cos();
                climbed_facing_path |= actor.position[2] > start[2]
                    && actor.position[2] < ramp_target[2]
                    && (sin * x - cos * y) / distance > 0.99;
            }
        } else {
            break;
        }
    }
    let actor = session.actor(4);
    assert!(actor.motion.is_none(), "Raine never finished walking");
    assert!(climbed);
    assert!(
        climbed_facing_path,
        "Raine did not climb while facing the walk target"
    );
    assert!(
        actor
            .position
            .iter()
            .zip(ramp_target)
            .all(|(actual, target)| (actual - target).abs() < 1.)
    );
    let settled = actor.position;
    session.step(Default::default()).unwrap();
    assert_eq!(session.actor(4).position, settled);
}

#[test]
#[ignore = "requires locally cooked GQSEAF classroom assets; no devices"]
fn conversations_wait_for_facing_then_return_smoothly_for_colette_and_a_classmate() {
    let angle_distance = |a: f32, b: f32| ((a - b + 180.).rem_euclid(360.) - 180.).abs();
    for (id, position) in [(2, [-88., -229., 0.]), (305, [-60., -619., 0.])] {
        let mut session = after_lesson();
        assert!(session.events.world.input_enabled);
        let previous = session.actor(id).target_heading;
        let initial_heading = session.actor(id).heading;
        // Place the player within interaction range to isolate conversation sequencing.
        session.place(1, position);
        assert_eq!(session.interaction_target(), Some(id));
        session.step(Accept.input()).unwrap();
        assert!(!session.events.world.input_enabled);
        let request = session.events.world.dialogue[&0].clone();
        assert_eq!(request.opening_actor, Some(id));
        let facing = session.actor(id).target_heading;
        let speaker = session.actor(id);
        let expected = toward_player(&session, id);
        assert!(
            angle_distance(facing, expected) < 1.,
            "speaker did not face the player"
        );
        let mut outbound_moved = speaker.heading != initial_heading;
        let mut previous_heading = session.actor(id).heading;
        let opened = |s: &FieldSession| {
            s.dialogue
                .get(&0)
                .is_some_and(|p| p.operation.id() == request.operation.id())
        };
        for _ in 0..120 {
            if opened(&session) {
                break;
            }
            assert!(
                session.talking.is_empty(),
                "mouth moved before the window opened"
            );
            assert!(request.operation.is_pending());
            assert!(!session.events.world.input_enabled);
            session.step(FieldInput::default()).unwrap();
            let actor = session.actor(id);
            let heading = actor.heading;
            outbound_moved |= heading != previous_heading;
            assert!(angle_distance(heading, previous_heading) <= actor.turn_speed + 0.01);
            assert!(
                angle_distance(heading, facing) <= angle_distance(previous_heading, facing) + 0.01
            );
            previous_heading = heading;
        }
        assert!(outbound_moved, "speaker never turned toward the player");
        assert_eq!(session.actor(id).heading, facing);
        // The held conversation uses Lloyd's event idle, which lasts 30 authored frames.
        let player_clip =
            |session: &FieldSession| session.actor(1).animation.as_ref().unwrap().slot;
        assert_eq!(player_clip(&session), 116);
        assert!(opened(&session), "conversation with {id} never opened");
        // Let the normal page player reveal, hold, and dismiss the line.
        for _ in 0..1000 {
            if session.events.world.input_enabled {
                break;
            }
            let ready = session
                .dialogue
                .values()
                .any(|p| !p.closed && p.fully_revealed());
            session.step(confirm_if(ready)).unwrap();
            if request.operation.is_pending() {
                assert_eq!(session.actor(id).target_heading, facing);
            }
        }
        assert!(session.events.world.input_enabled);
        assert_eq!(session.actor(id).target_heading, previous);
        assert_ne!(session.actor(id).heading, previous, "return turn snapped");
        for _ in 0..120 {
            let before = session.actor(id).heading;
            if angle_distance(before, previous) < 0.01 {
                break;
            }
            session.step(FieldInput::default()).unwrap();
            let actor = session.actor(id);
            let after = actor.heading;
            assert!(
                angle_distance(after, before) <= actor.turn_speed + 0.01,
                "actor {id} jumped from {before} to {after}"
            );
            assert!(angle_distance(after, previous) <= angle_distance(before, previous) + 0.01);
        }
        assert_eq!(session.actor(id).heading, previous);
        assert_eq!(player_clip(&session), 12);
    }
}

#[test]
#[ignore = "requires locally imported Steam classroom assets; no devices"]
fn walking_to_the_door_runs_both_choices_and_joins_the_party_once() {
    let fanfare: resonance_content::sound::Key = common::original(2318);
    let assets = common::field(340);
    for stay in [false, true] {
        let mut session = after_lesson();
        assert_eq!(session.story_progress().unwrap(), 1000);
        // Ordinary camera-relative input across the aisle and up to the door.
        // This must detect the registered line; no direct trigger invocation.
        for (direction, updates) in [(Left, 138), (Up, 90), (Left, 60)] {
            for _ in 0..updates {
                session.step(direction.input()).unwrap();
                session.events.world.audio_commands.clear();
            }
        }
        assert!(
            !session.events.world.input_enabled,
            "door never acquired control"
        );
        let mut saw_question = false;
        let mut saw_choice = false;
        let mut joins = 0;
        let mut pastor_pan_moved = false;
        let mut pastor_pan_complete = false;
        let mut checked_clips = std::collections::BTreeSet::new();
        for _ in 0..20000 {
            let choosing = session
                .events
                .world
                .choices
                .values()
                .any(|c| c.operation.is_pending());
            saw_choice |= choosing;
            let move_choice = stay
                && session.events.world.choices.values().any(|c| {
                    c.operation.is_pending()
                        && c.selection
                            .lines()
                            .is_some_and(|lines| lines.selected_line < lines.last_line)
                });
            for p in session.dialogue.values() {
                let text: String = p.current().text();
                saw_question |= text.contains("Where are you going?");
            }
            let input = if move_choice {
                Down.input()
            } else {
                confirm_if(ready(&session))
            };
            session.step(input).unwrap();
            if stay
                && let Some(camera) = session.events.world.field_camera.as_ref()
                && let Some(motion) = &camera.motion
            {
                let [x, y, z] = motion.position.value;
                let [pitch, _, yaw] = motion.angles.value;
                if (-439.001..=-264.999).contains(&x)
                    && (-931.001..=-910.999).contains(&y)
                    && (282.999..=313.001).contains(&z)
                    && (71.999..=76.001).contains(&pitch)
                    && !pastor_pan_complete
                {
                    assert!(
                        (-15.001..=15.001).contains(&yaw),
                        "pastor pan took the long arc: {yaw}"
                    );
                    pastor_pan_moved |= yaw.abs() < 14.;
                    pastor_pan_complete = (pitch - 76.).abs() < 0.001 && (yaw + 15.).abs() < 0.001;
                }
            }
            for (&id, actor) in &session.events.world.actors {
                if let Some(animation) = &actor.animation
                    && checked_clips.insert((
                        actor.resource,
                        animation.source,
                        animation.resource,
                        animation.slot,
                    ))
                    && let Some(model) = assets
                        .actors
                        .iter()
                        .find(|m| Some(m.resource) == actor.model_resource())
                {
                    for (part, spec) in model.parts.iter().enumerate() {
                        assert!(
                            spec.clips
                                .iter()
                                .any(|c| animation.matches(c, model.resource)),
                            "actor {id}, part {part}: uncooked binding {:#x}/{}",
                            animation.resource,
                            animation.slot
                        );
                    }
                }
            }
            for command in session.events.world.audio_commands.drain(..) {
                if matches!(
                    command,
                    resonance_events::AudioCommand::Named(resonance_events::NamedAudioCommand::Sound { sound, .. }) if sound == fanfare
                ) {
                    joins += 1;
                }
            }
            if session.story_progress().unwrap() == 2000 && session.player_has_control() {
                break;
            }
        }
        assert!(saw_question && saw_choice);
        if stay {
            assert!(
                pastor_pan_moved,
                "pastor pan never moved through the short arc"
            );
            assert!(pastor_pan_complete, "pastor pan never reached its endpoint");
        }
        assert!(
            session.player_has_control(),
            "doorway stalled (stay={stay}): waits {:?}; pages {:?}",
            session.events.pending_operations(),
            session
                .dialogue
                .values()
                .map(|p| (
                    p.closed,
                    p.visible,
                    p.current().glyphs.len(),
                    p.current().text()
                ))
                .collect::<Vec<_>>()
        );
        assert!(
            session
                .events
                .world
                .field_camera
                .as_ref()
                .unwrap()
                .motion
                .is_none(),
            "doorway camera path was not released"
        );
        assert_eq!(session.story_progress().unwrap(), 2000);
        assert_eq!(session.party().formation, formation(&[1, 2, 3]));
        assert_eq!(joins, 1);
        assert!(!session.events.world.actors.contains_key(&2));
        assert!(!session.events.world.actors.contains_key(&3));
        session.hold(Idle, 120);
        assert!(
            session.player_has_control(),
            "completed doorway scene retriggered"
        );
        assert_eq!(session.party().formation, formation(&[1, 2, 3]));
    }
}

#[test]
#[ignore = "requires locally cooked GQSEAF classroom assets"]
fn original_chosen_answer_waits_for_its_complete_spoken_audio() {
    let library = common::library();
    let mut snapshot = library.snapshot();
    let field = snapshot
        .capture_resource(&common::original::<
            resonance_content::field::document::Definition,
        >(340))
        .unwrap();
    let resolved = field.audio.resolve(&mut snapshot).unwrap();
    let mut session = classroom(Default::default());
    let durations = resolved
        .sounds
        .iter()
        .filter_map(|(key, sound)| sound.voice().map(|voice| (key, voice)))
        .map(|(key, (source, sample_rate))| {
            let selected = source.resolve(&mut snapshot).unwrap();
            let (frames, rate) = match &selected {
                resonance_content::field_audio::speech::Source::Silence { silence } => {
                    (silence.frames, sample_rate.unwrap_or(silence.sample_rate))
                }
                resonance_content::field_audio::speech::Source::Wave(path) => {
                    let bytes = snapshot.read(path, 129 * 1024 * 1024).unwrap();
                    let voice =
                        resonance_content::field_audio::Voice::from_wave(path, sample_rate, &bytes)
                            .unwrap();
                    (voice.frames, voice.sample_rate)
                }
            };
            (
                key.clone(),
                (f64::from(frames) / f64::from(rate) * resonance_game::clock::UPDATE_HZ).ceil()
                    as u32,
            )
        })
        .collect::<std::collections::BTreeMap<_, _>>();
    session.events.world.voice_durations = Arc::new(
        resolved
            .bindings
            .voices
            .iter()
            .filter_map(|(id, key)| durations.get(key).map(|duration| (id, *duration)))
            .collect(),
    );
    session.events.world.voice_key_durations = Arc::new(durations);
    let required = session.events.world.voice_durations[&655379];
    let colette = resolved.bindings.voices.target(655379).unwrap();
    let raine = resolved.bindings.voices.target(655380).unwrap();
    let mut started = None;
    let mut mouth_moved = false;
    for _ in 0..20000 {
        skip_movie(&mut session);
        let interact = session
            .dialogue
            .values()
            .any(|d| readable(d) && d.voice_finished());
        session.step(confirm_if(interact)).unwrap();
        let tick = session.events.tick();
        if started.is_some() && session.talking.contains_key(&2) {
            mouth_moved = true;
        }
        for command in session.events.world.audio_commands.drain(..) {
            let sound = match &command {
                resonance_events::AudioCommand::Voice { resource, .. } => {
                    resolved.bindings.voices.target(*resource).unwrap()
                }
                resonance_events::AudioCommand::Named(
                    resonance_events::NamedAudioCommand::Voice { sound, .. },
                ) => sound,
                _ => continue,
            };
            if sound == colette {
                started = Some(tick);
            }
            if sound == raine {
                let elapsed = tick - started.expect("Colette spoke first");
                assert!(
                    elapsed >= required,
                    "Raine interrupted after {elapsed} updates; voice needs {required}"
                );
                assert!(mouth_moved, "Colette's voice must drive her mouth");
                return;
            }
        }
    }
    panic!("original scenario never reached Raine's reply");
}

#[test]
#[ignore = "requires locally imported Steam classroom assets"]
fn original_classroom_reaches_control_walks_and_runs_every_child_conversation() {
    let mut session = classroom(Default::default());
    advance_to(
        &mut session,
        |s| s.events.world.input_enabled,
        |_, update| update % 30 == 10,
    );
    assert!(
        session.events.world.input_enabled,
        "script failed to hand control to player"
    );
    let story = |s: &FieldSession| {
        s.events
            .memory()
            .read(STORY_OFFSET, symphonia_script::Width::S32)
            .unwrap()
    };
    assert_eq!(story(&session), 1000);
    assert_eq!(session.actor(1).position, [92., -679., 0.]);
    let camera = session.events.world.field_camera.as_ref().unwrap();
    // At Lloyd's starting position the Steam classroom clamps both X coordinates.
    assert_eq!(camera.position, [66., -1278., 186.]);
    assert_eq!(camera.target, [83., -329., 87.]);
    // The window-side attribute regions select a different script light.
    // The colors match the classroom-lesson-four-silent Dolphin checkpoint.
    for (actors, shade, bright) in [
        (&[1, 2, 301, 303, 304, 305][..], 45, 60),
        (&[3, 302, 306], 48, 64),
    ] {
        for &id in actors {
            let light = session.character_light(id);
            assert_eq!(light.shade, [shade; 3], "actor {id}");
            assert_eq!(light.bright, [bright; 3], "actor {id}");
        }
    }
    assert!((session.actor(301).position[2] - 27.141).abs() < 0.001);
    // Walk along the clear aisle, then toward NPC 305. Input, collision, and
    // target selection use the same field service as presentation.
    session.hold(Left, 38);
    session.hold(Up, 15);
    assert_eq!(session.interaction_target(), Some(305));
    let previous_heading = session.actor(305).target_heading;
    session.step(Accept.input()).unwrap();
    assert!(!session.events.world.input_enabled);
    assert_eq!(
        session.actor(305).target_heading,
        toward_player(&session, 305).trunc()
    );
    let dialogue = &session.events.world.dialogue[&0];
    let text = format!("{:?}", dialogue.body.tokens);
    assert!(text.contains("Let's leave everything to"));
    let operation = dialogue.operation.clone();
    session.hold(Right, 10);
    assert!(!session.events.world.input_enabled);
    let waiting = session.actor(1).position;
    let opened = |s: &FieldSession| {
        s.dialogue
            .get(&0)
            .is_some_and(|p| p.operation.id() == operation.id())
    };
    for _ in 0..120 {
        if opened(&session) {
            break;
        }
        session.step(FieldInput::default()).unwrap();
    }
    assert!(opened(&session), "conversation with 305 never opened");
    advance_to(
        &mut session,
        |s| s.dialogue[&0].accepts_input() && !s.dialogue[&0].fully_revealed(),
        |_, _| false,
    );
    session.step(Accept.input()).unwrap();
    assert!(
        operation.is_pending(),
        "an early press must not dismiss text"
    );
    assert!(!session.dialogue[&0].fully_revealed());
    assert!(!session.dialogue[&0].closed);
    // Let each page reveal and fade normally before issuing its advance edge.
    advance_to(
        &mut session,
        |_| operation.progress().outcome.is_some(),
        |s, _| {
            s.dialogue
                .get(&0)
                .is_some_and(|p| readable(p) && p.accepts_input())
        },
    );
    for _ in 0..4 {
        if session.events.world.input_enabled {
            break;
        }
        session.step(FieldInput::default()).unwrap();
    }
    assert!(session.events.world.input_enabled);
    assert_eq!(session.actor(305).target_heading, previous_heading);
    assert_eq!(session.actor(1).position, waiting);
    assert_eq!(story(&session), 1000);
    // Enumerate the other child scripts directly after the ordinary walk
    // above. This covers dialogue/glyph behavior, not their navigation paths.
    let art: resonance_content::font::DialogueArt = cooked("ui/dialogue.jsonc");
    let font: resonance_content::font::BitmapFont = cooked(art.font);
    let mut saw_quote = false;
    for actor in 301..=306 {
        assert!(session.events.interact(actor).unwrap(), "child {actor}");
        let mut saw_dialogue = false;
        for update in 0..3000 {
            session.step(confirm_if(update % 30 == 10)).unwrap();
            for player in session.dialogue.values().filter(|p| !p.closed) {
                saw_dialogue = true;
                // The English Steam script uses two apostrophes for a quotation mark.
                saw_quote |= player.current().text().contains("''");
                for glyph in &player.current().glyphs {
                    let ch = glyph.character;
                    assert!(
                        ch == '\n' || font.glyphs.contains_key(&ch),
                        "child {actor} requested uncooked glyph {ch:?}"
                    );
                }
            }
            session.events.world.audio_commands.clear();
            if session.events.world.input_enabled {
                break;
            }
        }
        assert!(saw_dialogue, "child {actor} never opened dialogue");
        assert!(
            session.events.world.input_enabled,
            "child {actor} did not finish"
        );
    }
    assert!(saw_quote, "quoted conversation was not exercised");
}

#[test]
#[ignore = "requires locally cooked Asgard fields and menus; no devices"]
fn asgard_second_party_keeps_its_scripted_character_and_can_open_the_menu() {
    let key = common::original(211);
    let files = scene_files(&key);
    let assets = files.field(&key).unwrap();
    let data = Arc::new(SessionData::load(&files).unwrap());
    let mut party = new_party(&data, &[1, 2, 9, 4, 3, 5]);
    party.travel.saved_formation = party.formation.clone();
    let mut persistent = PersistentState {
        party: Some(party),
        ..Default::default()
    };
    for (address, value) in [(STORY_OFFSET, 4_000_000), (0x4c, 1), (0xe0, 3100)] {
        persistent
            .memory
            .write(address, symphonia_script::Width::S32, value)
            .unwrap();
    }
    for (index, id) in [1_u16, 2, 9, 4, 3, 5].into_iter().enumerate() {
        let slot = index % 3;
        for (offset, set) in [index >= 3, slot & 2 != 0, slot & 1 != 0]
            .into_iter()
            .enumerate()
        {
            if set {
                persistent.event_flags.insert(150 + id * 3 + offset as u16);
            }
        }
    }
    let mut field = enter_scene(
        &assets,
        FieldEntry {
            menu_data: data.rules.clone(),
            data: Some(data),
            text: Arc::new(resonance_content::session::GameText::load(&files).unwrap()),
            menu_files: files,
            persistent,
            position: [0., -1500., -100.],
            available_fields: common::library().catalogue().unwrap().clone(),
            ..Default::default()
        },
    );
    for tick in 0..7200 {
        field
            .step(FieldInput {
                pressed_buttons: Buttons::default().with(Button::Accept, tick % 2 == 0),
                held_buttons: Buttons::default().with(Button::Accept, true),
                ..Default::default()
            })
            .unwrap();
        if field.player_has_control() && field.story_progress().unwrap() == 4_000_000 {
            break;
        }
    }
    let memory = field.events.memory();
    assert_eq!(
        memory.read(0xe0, symphonia_script::Width::S32).unwrap(),
        3110
    );
    assert_eq!(field.events.world.controlled_actor, 4);
    field.hold(Idle, 60);
    run_steps!(|key|field.tap(key);
        [] field.events.world.controlled_actor => 4, "the script-selected Raine must remain playable";
        [] field.checkpoint().unwrap().camera.is_none(), "fixed camera is rebuilt by field setup";
        [OpenMenu] field.menu.is_some();
        [Cancel] field.menu.is_none();
        [] field.player_has_control();
        [] field.events.world.controlled_actor => 4, "closing an unchanged menu preserves Raine";
    );
}
