//! Original assets remain local. This is behavior evidence, not image/audio acceptance.
use resonance_events::input::{Button, Buttons};
#[path = "common/action.rs"]
mod action;
mod common;
use action::{Action, Action::*};
use common::{asset_root, cooked, scene_files};
use resonance_content::{field::FieldAssets, menu_data::MenuData, session::SessionData};
use resonance_events::{
    PersistentState,
    party::{Ailments, Party, Poison, StatBuff},
};
use resonance_game::field::{
    FieldCheckpoint, FieldEntry, FieldInput, FieldSession, PreparedProgram,
};
use std::sync::Arc;

fn session_data() -> Arc<SessionData> {
    Arc::new(SessionData::load(&menu_files()).unwrap())
}

fn character(id: u32) -> resonance_content::characters::Key {
    common::original(id)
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
fn fields(ids: &[u32]) -> resonance_content::field::document::Catalogue {
    common::library()
        .catalogue()
        .unwrap()
        .select(ids.iter().copied().map(common::original))
        .unwrap()
}
fn menu_files() -> Arc<resonance_content::prepared::Files> {
    scene_files(&common::original(340))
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

fn enter_scene(assets: &FieldAssets, entry: FieldEntry) -> FieldSession {
    let files = &entry.menu_files;
    let script = resonance_content::scenario::program(files, &assets.script).unwrap();
    FieldSession::enter_prepared(&PreparedProgram::new((*script).clone()), assets, entry).unwrap()
}
/// Start after the lesson; callers choose when initialization has reached their checkpoint.
fn classroom_entry(data: &Arc<SessionData>, party: Party, story: i32) -> FieldEntry {
    let mut entry = FieldEntry {
        data: Some(data.clone()),
        persistent: PersistentState {
            party: Some(party),
            ..Default::default()
        },
        position: [-52., -619., 0.],
        ..Default::default()
    };
    entry
        .persistent
        .memory
        .write(0x40, symphonia_script::Width::S32, story)
        .unwrap();
    entry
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

fn readable(page: &resonance_game::dialogue::DialoguePlayer) -> bool {
    !page.closed && !page.persistent && page.fully_revealed()
}

fn press(session: &mut FieldSession, input: impl Into<FieldInput>) {
    session.step(input.into()).unwrap();
    session.step(Default::default()).unwrap();
    settle_menu_motion(session);
}

fn checkpoint_menu(
    page: resonance_game::menu::Page,
    checkpoint: FieldCheckpoint,
    session: Arc<SessionData>,
) -> resonance_game::menu::Menu {
    use resonance_game::menu::{Menu, Resources};
    let mut menu = Menu::new(
        page,
        Some(resonance_game::Checkpoint::Field(checkpoint)),
        false,
    );
    menu.resources = Some(Arc::new(Resources {
        data: session.rules.clone().unwrap(),
        session,
        files: menu_files(),
    }));
    menu
}

fn menu_in_motion(menu: &resonance_game::menu::Menu) -> bool {
    use resonance_game::menu::Page;
    menu.main_animating()
        || match menu.page {
            Page::Items => {
                let items = &menu.inventory;
                items.page_closing
                    || items.page_fade != 0
                    || items.scroll != 0
                    || items.target_closing
                    || (matches!(
                        items.focus,
                        resonance_game::menu::items::Focus::Target
                            | resonance_game::menu::items::Focus::Transform(_)
                    ) && items.target_opacity != 255)
            }
            Page::Manual => menu.manual.page_closing || menu.manual.page_fade != 0,
            Page::Collection => menu.collection.page_closing || menu.collection.page_fade != 0,
            Page::WorldMap => {
                use resonance_game::menu::world_map::Focus;
                let map = &menu.world_map;
                map.page_closing
                    || map.page_fade != 0
                    || map.location_scroll != 0
                    || map.item_scroll != 0
                    || map.shops_opacity
                        != if map.focus == Focus::Locations {
                            0
                        } else {
                            255
                        }
                    || map.items_opacity != if map.focus == Focus::Items { 255 } else { 0 }
            }
            Page::Equip => menu.equipment.transition.animating() || menu.equipment.scroll != 0,
            Page::Status | Page::Titles => menu.status.animating(),
            Page::ExSkills => menu.ex_skills.animating(),
            Page::Cooking => menu.cooking.transition.animating() || menu.cooking.scroll != 0,
            Page::Strategy => menu.strategy.transition.animating() || menu.strategy.scroll != 0,
            Page::Customize => {
                menu.customize.transition.animating()
                    || menu.customize.scroll != 0
                    || menu.customize.color_scroll != 0
            }
            _ => false,
        }
}

fn press_menu(menu: &mut resonance_game::menu::Menu, input: FieldInput) -> Option<i16> {
    let cue = menu.step(input);
    for _ in 0..40 {
        menu.step(Default::default());
        if menu.closed || !menu_in_motion(menu) {
            return cue;
        }
    }
    panic!("menu transition did not finish");
}

fn settle_menu_motion(session: &mut FieldSession) {
    for _ in 0..40 {
        if session
            .menu
            .as_ref()
            .is_none_or(|menu| !menu_in_motion(menu))
        {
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
    use resonance_game::menu::{Menu, Page};
    let data = session_data();
    let menus: Arc<MenuData> = Arc::new(common::menu());
    let assets: FieldAssets = common::field(332);
    let enter = |mut entry: FieldEntry| {
        entry.menu_data = Some(menus.clone());
        entry.menu_files = scene_files(&assets.key);
        enter_scene(&assets, entry)
    };
    let mut party = Party::new(&data, Default::default()).unwrap();
    party.formation = formation(&[1, 2, 3]);
    let mut memory = symphonia_script_vm::Memory::default();
    memory
        .write(0x40, symphonia_script::Width::S32, 2500)
        .unwrap();
    let available_fields = fields(&[330, 332, 340]);
    let mut field = enter(FieldEntry {
        data: Some(data.clone()),
        persistent: PersistentState {
            memory,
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

    for key in [OpenMenu, Down, Down, Down, Accept] {
        press(&mut field, key);
    }
    assert_eq!(field.menu.as_ref().unwrap().page, Page::Party);
    assert_eq!(
        field.events.world.party.as_ref().unwrap().field_leader,
        Some(character(2))
    );
    assert_eq!(
        field.events.world.controlled_actor, 1,
        "the field stays frozen until menu close"
    );
    for key in [OpenMenu, Up, Accept, OpenMenu, Down, Cancel] {
        press(&mut field, key);
    }
    assert_eq!(
        field.events.world.party.as_ref().unwrap().formation,
        formation(&[2, 1, 3])
    );
    assert_eq!(
        field.events.world.party.as_ref().unwrap().field_leader,
        Some(character(2))
    );
    assert!(field.menu.as_ref().unwrap().swap_character.is_none());
    for key in [Down, Accept, Cancel, Cancel] {
        press(&mut field, key);
    }
    assert!(field.menu.is_none());
    assert_eq!(field.events.world.controlled_actor, 3);
    assert!(!field.events.world.actors[&1].visible);
    assert_eq!(field.events.world.actors[&3].character, Some(character(3)));
    assert_eq!(
        field.events.world.actors[&3].model_resource(),
        Some(
            field
                .events
                .resources()
                .costume_model(
                    &field
                        .events
                        .world
                        .party
                        .as_ref()
                        .unwrap()
                        .member(&character(3))
                        .unwrap()
                        .costume
                )
                .unwrap()
        )
    );
    let checkpoint = field.checkpoint().unwrap();
    assert_eq!(checkpoint.position, [1968., 1005., 0.]);
    assert_eq!(checkpoint.heading, 276.);
    let checkpoint: FieldCheckpoint = roundtrip(&checkpoint);
    let mut restored = enter(
        checkpoint
            .clone()
            .entry(&assets, data.clone(), fields(&[330, 332, 340]))
            .unwrap(),
    );
    advance_to(&mut restored, |f| f.checkpoint().is_ok(), |_, _| false);
    assert_eq!(restored.events.world.controlled_actor, 3);
    assert_eq!(
        restored.checkpoint().unwrap().progress.party.formation,
        formation(&[2, 1, 3])
    );
    assert_eq!(
        restored.checkpoint().unwrap().progress.party.field_leader,
        Some(character(3))
    );
    assert_eq!(
        restored
            .events
            .world
            .field_camera
            .as_ref()
            .unwrap()
            .current()
            .actor,
        3
    );

    // Loading an incapacitated leader selects the first mobile member, even
    // when manual selection is locked. Revival does not undo that selection.
    let mut knocked_out_save = restored.checkpoint().unwrap();
    let party = &mut knocked_out_save.progress.party;
    party.leader_locked = true;
    party.members[2].hp = 0;
    party.members[1].ailments.petrified = true;
    let mut restored = enter(
        knocked_out_save
            .entry(&assets, data.clone(), fields(&[330, 332, 340]))
            .unwrap(),
    );
    advance_to(&mut restored, |f| f.checkpoint().is_ok(), |_, _| false);
    restored.step(Default::default()).unwrap();
    assert_eq!(restored.events.world.controlled_actor, 1);
    let saved = restored.checkpoint().unwrap();
    assert_eq!(saved.progress.party.field_leader, Some(character(1)));
    assert_eq!(saved.position, checkpoint.position);
    assert_eq!(saved.heading, checkpoint.heading);
    assert_eq!(
        restored
            .events
            .world
            .field_camera
            .as_ref()
            .unwrap()
            .current()
            .actor,
        1
    );
    let party = restored.events.world.party.as_mut().unwrap();
    party.members[2].hp = 1;
    restored.step(Default::default()).unwrap();
    assert_eq!(restored.events.world.controlled_actor, 1);
    // If nobody can lead, keep the current actor rather than inventing one.
    let party = restored.events.world.party.as_mut().unwrap();
    for member in &mut party.members {
        member.ailments.petrified = true;
    }
    restored.step(Default::default()).unwrap();
    assert_eq!(restored.events.world.controlled_actor, 1);

    // Reserve members scroll independently of the battle's four active slots.
    let mut menu = Menu::new(
        Page::Party,
        Some(resonance_game::Checkpoint::Field(checkpoint)),
        false,
    );
    let party = &mut menu.checkpoint.as_mut().unwrap().progress_mut().party;
    party.formation = (1..=8).map(character).collect();
    party.validate(&data).unwrap();
    let press = |menu: &mut Menu, action: Action| {
        let cue = menu.step(action.input());
        menu.step(Default::default());
        cue
    };
    assert_eq!(press(&mut menu, Next), Some(0x26));
    assert_eq!((menu.character, menu.first_character), (4, 4));
    for _ in 0..4 {
        press(&mut menu, Down);
    }
    assert_eq!(menu.character, 7);
    for key in [OpenMenu, Previous, OpenMenu] {
        press(&mut menu, key);
    }
    let party = &mut menu.checkpoint.as_mut().unwrap().progress_mut().party;
    assert_eq!(party.formation, formation(&[1, 2, 3, 8, 5, 6, 7, 4]));
    assert_eq!(party.field_leader, Some(character(3)));
    party.leader_locked = true;
    assert_eq!(press(&mut menu, Accept), Some(4));
    let party = &mut menu.checkpoint.as_mut().unwrap().progress_mut().party;
    party.leader_locked = false;
    for (hp, petrified) in [(0, false), (1, true)] {
        let member = &mut menu
            .checkpoint
            .as_mut()
            .unwrap()
            .progress_mut()
            .party
            .members[7];
        member.hp = hp;
        member.ailments.petrified = petrified;
        assert_eq!(press(&mut menu, Accept), Some(4));
        let party = &menu.checkpoint.as_ref().unwrap().progress().party;
        assert_eq!(party.field_leader, Some(character(3)));
    }
}

#[test]
#[ignore = "requires locally imported Steam menus/classroom; no devices"]
fn customization_drafts_commit_and_confirm_destructive_changes() {
    use resonance_content::{
        arte::elemental,
        menu_data::{self, CUSTOMIZE_PATH},
    };
    use resonance_events::party::TechniqueShortcut;
    use resonance_game::menu::{Menu, Page, customize::Focus};
    // Dedicated display tests cover Keep/Revert. Accept previews here while
    // exercising gameplay preferences and destructive-change confirmations.
    fn press(session: &mut FieldSession, action: Action) {
        crate::press(session, action);
        if session
            .menu
            .as_ref()
            .is_some_and(|menu| matches!(menu.customize.focus, Focus::DisplayConfirmation { .. }))
        {
            crate::press(session, Accept);
        }
    }
    let data = session_data();
    let options = cooked::<resonance_content::options::Document>(CUSTOMIZE_PATH);
    let defaults = options.validated_defaults().unwrap();
    let mut party = Party::new(&data, Default::default()).unwrap();
    party.settings.preferences.message_speed = 5;
    let original = party.settings.preferences.clone();
    let mut session = classroom(classroom_entry(&data, party, 2000));
    advance_to(&mut session, |s| s.checkpoint().is_ok(), |_, _| false);

    for key in [OpenMenu, Left, Accept, Down, Down, Accept] {
        press(&mut session, key);
    }
    let menu = session.menu.as_ref().unwrap();
    assert_eq!(menu.page, Page::Customize);
    assert_eq!(menu.customize.draft, original);
    assert_eq!(menu.customize_data().unwrap().defaults, defaults);
    for key in [Right, Up, Accept] {
        press(&mut session, key);
    }
    assert_eq!(
        session.menu.as_ref().unwrap().customize.draft,
        original,
        "Cancel discards edits and stays in Customize"
    );
    for key in [
        Down, Right, Down, Right, Down, Right, Down, Left, Down, Accept, Accept, Right, Cancel,
        Down, Accept, Left, Down, Left, Down, Left, Down, Down, Down, Right, Cancel, Down, Accept,
        Right, Cancel, Down, Right, Down, Right, Down, Right, Down, Right, Down, Right, Down,
        Right, Down, Right,
    ] {
        press(&mut session, key);
    }
    let menu = session.menu.as_ref().unwrap();
    assert_eq!(menu.customize.focus, Focus::Options);
    assert_eq!(
        menu.customize.draft.display_mode,
        resonance_content::menu_data::DisplayMode::Borderless
    );
    for key in [Left, Right] {
        press(&mut session, key);
    }
    // Navigate through the display options, including the high-FPS row after VSync.
    for row in [
        menu_data::VSYNC_OPTION,
        menu_data::FLEXIBLE_BATTLE_PARTY_OPTION,
        menu_data::COMBINED_BATTLES_OPTION,
        menu_data::LEARN_ELEMENTAL_ARTES_OPTION,
        menu_data::LEARN_BOTH_ARTE_PATHS_OPTION,
    ] {
        for _ in session.menu.as_ref().unwrap().customize.row..row {
            press(&mut session, Down);
        }
        assert_eq!(session.menu.as_ref().unwrap().customize.row, row);
        if row != menu_data::VSYNC_OPTION {
            press(&mut session, Left);
        }
    }
    let expected = session.menu.as_ref().unwrap().customize.draft.clone();
    assert_eq!(
        expected.experimental_high_fps,
        original.experimental_high_fps
    );
    assert!(expected.flexible_battle_party);
    assert!(expected.combined_battles);
    assert!(expected.learn_elemental_artes);
    assert!(expected.learn_both_arte_paths);
    expected.validate().unwrap();
    assert_eq!(expected.message_speed, 6);
    assert_eq!(expected.battle_rank, 1);
    assert_eq!((expected.window, expected.background), (2, 4));
    assert_eq!(expected.colors.menu, [144, 96, 72, 224]);
    assert_eq!(expected.volumes.channels(), [120, 120, 120, 127, 127]);
    assert_eq!(expected.keymap, original.keymap);
    assert!(
        !expected.stereo
            && !expected.skit_notifications
            && !expected.movie_subtitles
            && !expected.event_voiceover
            && !expected.battle_voiceover
            && !expected.rumble
            && !expected.battle_auto_zoom
    );
    assert_eq!(
        expected.display_mode,
        resonance_content::menu_data::DisplayMode::Borderless
    );
    let settings = &session.events.world.party.as_ref().unwrap().settings;
    assert_eq!(
        settings.preferences, original,
        "edits remain a draft until B exits"
    );
    press(&mut session, Cancel);
    assert_eq!(session.menu.as_ref().unwrap().page, Page::Main);
    let settings = &session.events.world.party.as_ref().unwrap().settings;
    assert_eq!(settings.preferences, expected);
    assert_eq!(settings.battle_controls, [1, 2, 2, 2]);
    let mut learned = session.events.world.party.as_ref().unwrap().clone();
    let menus = common::menu();
    let mut variants = Vec::new();
    let mut opposite_artes = Vec::new();
    for (index, member) in learned.members.iter_mut().enumerate() {
        let definition = &data.characters[&member.character];
        for id in &definition.allowed_techniques {
            if menus.techniques[id].elemental {
                member.techniques.insert(id.clone());
                member
                    .technique_uses
                    .insert(id.clone(), elemental::LEARNING_USES);
                member.shortcuts[0] = Some(id.clone());
                variants.push((index, id.clone()));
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
            member.shortcuts[1] = Some(id.clone());
            opposite_artes.push((index, id.clone()));
        }
        member.assist_shortcuts[0] = Some(TechniqueShortcut {
            character: character(1),
            technique: arte(elemental::LIGHTNING_TIGER.into()),
        });
    }
    let opposite_owner = learned.members[opposite_artes[0].0].character.clone();
    for member in &mut learned.members {
        member.assist_shortcuts[1] = Some(TechniqueShortcut {
            character: opposite_owner.clone(),
            technique: opposite_artes[0].1.clone(),
        });
    }
    assert!(variants.iter().any(|(member, _)| {
        !learned
            .formation
            .contains(&learned.members[*member].character)
    }));
    let saved: Party = roundtrip(&learned);
    saved.validate(&data).unwrap();
    assert!(saved.settings.preferences.learn_both_arte_paths);
    assert!(
        variants
            .iter()
            .all(|(member, id)| saved.members[*member].techniques.contains(id))
    );
    session.events.world.party = Some(learned.clone());
    let menu = session.menu.as_mut().unwrap();
    menu.checkpoint.as_mut().unwrap().progress_mut().party = learned;
    // Restore defaults in the draft, then cancel that reset before committing.
    for key in [Accept, Down, Down, Accept, Up, Right, Accept] {
        press(&mut session, key);
    }
    assert_eq!(session.menu.as_ref().unwrap().customize.draft, defaults);
    press(&mut session, Cancel);
    assert_eq!(
        session.menu.as_ref().unwrap().customize.focus,
        Focus::ForgetArtes { yes: false },
        "restoring defaults must also confirm before forgetting"
    );
    assert_eq!(
        session
            .menu
            .as_ref()
            .unwrap()
            .customize
            .forget_confirmation_key(),
        Some("forget_artes")
    );
    press(&mut session, Accept);
    let menu = session.menu.as_ref().unwrap();
    assert_eq!(menu.customize.focus, Focus::Options);
    assert!(menu.customize.draft.learn_elemental_artes);
    assert!(menu.customize.draft.learn_both_arte_paths);
    let party = session.events.world.party.as_ref().unwrap();
    assert!(party.settings.preferences.learn_elemental_artes);
    assert!(
        variants
            .iter()
            .all(|(member, id)| party.members[*member].techniques.contains(id))
    );
    assert!(
        opposite_artes
            .iter()
            .all(|(member, id)| party.members[*member].techniques.contains(id))
    );
    assert!(
        party
            .members
            .iter()
            .all(|member| member.assist_shortcuts[0].is_some())
    );
    for key in [Left, Accept, Cancel] {
        press(&mut session, key);
    }
    for key in [Accept, Down, Down, Accept] {
        press(&mut session, key);
    }
    let state = &mut session.menu.as_mut().unwrap().customize;
    state.draft.learn_elemental_artes = false;
    state.draft.learn_both_arte_paths = false;
    press(&mut session, Cancel);
    assert_eq!(
        session.menu.as_ref().unwrap().customize.focus,
        Focus::ForgetArtes { yes: false }
    );
    press(&mut session, Cancel);
    let state = &mut session.menu.as_mut().unwrap().customize;
    assert!(state.draft.learn_elemental_artes);
    assert!(state.draft.learn_both_arte_paths);
    state.draft.learn_elemental_artes = false;
    state.draft.learn_both_arte_paths = false;
    for key in [Cancel, Up, Accept] {
        press(&mut session, key);
    }
    assert_eq!(session.menu.as_ref().unwrap().page, Page::Main);
    let party = session.events.world.party.as_ref().unwrap();
    assert!(!party.settings.preferences.learn_elemental_artes);
    assert!(!party.settings.preferences.learn_both_arte_paths);
    for (member, id) in &variants {
        assert!(!party.members[*member].techniques.contains(id));
        assert!(!party.members[*member].shortcuts.contains(&Some(id.clone())));
        assert_eq!(
            party.members[*member].technique_uses[id],
            elemental::LEARNING_USES
        );
    }
    for (member, id) in &opposite_artes {
        assert!(!party.members[*member].techniques.contains(id));
        assert!(!party.members[*member].shortcuts.contains(&Some(id.clone())));
        assert_eq!(party.members[*member].technique_uses[id], 50);
    }
    assert!(
        party
            .members
            .iter()
            .all(|member| member.assist_shortcuts == std::array::from_fn(|_| None))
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
    press_menu(&mut title, Default::default());
    title.customize.draft.learn_both_arte_paths = false;
    press_menu(&mut title, Cancel.input());
    assert_eq!(
        title.customize.forget_confirmation_key(),
        Some("forget_arte_paths")
    );
    press_menu(&mut title, Cancel.input());
    assert!(title.customize.draft.learn_both_arte_paths);
    title.customize.draft.learn_elemental_artes = false;
    press_menu(&mut title, Cancel.input());
    assert_eq!(title.customize.focus, Focus::ForgetArtes { yes: false });
    press_menu(&mut title, Cancel.input());
    assert!(title.customize.draft.learn_elemental_artes);
    assert!(!title.closed);
    title.customize.draft.learn_elemental_artes = false;
    for key in [Cancel, Up, Accept] {
        press_menu(&mut title, key.input());
    }
    assert!(title.closed);
    assert!(!title.customize.draft.learn_elemental_artes);
    assert!(title.customize.draft.learn_both_arte_paths);
}

#[test]
#[ignore = "requires locally cooked GQSEAF recipes; no devices"]
fn rested_luck_survives_save_and_improves_cooking_odds() {
    let data: SessionData = common::session();
    let menus: MenuData = common::menu();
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
    let data = session_data();
    let menus: MenuData = common::menu();
    menus.validate().unwrap();
    let mut party = Party::new(&data, Default::default()).unwrap();
    party.formation = formation(&[1, 2, 3]);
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
    let saved = serde_json::to_value(&party).unwrap();
    assert_eq!(
        party
            .cook(&menus, || panic!("full party drew RNG"))
            .unwrap_err(),
        CookingError::Full
    );
    assert_eq!(serde_json::to_value(&party).unwrap(), saved);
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
    assert_eq!(
        bonus.cook(&menus, || 0).unwrap().effects[&MealEffect::HpRecovery],
        12
    );
    bonus.cooking.full = false;
    bonus.formation = formation(&[1, 2]);
    assert_eq!(
        bonus.cook(&menus, || 0).unwrap().effects[&MealEffect::HpRecovery],
        7
    );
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
    let layer = tempfile::tempdir().unwrap();
    let extra = resonance_content::cooking::Key::new("cooking/recipes/sign-bit-fixture").unwrap();
    common::write_mod(
        layer.path(),
        &extra.entry_path(),
        common::library()
            .catalogue::<resonance_content::cooking::Recipe>()
            .unwrap()
            .get(&recipe(0))
            .unwrap(),
    )
    .unwrap();
    let mut bindings:std::collections::BTreeMap<_,_>=common::library().document::<resonance_content::resources::NativeBindings<resonance_content::cooking::Recipe>>("bindings/recipes.jsonc").unwrap().iter().map(|(id,key)|(id,key.clone())).collect();
    bindings.insert(31, extra.clone());
    common::write_mod(layer.path(), "bindings/recipes.jsonc", &bindings).unwrap();
    let library = resonance_content::library::Library::open(
        &asset_root(),
        &[resonance_content::library::Mod {
            name: "sign-bit".into(),
            root: layer.path().into(),
        }],
    )
    .unwrap();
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
    use resonance_game::menu::{
        Page,
        cooking::{Content, Focus, Notice},
    };
    let data = session_data();
    let mut party = Party::new(&data, Default::default()).unwrap();
    party.formation = formation(&[1, 2, 3]);
    party.change_item(&data, &item(121), 3).unwrap();
    let mut session = classroom(classroom_entry(&data, party, 2000));
    advance_to(&mut session, |s| s.checkpoint().is_ok(), |_, _| false);

    for key in [OpenMenu, Right, Right, Right, Down, Accept, Accept, Right] {
        press(&mut session, key);
    }
    assert_eq!(
        session.menu.as_ref().unwrap().cooking_selection(),
        (character(2), Some(recipe(0)))
    );
    for key in [Up, Down] {
        press(&mut session, key);
    }
    assert_eq!(
        session.menu.as_ref().unwrap().cooking_selection(),
        (character(2), Some(recipe(0)))
    );
    press(&mut session, Cancel);
    assert_eq!(
        session.menu.as_ref().unwrap().cooking_selection(),
        (character(1), Some(recipe(0)))
    );
    for key in [Accept, Right, Accept] {
        press(&mut session, key);
    }
    assert_eq!(
        session.events.world.party.as_ref().unwrap().cooking.chef,
        character(2)
    );
    for key in [Down, Accept, Right, Accept] {
        press(&mut session, key);
    }
    let popup = session
        .menu
        .as_ref()
        .unwrap()
        .cooking
        .popup
        .as_ref()
        .unwrap();
    assert!(matches!(
        popup.content,
        Content::Notice(Notice::UnknownRecipe)
    ));
    press(&mut session, Cancel);
    assert_eq!(session.menu.as_ref().unwrap().cooking.focus, Focus::Recipes);
    press(&mut session, Next);
    assert_eq!(session.menu.as_ref().unwrap().cooking.first, 14);
    press(&mut session, Previous);
    press(&mut session, Up);
    assert_eq!(session.menu.as_ref().unwrap().cooking.recipe, 1);
    press(&mut session, Cancel);
    let menu = session.menu.as_ref().unwrap();
    let mut expected = menu.checkpoint.as_ref().unwrap().progress().clone();
    let meal = expected
        .cook(&menu.resources.as_ref().unwrap().data)
        .unwrap();
    // Effects may advance while the menu is open. Committing a meal must not
    // restore the field generator captured when the menu opened.
    session.events.world.random();
    let field_random = session.events.world.random_state;
    press(&mut session, Alternate);
    assert_eq!(session.events.world.random_state, field_random);
    assert_eq!(
        session.events.world.gameplay_random,
        expected.gameplay_random
    );
    assert_eq!(
        serde_json::to_value(&session.events.world.party).unwrap(),
        serde_json::to_value(&expected.party).unwrap()
    );
    let menu = session.menu.as_ref().unwrap();
    let Content::Meal(displayed) = &menu.cooking.popup.as_ref().unwrap().content else {
        panic!("missing result")
    };
    assert_eq!(
        serde_json::to_value(displayed).unwrap(),
        serde_json::to_value(meal).unwrap()
    );
    press(&mut session, Accept);
    press(&mut session, Alternate);
    let popup = session
        .menu
        .as_ref()
        .unwrap()
        .cooking
        .popup
        .as_ref()
        .unwrap();
    assert!(matches!(popup.content, Content::Notice(Notice::Full)));
    assert_eq!(session.events.world.random_state, field_random);
    assert_eq!(
        session.events.world.gameplay_random,
        expected.gameplay_random
    );
    for key in [Accept, Cancel] {
        press(&mut session, key);
    }
    assert_eq!(session.menu.as_ref().unwrap().page, Page::Main);
    press(&mut session, Accept);
    assert_eq!(session.menu.as_ref().unwrap().page, Page::Cooking);
    assert!(session.menu.as_ref().unwrap().cooking.choose_recipe);
    press(&mut session, Cancel);
    session.step(Cancel.input()).unwrap();
    settle_menu_motion(&mut session);
    let saved = session.checkpoint().unwrap();
    let loaded: FieldCheckpoint = roundtrip(&saved);
    assert_eq!(loaded.progress.random_state, field_random);
    assert_eq!(loaded.progress.gameplay_random, expected.gameplay_random);
    assert_eq!(
        serde_json::to_value(&loaded.progress.party).unwrap(),
        serde_json::to_value(expected.party).unwrap()
    );
    let (world, _) = loaded.progress.into_state(&data).unwrap().into_world();
    assert_eq!(world.gameplay_random, expected.gameplay_random);
}

#[test]
#[ignore = "requires locally cooked Steam synopsis/classroom; no devices"]
fn synopsis_script_records_variants_paging_and_saved_metadata() {
    use resonance_content::menu_data::SYNOPSIS_TEXT_ROWS;
    use resonance_events::{EventRuntime, GameWorld, ResourceLibrary};
    use resonance_game::menu::Page;
    use symphonia_script::{NativeCall, Width};
    let data: Arc<SessionData> = session_data();
    let mut party = Party::new(&data, Default::default()).unwrap();
    party.formation = formation(&[1, 2, 3]);
    let level = party.members[0].level;
    // Use the actual native ABI, including overwriting and hiding an entry.
    let edits = (0..26).map(|id| (id, 1)).chain([(1, 0), (4, 2), (25, 3)]);
    let program =
        native_calls(edits.map(|(id, value)| (NativeCall::SetSynopsisRecord, [id, value, 7])));
    let mut memory = symphonia_script_vm::Memory::default();
    memory.write(0x40, Width::S32, 2000).unwrap();
    let mut world = GameWorld::default();
    world.party = Some(party);
    world.tick = 101;
    world.calendar_time = Some(1_700_000_000);
    let resources = ResourceLibrary {
        library: Some(common::library()),
        ..Default::default()
    };
    let mut events = EventRuntime::with_state(program, Arc::new(resources), world, memory).unwrap();
    let record = &events.world.event_records[&4];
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
    let press = |session: &mut FieldSession, action: Action| {
        session.step(action.input()).unwrap();
        session.step(Default::default()).unwrap();
        settle_menu_motion(session);
        for _ in 0..13 {
            let Some(menu) = &session.menu else { break };
            let state = &menu.synopsis;
            if menu.page != Page::Synopsis
                || state.list_scroll == 0
                    && state.text_scroll == 0
                    && state.transition.page_fade == 0
                    && !state.transition.page_closing
                    && !state.text_closing
                    && (!state.reading || state.text_opacity == 255)
            {
                break;
            }
            session.step(Default::default()).unwrap();
        }
        settle_menu_motion(session);
    };
    for key in [OpenMenu, Right, Right, Right, Right, Accept] {
        press(&mut session, key);
    }
    let menu = session.menu.as_ref().unwrap();
    assert_eq!(menu.page, Page::Synopsis);
    assert_eq!(menu.synopsis_records().len(), 25);
    assert!(!menu.synopsis_records().contains(&1));
    assert_eq!(
        menu.synopsis_entry().unwrap().1.level,
        Some(level),
        "journal level followed the current party level"
    );
    session.step(Accept.input()).unwrap();
    session.step(Next.input()).unwrap();
    assert_eq!(session.menu.as_ref().unwrap().synopsis.line, 0);
    assert_eq!(session.menu.as_ref().unwrap().synopsis.text_opacity, 21);
    press(&mut session, Idle);
    press(&mut session, Next);
    assert_eq!(session.menu.as_ref().unwrap().synopsis.line, 13);
    press(&mut session, Next);
    assert_eq!(session.menu.as_ref().unwrap().synopsis.line, 13);
    for key in [Up, Previous] {
        press(&mut session, key);
    }
    assert_eq!(session.menu.as_ref().unwrap().synopsis.line, 0);
    for key in [Cancel, Next] {
        press(&mut session, key);
    }
    assert_eq!(
        (
            session.menu.as_ref().unwrap().synopsis.row,
            session.menu.as_ref().unwrap().synopsis.first
        ),
        (12, 12)
    );
    for key in [Next, Next] {
        press(&mut session, key);
    }
    assert_eq!(session.menu.as_ref().unwrap().synopsis.row, 24);
    for key in [Previous, Previous, Down, Down, Down, Accept] {
        press(&mut session, key);
    }
    let menu = session.menu.as_ref().unwrap();
    assert_eq!(menu.synopsis_records()[menu.synopsis.row], 4);
    let (entry, record) = menu.synopsis_entry().unwrap();
    assert_eq!(record.value, 2);
    assert_eq!(entry.lines(record.value), entry.updates[&2].as_slice());
    assert!((1..=SYNOPSIS_TEXT_ROWS).contains(&entry.lines(1).len()));
    assert!(entry.lines(record.value).len() > SYNOPSIS_TEXT_ROWS);
    press(&mut session, Next);
    assert_eq!(
        session.menu.as_ref().unwrap().synopsis.line,
        SYNOPSIS_TEXT_ROWS
    );
    assert_eq!(
        session.events.tick(),
        tick,
        "reading the journal advanced the field"
    );
    press(&mut session, Cancel);
    let state = &session.menu.as_ref().unwrap().synopsis;
    let selection = (state.row, state.first);
    for key in [Cancel, Accept] {
        press(&mut session, key);
    }
    let state = &session.menu.as_ref().unwrap().synopsis;
    assert_eq!((state.row, state.first), selection);
    for key in [Cancel, Cancel] {
        press(&mut session, key);
    }
    let saved = session.checkpoint().unwrap();
    let record = &saved.progress.event_records[&4];
    assert_eq!(
        (record.level, record.recorded_at, record.tick),
        (Some(level), Some(1_700_000_000), 101)
    );
    let assets: FieldAssets = common::field(340);
    let restored = classroom(saved.entry(&assets, data, fields(&[340])).unwrap());
    assert_eq!(
        restored.events.world.event_records[&4].recorded_at,
        Some(1_700_000_000)
    );
}

#[test]
#[ignore = "requires locally cooked GQSEAF strategy/classroom; no devices"]
fn strategy_edit_pauses_the_field_and_survives_reload() {
    use resonance_game::menu::Page;
    let data: Arc<SessionData> = session_data();
    let menus: MenuData = common::menu();
    let mut party = Party::new(&data, Default::default()).unwrap();
    party.set_strategy(&menus.strategy, 0, 0, 1, None).unwrap();
    let mut session = classroom(classroom_entry(&data, party, 2000));
    advance_to(&mut session, FieldSession::player_has_control, |_, _| false);
    let tick = session.events.world.tick;
    for key in [OpenMenu, Right, Right, Accept, Accept, Accept, Down, Accept] {
        press(&mut session, key);
        advance_to(
            &mut session,
            |s| {
                s.menu.as_ref().is_none_or(|menu| {
                    menu.page != Page::Strategy || !menu.strategy.transition.animating()
                })
            },
            |_, _| false,
        );
    }
    assert_eq!(session.menu.as_ref().unwrap().page, Page::Strategy);
    assert_eq!(
        session.events.world.party.as_ref().unwrap().members[0].strategy[0],
        2
    );
    assert_eq!(
        session.events.world.tick, tick,
        "Strategy advanced the field"
    );
    for key in [Cancel, Cancel, Cancel] {
        press(&mut session, key);
        advance_to(
            &mut session,
            |s| {
                s.menu.as_ref().is_none_or(|menu| {
                    menu.page != Page::Strategy || !menu.strategy.transition.animating()
                })
            },
            |_, _| false,
        );
    }
    assert!(session.player_has_control());
    let saved = roundtrip::<FieldCheckpoint>(&session.checkpoint().unwrap());
    let assets: FieldAssets = common::field(340);
    let loaded = classroom(saved.entry(&assets, data.clone(), fields(&[340])).unwrap());
    let party = loaded.events.world.party.as_ref().unwrap();
    party.validate(&data).unwrap();
    assert_eq!(party.members[0].strategy[0], 2);
}

#[test]
#[ignore = "requires locally cooked GQSEAF techniques/classroom; no devices"]
fn technique_actions_shortcuts_and_ai_settings_survive_reload() {
    use resonance_content::input::{ArteBinding, InputChord, PhysicalInput};
    use resonance_events::party::TechniqueShortcut;
    use resonance_game::menu::{Menu, Page, techniques::Focus};
    let data = session_data();
    let menus: MenuData = common::menu();
    menus.validate().unwrap();
    let mut party = Party::new(&data, Default::default()).unwrap();
    party.formation = formation(&[1, 2, 3, 4]);
    let learn = |party: &mut Party, member: usize, techniques: &[u16]| {
        party.members[member]
            .techniques
            .extend(techniques.iter().map(|id| arte(u32::from(*id))));
    };
    learn(&mut party, 0, &[1, 2, 3]);
    party.members[0].shortcuts[0] = Some(arte(1));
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
    party.forget_technique(&menus, 0, &arte(2)).unwrap();
    party.assign_technique(0, 4, shortcut(1, 35)).unwrap();
    learn(&mut party, 3, &[98, 101, 121]);
    party.members[3].base_stats[1] = 100;
    party.members[3].tp = 100;
    party.formation = formation(&[1, 2, 3]);
    party.validate(&data).unwrap();
    let mut session = classroom(classroom_entry(&data, party, 2000));
    advance_to(&mut session, FieldSession::player_has_control, |_, _| false);
    let tick = session.events.world.tick;
    let accept = Accept.input();
    let cancel = Cancel.input();
    let menu_key = OpenMenu.input();
    press(&mut session, menu_key);
    press(&mut session, accept);
    press(&mut session, accept);
    assert_eq!(session.menu.as_ref().unwrap().page, Page::Tech);
    assert_eq!(
        session.menu.as_ref().unwrap().tech.focus,
        Focus::List,
        "the Artes page opens on the arte list"
    );
    // The cursor starts on the first row after opening or changing character.
    let select = |session: &mut FieldSession, character: usize, technique: u16| {
        let row = session
            .menu
            .as_ref()
            .unwrap()
            .technique_list()
            .iter()
            .position(|&id| id == ui_arte(&menus, technique.into()))
            .unwrap();
        for _ in 0..row {
            press(session, Down.input());
        }
        assert_eq!(
            session.menu.as_ref().unwrap().selected_technique(),
            shortcut(character, technique)
        );
    };
    // Confirm records one combo for the highlighted arte.
    select(&mut session, 0, 1);
    press(&mut session, accept);
    let combo = PhysicalInput::Key("F11".into());
    let menu = session.menu.as_mut().unwrap();
    assert!(menu.tech.capture.is_some());
    assert_eq!(menu.tech.binding_technique, Some(arte(1)));
    assert!(menu.capture_physical(&Default::default()));
    assert!(menu.capture_physical(&[combo.clone()].into()));
    assert!(menu.capture_physical(&Default::default()));
    assert!(menu.tech.capture.is_none());
    assert_eq!(
        menu.tech.binding_message.as_deref(),
        Some("Combo assigned.")
    );
    assert_eq!(menu.tech.focus, Focus::List);
    press(&mut session, Idle.input());
    let binding = ArteBinding {
        technique: arte(1),
        chord: InputChord(vec![combo]),
    };
    assert_eq!(
        session.events.world.party.as_ref().unwrap().members[0].arte_bindings,
        std::slice::from_ref(&binding)
    );
    press(&mut session, Next.input());
    let menu = session.menu.as_ref().unwrap();
    assert_eq!((menu.character, menu.tech.focus), (1, Focus::List));
    // Guard toggles AI use of the highlighted arte.
    select(&mut session, 1, 35);
    press(&mut session, Alternate.input());
    assert!(
        session.events.world.party.as_ref().unwrap().members[1]
            .disabled_techniques
            .contains(&arte(35))
    );
    press(&mut session, cancel);
    assert_eq!(session.menu.as_ref().unwrap().tech.focus, Focus::Character);
    press(&mut session, Up.input());
    press(&mut session, Left.input());
    assert_eq!(
        session
            .events
            .world
            .party
            .as_ref()
            .unwrap()
            .settings
            .battle_controls[1],
        1
    );
    assert_eq!(
        session.events.world.tick, tick,
        "Tech menu advanced the field"
    );
    // The control row returns to the header, which returns to the main menu.
    press(&mut session, cancel);
    assert_eq!(session.menu.as_ref().unwrap().tech.focus, Focus::Character);
    press(&mut session, cancel);
    assert_eq!(session.menu.as_ref().unwrap().page, Page::Main);
    press(&mut session, cancel);
    settle_menu_motion(&mut session);
    assert!(session.player_has_control());
    let saved = session.checkpoint().unwrap();
    let saved = roundtrip::<FieldCheckpoint>(&saved);
    let assets: FieldAssets = common::field(340);
    let loaded = classroom(saved.entry(&assets, data.clone(), fields(&[340])).unwrap());
    let party = loaded.events.world.party.as_ref().unwrap();
    party.validate(&data).unwrap();
    assert_eq!(party.members[0].shortcuts[0], Some(arte(1)));
    assert_eq!(
        party.members[0].arte_bindings,
        std::slice::from_ref(&binding)
    );
    assert!(party.members[1].disabled_techniques.contains(&arte(35)));
    assert_eq!(party.settings.battle_controls[1], 1);
    assert_eq!(party.members[0].technique_uses[&arte(2)], 500);

    assert!(!party.members[0].techniques.contains(&arte(2)));
    assert_eq!(party.members[0].assist_shortcuts[0], shortcut(1, 35));

    let mut checkpoint = session.checkpoint().unwrap();
    let party = &mut checkpoint.progress.party;
    party.formation.push(character(4));
    party.members[0].hp = 1;
    party.members[1].hp = 0;
    party.members[3].equipment[3] = None;
    party.members[3].tp = 56;
    let mut menu = checkpoint_menu(Page::Tech, checkpoint, data);
    menu.tech.character = 3;
    menu.tech.focus = Focus::List;
    let press_menu = |menu: &mut Menu, input| {
        let cue = menu.step(input);
        menu.step(Default::default());
        for _ in 0..40 {
            if !menu_in_motion(menu) {
                break;
            }
            menu.step(Default::default());
        }
        assert!(!menu_in_motion(menu), "menu transition did not finish");
        cue
    };
    // Menu executes the highlighted arte.
    let healing = menu.selected_technique().unwrap();
    assert_eq!(menu.step(menu_key), Some(2));
    assert_eq!(menu.tech_description(), None);
    assert_eq!(menu.selected_technique(), Some(healing.clone()));
    assert_eq!((menu.tech.focus, menu.tech.target), (Focus::Target, 0));
    assert_eq!(press_menu(&mut menu, Up.input()), None);
    assert_eq!(press_menu(&mut menu, accept), Some(104));
    press_menu(&mut menu, Down.input());
    assert_eq!(press_menu(&mut menu, accept), Some(4));
    press_menu(&mut menu, cancel);
    assert_eq!(menu.tech_description(), Some(healing));
    menu.tech.row = menu
        .technique_list()
        .iter()
        .position(|&id| menu.resources.as_ref().unwrap().data.arte_ui_key(id) == Some(&arte(121)))
        .unwrap();
    press_menu(&mut menu, menu_key);
    assert_eq!((menu.tech.focus, menu.tech.target), (Focus::Target, 1));
    assert_eq!(press_menu(&mut menu, accept), Some(132));
    assert_eq!(menu.tech.focus, Focus::List);
    let party = &menu.checkpoint.as_ref().unwrap().progress().party;
    assert!(party.members[1].hp > 0);
    assert!(party.members[1].ailments.is_empty());
    assert_eq!(party.members[3].tp, 0);
    assert_eq!(press_menu(&mut menu, menu_key), Some(4));
    assert_eq!(menu.tech.focus, Focus::List);
    let party = &mut menu.checkpoint.as_mut().unwrap().progress_mut().party;
    party.formation.push(character(5));
    party.members[1].hp = 0;
    menu.page = Page::Main;
    menu.selected = 0;
    menu.character = 1;
    press_menu(&mut menu, accept);
    assert_eq!(press_menu(&mut menu, accept), Some(4));
    assert!(matches!(menu.page, Page::Character(_)));
    menu.character = 0;
    press_menu(&mut menu, accept);
    let next = Next.input();
    let previous = Previous.input();
    press_menu(&mut menu, next);
    assert_eq!(menu.character, 1);
    press_menu(&mut menu, next);
    assert_eq!(menu.character, 2);
    press_menu(&mut menu, previous);
    assert_eq!(menu.character, 1);
    press_menu(&mut menu, previous);
    assert_eq!(menu.character, 0);
    menu.tech.character = 2;
    menu.tech.focus = Focus::Character;
    press_menu(&mut menu, previous);
    assert_eq!((menu.character, menu.tech.focus), (0, Focus::Character));
    press_menu(&mut menu, accept);
    assert_eq!(menu.tech.focus, Focus::List);
    menu.tech.row = 1;
    press_menu(&mut menu, next);
    press_menu(&mut menu, previous);
    assert_eq!(
        (menu.character, menu.tech.focus, menu.tech.row),
        (0, Focus::List, 0),
        "changing character retained the old list row"
    );
    // Every control mode shares the single-column list, and Unison artes are
    // chosen on their own page: Menu does nothing on the header.
    menu.tech.character = 4;
    menu.tech.focus = Focus::Character;
    assert!(menu.tech_auto());
    assert_eq!(menu.tech_columns(), 1);
    assert_eq!(press_menu(&mut menu, menu_key), None);
    assert_eq!(menu.tech.focus, Focus::Character);
    menu.tech.character = 2;
    assert_eq!(press_menu(&mut menu, menu_key), None);
    assert!(!menu.tech.unison);
    assert_eq!(menu.tech.focus, Focus::Character);
    // Toggling AI use and clearing a combo spend nothing.
    menu.tech.character = 0;
    menu.tech.focus = Focus::List;
    menu.tech.row = menu
        .technique_list()
        .iter()
        .position(|&id| menu.resources.as_ref().unwrap().data.arte_ui_key(id) == Some(&arte(1)))
        .unwrap();
    let before = menu.checkpoint.as_ref().unwrap().progress().party.members[0].clone();
    assert_eq!(before.arte_bindings, [binding]);
    let toggle = Alternate.input();
    assert_eq!(press_menu(&mut menu, toggle), Some(1));
    let after = &menu.checkpoint.as_ref().unwrap().progress().party.members[0];
    assert!(after.disabled_techniques.contains(&arte(1)));
    assert_eq!((after.hp, after.tp), (before.hp, before.tp));
    assert_eq!(after.arte_bindings, before.arte_bindings);
    assert_eq!(press_menu(&mut menu, toggle), Some(1));
    let after = &menu.checkpoint.as_ref().unwrap().progress().party.members[0];
    assert_eq!(after.disabled_techniques, before.disabled_techniques);
    let clear = Start.input();
    assert_eq!(press_menu(&mut menu, clear), Some(1));
    assert_eq!(menu.tech.binding_message.as_deref(), Some("Combo cleared."));
    let after = &menu.checkpoint.as_ref().unwrap().progress().party.members[0];
    assert!(after.arte_bindings.is_empty());
    assert_eq!((after.hp, after.tp), (before.hp, before.tp));
    assert_eq!(press_menu(&mut menu, clear), Some(4));
    press_menu(&mut menu, cancel);
    assert_eq!(menu.tech.focus, Focus::Character);
    menu.tech.character = 2;
    for control in [0, 1, 2] {
        press_menu(&mut menu, Start.input());
        assert_eq!(
            menu.checkpoint
                .as_ref()
                .unwrap()
                .progress()
                .party
                .settings
                .battle_controls[2],
            control
        );
        assert_eq!(menu.tech.focus, Focus::Character);
    }
    menu.tech.character = 0;
    learn(
        &mut menu.checkpoint.as_mut().unwrap().progress_mut().party,
        0,
        &[1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11, 12],
    );
    press_menu(&mut menu, accept);
    assert!(menu.technique_list().len() > 9);
    menu.tech.row = 9;
    menu.tech.first = 2;
    press_menu(&mut menu, cancel);
    assert_eq!(menu.tech.focus, Focus::Character);
    press_menu(&mut menu, accept);
    assert_eq!(
        (menu.tech.focus, menu.tech.row, menu.tech.first),
        (Focus::List, 9, 2),
        "manual header entry reset the list scroll"
    );
    for _ in 0..9 {
        press_menu(&mut menu, Up.input());
    }
    assert_eq!((menu.tech.focus, menu.tech.row), (Focus::List, 0));
    press_menu(&mut menu, Up.input());
    assert_eq!(menu.tech.focus, Focus::Character);
}

#[test]
#[ignore = "requires locally cooked GQSEAF equipment/classroom; no devices"]
fn equipment_preview_optimization_and_menu_transfers_survive_reload() {
    use resonance_game::menu::{Page, equipment::Focus};
    let data: Arc<SessionData> = session_data();
    let menus: MenuData = common::menu();
    let mut party = Party::new(&data, Default::default()).unwrap();
    party.formation = formation(&[1, 2, 3]);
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
    let full_before = serde_json::to_value(&full).unwrap();
    assert!(full.optimize_equipment(&data, &menus, 0, false).is_err());
    assert_eq!(
        serde_json::to_value(&full).unwrap(),
        full_before,
        "a failed armor swap partially optimized the weapon"
    );
    let before = serde_json::to_value(&party).unwrap();
    let preview = party.members[0]
        .with_equipment(0, Some(&item(155)))
        .stats(&menus);
    assert_eq!(preview.slash, party.members[0].base_stats[2] / 10 + 930);
    assert_eq!(
        serde_json::to_value(&party).unwrap(),
        before,
        "preview modified the party"
    );
    assert!(party.optimize_equipment(&data, &menus, 0, false).unwrap());
    assert_eq!(party.members[0].equipment[0], Some(item(155)));
    assert_eq!(party.members[0].equipment[1], Some(item(275)));
    assert_eq!(
        party.items.get(&item(454)),
        Some(&1),
        "optimization consumed an accessory"
    );
    assert!(party.optimize_equipment(&data, &menus, 0, true).unwrap());
    assert_eq!(party.members[0].equipment[0], Some(item(156)));
    assert_eq!(party.items.get(&item(155)), Some(&1));
    assert!(!party.optimize_equipment(&data, &menus, 0, true).unwrap());
    let mut session = classroom(classroom_entry(&data, party, 2000));
    advance_to(&mut session, FieldSession::player_has_control, |_, _| false);
    let tick = session.events.world.tick;
    let accept = Accept.input();
    let cancel = Cancel.input();
    press(&mut session, OpenMenu.input());
    press(&mut session, Down.input());
    for _ in 0..2 {
        press(&mut session, Right.input());
    }
    press(&mut session, accept);
    press(&mut session, accept);
    assert_eq!(session.menu.as_ref().unwrap().page, Page::Equip);
    press(&mut session, Alternate.input());
    assert_eq!(
        session.events.world.party.as_ref().unwrap().members[0].equipment[0],
        Some(item(156)),
        "weapon could be removed"
    );
    press(&mut session, Down.input());
    press(&mut session, Alternate.input());
    assert_eq!(
        session.events.world.party.as_ref().unwrap().members[0].equipment[1],
        None
    );
    press(&mut session, accept);
    let menu = session.menu.as_ref().unwrap();
    assert_eq!(menu.equipment.focus, Focus::List);
    assert_eq!(
        menu.equipment_items(),
        [ui_item(&menus, 275), ui_item(&menus, 274)],
        "alphabetical list order"
    );
    press(&mut session, Next.input());
    assert_eq!(
        session.menu.as_ref().unwrap().equipment.row,
        0,
        "shoulder buttons must not page the equipment list"
    );
    press(&mut session, Down.input());
    press(&mut session, accept);
    assert_eq!(
        session.events.world.party.as_ref().unwrap().members[0].equipment[1],
        Some(item(274))
    );
    assert_eq!(
        session
            .events
            .world
            .party
            .as_ref()
            .unwrap()
            .items
            .get(&item(275)),
        Some(&1)
    );
    assert_eq!(
        session.events.world.tick, tick,
        "equipment menu advanced the field"
    );
    for _ in 0..3 {
        press(&mut session, cancel);
    }
    settle_menu_motion(&mut session);
    assert!(session.player_has_control());
    let saved = session.checkpoint().unwrap();
    let saved = roundtrip::<FieldCheckpoint>(&saved);
    let assets: FieldAssets = common::field(340);
    let loaded = classroom(saved.entry(&assets, data.clone(), fields(&[340])).unwrap());
    let party = loaded.events.world.party.as_ref().unwrap();
    party.validate(&data).unwrap();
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
    use resonance_game::menu::{Page, items::Focus};
    let data: Arc<SessionData> = session_data();
    let menus: MenuData = common::menu();
    menus.validate().unwrap();
    let mut party = Party::new(&data, Default::default()).unwrap();
    party.formation = formation(&[1, 2, 3, 4, 5]);
    for id in [1, 8, 10, 11, 22, 26, 27, 454] {
        party.change_item(&data, &item(id), 3).unwrap();
    }
    let inventory = party.items.clone();
    assert_eq!(party.use_item(&data, &menus, &item(1), 0).unwrap(), None);
    assert_eq!(party.items, inventory, "a healthy target consumed a gel");
    let mut group = party.clone();
    assert!(!group.can_use_group_item(&menus, &item(8)));
    assert_eq!(group.use_item(&data, &menus, &item(8), 0).unwrap(), None);
    group.members[1].hp = 0;
    assert!(group.can_use_group_item(&menus, &item(8)));
    assert_eq!(
        group.use_item(&data, &menus, &item(8), 1).unwrap(),
        Some(symphonia_constants::ServiceCue::Recovery)
    );
    assert_eq!(group.items[&item(8)], inventory[&item(8)] - 1);
    assert_eq!(group.members[1].hp, 0);
    group.members[0].hp = 0;
    assert!(!group.can_use_group_item(&menus, &item(8)));
    assert_eq!(group.use_item(&data, &menus, &item(8), 1).unwrap(), None);
    assert_eq!(group.items[&item(8)], inventory[&item(8)] - 1);
    party.members[1].hp = 0;
    party.members[1].tp = 0;
    assert_eq!(party.use_item(&data, &menus, &item(1), 1).unwrap(), None);
    assert!(
        party
            .use_item(&data, &menus, &item(11), 1)
            .unwrap()
            .is_some()
    );
    assert_eq!(
        party.members[1].hp,
        (u32::from(party.members[1].base_stats[0]) * 30 / 100) as u16
    );
    assert_eq!(
        party.members[1].tp,
        (u32::from(party.members[1].base_stats[1]) * 15 / 100) as u16
    );
    party.members[1].ailments = Ailments {
        poison: Poison::Both,
        paralysis: true,
        petrified: true,
        curse: true,
    };
    party.members[1].queued_buffs.insert(StatBuff::AccuracyUp);
    party.use_item(&data, &menus, &item(10), 1).unwrap();
    assert!(party.members[1].ailments.is_empty());
    assert_eq!(party.members[1].queued_buffs, [StatBuff::AccuracyUp].into());
    let base = party.members[0].base_stats;
    party.use_item(&data, &menus, &item(26), 0).unwrap();
    party.use_item(&data, &menus, &item(27), 0).unwrap();
    assert_eq!(party.members[0].base_stats[0], base[0] + base[0] / 20);
    assert_eq!(party.members[0].base_stats[2], base[2] + 10);
    party.members[0].hp = 1;
    party.members[2].hp = 1;
    let tablets = party.items[&item(8)];
    party.use_item(&data, &menus, &item(8), 0).unwrap();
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
    assert!(
        !party
            .transform_item(&data, &menus, &item(22), &item(1))
            .unwrap()
    );
    assert_eq!(
        party.items, before,
        "a full transformation target consumed ingredients"
    );
    party.change_item(&data, &item(2), -1).unwrap();
    assert!(
        party
            .transform_item(&data, &menus, &item(22), &item(1))
            .unwrap()
    );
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
    let mut session = classroom(classroom_entry(&data, party, 2000));
    advance_to(&mut session, FieldSession::player_has_control, |_, _| false);
    let field_tick = session.events.world.tick;
    let confirm = Accept.input();
    let cancel = Cancel.input();
    press(&mut session, OpenMenu.input());
    press(&mut session, Down.input());
    press(&mut session, confirm);
    assert_eq!(session.menu.as_ref().unwrap().page, Page::Items);
    let before_discard = session.events.world.party.as_ref().unwrap().items.clone();
    press(&mut session, Alternate.input());
    assert_eq!(
        session.menu.as_ref().unwrap().inventory.focus,
        Focus::Discard(false)
    );
    press(&mut session, confirm);
    assert_eq!(session.menu.as_ref().unwrap().inventory.focus, Focus::List);
    assert_eq!(
        session.events.world.party.as_ref().unwrap().items,
        before_discard,
        "confirming the default No must preserve the item"
    );
    press(&mut session, confirm);
    assert_eq!(
        session.menu.as_ref().unwrap().inventory.focus,
        Focus::Target
    );
    press(&mut session, cancel);
    assert_eq!(session.menu.as_ref().unwrap().inventory.focus, Focus::List);
    assert_eq!(
        session.events.world.party.as_ref().unwrap().items,
        before_discard
    );
    press(&mut session, confirm);
    assert_eq!(
        session.menu.as_ref().unwrap().inventory.focus,
        Focus::Target
    );
    press(&mut session, Right.input());
    assert_eq!(session.menu.as_ref().unwrap().inventory.target, 4);
    assert_eq!(session.menu.as_ref().unwrap().character, 0);
    press(&mut session, confirm);
    let reserve_hp = 1
        + (u32::from(session.events.world.party.as_ref().unwrap().members[4].base_stats[0]) * 30
            / 100) as u16;
    assert_eq!(
        session.events.world.party.as_ref().unwrap().members[4].hp,
        reserve_hp
    );
    for (direction, expected) in [
        ([0., -1.], 4),
        ([-1., 0.], 0),
        ([0., -1.], 1),
        ([1., 0.], 1),
        ([0., 1.], 0),
    ] {
        press(
            &mut session,
            FieldInput {
                direction,
                ..Default::default()
            },
        );
        assert_eq!(session.menu.as_ref().unwrap().inventory.target, expected);
    }
    press(&mut session, confirm);
    assert_eq!(session.menu.as_ref().unwrap().inventory.focus, Focus::List);
    let party = session.events.world.party.as_ref().unwrap();
    assert!(!party.items.contains_key(&item(1)));
    let restored_hp = 1 + (u32::from(party.members[0].base_stats[0]) * 30 / 100) as u16;
    assert_eq!(party.members[0].hp, restored_hp);
    assert_eq!(party.members[4].hp, reserve_hp);
    assert_eq!(session.events.world.tick, field_tick);
    for _ in 0..4 {
        if session.menu.is_some() {
            press(&mut session, cancel);
        }
    }
    settle_menu_motion(&mut session);
    assert!(session.player_has_control());
    let checkpoint: FieldCheckpoint = roundtrip(&session.checkpoint().unwrap());
    let assets: FieldAssets = common::field(340);
    let loaded = classroom(
        checkpoint
            .clone()
            .entry(&assets, data.clone(), fields(&[340]))
            .unwrap(),
    );
    let party = loaded.events.world.party.as_ref().unwrap();
    party.validate(&data).unwrap();
    assert_eq!(party.members[0].hp, restored_hp);
    assert_eq!(party.members[4].hp, reserve_hp);
    assert_eq!(
        party.items.get(&item(1)),
        None,
        "the last gel returned after loading"
    );
    let mut book = checkpoint_menu(Page::Items, checkpoint, data.clone());
    let press_book = press_menu;
    book.checkpoint
        .as_mut()
        .unwrap()
        .progress_mut()
        .party
        .change_item(&data, &item(121), 1)
        .unwrap();
    book.inventory.category = 7;
    for input in [Alternate.input(), Up.input(), confirm] {
        press_book(&mut book, input);
    }
    assert!(book.inventory.notice.is_some());
    assert_eq!(
        book.checkpoint.as_ref().unwrap().progress().party.items[&item(121)],
        1
    );
    assert_eq!(press_book(&mut book, cancel), Some(2));
    assert!(
        !book
            .checkpoint
            .as_ref()
            .unwrap()
            .progress()
            .party
            .items
            .contains_key(&item(121))
    );
    book.inventory.category = 8;
    let party = &mut book.checkpoint.as_mut().unwrap().progress_mut().party;
    party.change_item(&data, &item(70), 1).unwrap();
    party.found_items.extend(
        menus
            .items
            .iter()
            .filter(|(_, entry)| entry.inventory_category().is_some())
            .map(|(id, _)| id.clone()),
    );
    book.collection.category = 7;
    let figurine_book = menus
        .items
        .iter()
        .find(|(_, entry)| entry.view == Some(resonance_content::menu_data::ItemView::FigurineBook))
        .map(|(key, _)| menus.item_ui_handle(key).unwrap())
        .unwrap();
    assert!(!book.collection_items().0[..6].contains(&figurine_book));
    book.checkpoint
        .as_mut()
        .unwrap()
        .progress_mut()
        .party
        .figurines
        .insert(common::original(0));
    assert_eq!(book.collection_items().0[1], figurine_book);
    book.checkpoint
        .as_mut()
        .unwrap()
        .progress_mut()
        .party
        .figurines
        .clear();
    book.collection.category = 0;
    let before = serde_json::to_value(&book.checkpoint).unwrap();
    assert_eq!(press_book(&mut book, confirm), Some(2));
    assert_eq!(book.page, Page::Collection);
    let (_, count) = book.collection_items();
    assert!(count > 24);
    assert_eq!(press_book(&mut book, PageDown.input()), Some(38));
    assert_eq!((book.collection.row, book.collection.first), (24, 24));
    assert_eq!(press_book(&mut book, PageUp.input()), Some(38));
    assert_eq!((book.collection.row, book.collection.first), (0, 0));
    for category in 0..8 {
        assert_eq!(book.collection.category, category);
        let (items, total) = book.collection_items();
        assert_eq!(
            items.len(),
            total,
            "category completion must include discovered items no longer held"
        );
        assert!(!items.is_empty());
        press_book(&mut book, Next.input());
    }
    press_book(&mut book, Right.input());
    assert_eq!((book.collection.category, book.collection.row), (0, 1));
    press_book(&mut book, Left.input());
    assert_eq!((book.collection.category, book.collection.row), (0, 0));
    press_book(&mut book, cancel);
    assert!(book.collection.categories);
    for input in [Previous.input(), Next.input()] {
        assert_eq!(press_book(&mut book, input), None);
        assert_eq!(book.collection.category, 0);
    }
    for (input, category) in [(Left.input(), 7), (Right.input(), 0)] {
        assert_eq!(press_book(&mut book, input), Some(1));
        assert_eq!(book.collection.category, category);
    }
    press_book(&mut book, cancel);
    assert_eq!(book.page, Page::Items);
    assert_eq!(book.inventory.category, 8);
    assert_eq!(
        serde_json::to_value(&book.checkpoint).unwrap(),
        before,
        "reading the book changed the save"
    );
    book.checkpoint
        .as_mut()
        .unwrap()
        .progress_mut()
        .party
        .found_items
        .clear();
    press_book(&mut book, confirm);
    for input in [confirm, Right.input(), PageDown.input()] {
        press_book(&mut book, input);
    }
    assert_eq!(book.collection_items().0.len(), 0);
    assert_eq!((book.collection.row, book.collection.first), (0, 0));

    let mut list = key_item_menu(70);
    for id in 1..=36 {
        list.checkpoint
            .as_mut()
            .unwrap()
            .progress_mut()
            .party
            .change_item(&data, &item(id), 1)
            .unwrap();
    }
    list.inventory.category = 1;
    let down = Down.input();
    assert_eq!(press_book(&mut list, PageDown.input()), Some(38));
    assert_eq!((list.inventory.row, list.inventory.first), (18, 18));
    press_book(&mut list, cancel);
    press_book(&mut list, confirm);
    assert_eq!((list.inventory.row, list.inventory.first), (0, 0));
    for _ in 0..9 {
        press_book(&mut list, down);
    }
    assert_eq!((list.inventory.row, list.inventory.first), (18, 2));
    assert_eq!(list.step(Right.input()), Some(1));
    assert_eq!(list.inventory.row, 19, "scrolling delayed navigation");
    assert_eq!(list.step(PageUp.input()), Some(38));
    assert_eq!((list.inventory.row, list.inventory.first), (17, 0));
    press_book(&mut list, cancel);
    press_book(&mut list, down);
    assert_eq!((list.inventory.row, list.inventory.first), (0, 0));
    press_book(&mut list, Next.input());
    assert!(list.inventory_items().is_empty());
    press_book(&mut list, cancel);
    assert_eq!(press_book(&mut list, Previous.input()), None);
    assert_eq!(list.inventory.category, 2);
    assert_eq!(press_book(&mut list, confirm), Some(2));
    assert_eq!(list.inventory.focus, Focus::List);
    assert_eq!(press_book(&mut list, confirm), None);
    press_book(&mut list, Right.input());
    assert_eq!(list.inventory.category, 2);
    press_book(&mut list, cancel);
    press_book(&mut list, Right.input());
    assert_eq!(list.inventory.category, 3);
    press_book(&mut list, Left.input());
    assert_eq!(list.inventory.category, 2);

    let mut rune = key_item_menu(70);
    rune.inventory.category = 1;
    let party = &mut rune.checkpoint.as_mut().unwrap().progress_mut().party;
    party.items = [
        (item(1), 1),
        (item(2), data.items[&item(2)].stack_limit),
        (item(22), 2),
    ]
    .into();
    rune.inventory.row = 2;
    let before = rune
        .checkpoint
        .as_ref()
        .unwrap()
        .progress()
        .party
        .items
        .clone();
    press_book(&mut rune, confirm);
    assert_eq!(rune.inventory_items(), [ui_item(&menus, 1)]);
    press_book(&mut rune, cancel);
    assert_eq!(rune.inventory.focus, Focus::List);
    assert_eq!(rune.inventory.row, 2);
    assert_eq!(
        rune.checkpoint.as_ref().unwrap().progress().party.items,
        before
    );
    press_book(&mut rune, confirm);
    assert_eq!(press_book(&mut rune, confirm), Some(4));
    assert_eq!(
        rune.inventory.notice.as_ref().unwrap(),
        menus.label("transform_full").unwrap()
    );
    assert_eq!(rune.inventory.transform.result, None);
    press_book(&mut rune, cancel);
    assert_eq!(
        rune.checkpoint.as_ref().unwrap().progress().party.items,
        before
    );
    rune.checkpoint
        .as_mut()
        .unwrap()
        .progress_mut()
        .party
        .change_item(&data, &item(2), -1)
        .unwrap();
    let before = rune
        .checkpoint
        .as_ref()
        .unwrap()
        .progress()
        .party
        .items
        .clone();
    assert_eq!(press_book(&mut rune, confirm), Some(2));
    assert_eq!(rune.inventory.transform.result, Some(ui_item(&menus, 1)));
    assert_eq!(
        rune.checkpoint.as_ref().unwrap().progress().party.items,
        before,
        "the transformation committed before its result was acknowledged"
    );
    press_book(&mut rune, cancel);
    assert_eq!(rune.inventory.focus, Focus::List);
    assert_eq!(rune.inventory.row, 1);
    assert_eq!(
        rune.checkpoint.as_ref().unwrap().progress().party.items,
        [(item(2), data.items[&item(2)].stack_limit), (item(22), 1)].into()
    );
    assert_eq!(press_book(&mut rune, confirm), Some(4));
    assert_eq!(
        rune.inventory.notice.as_ref().unwrap(),
        menus.label("transform_empty").unwrap()
    );
    press_book(&mut rune, confirm);
    rune.checkpoint.as_mut().unwrap().progress_mut().party.items =
        [(item(22), 1), (item(398), 1)].into();
    rune.inventory.row = 0;
    press_book(&mut rune, confirm);
    assert_eq!(rune.inventory_items(), [ui_item(&menus, 398)]);
    press_book(&mut rune, confirm);
    press_book(&mut rune, confirm);
    assert_eq!(rune.inventory.focus, Focus::List);
    assert!(rune.inventory_items().is_empty());
    assert_eq!(rune.step(confirm), None);
    assert_eq!(
        rune.checkpoint.as_ref().unwrap().progress().party.items,
        [(item(399), 1)].into()
    );

    let mut equipment = key_item_menu(70);
    equipment
        .checkpoint
        .as_mut()
        .unwrap()
        .progress_mut()
        .party
        .change_item(&data, &item(155), 1)
        .unwrap();
    equipment.inventory.category = menus.items[&item(155)].inventory_category().unwrap();
    equipment.inventory.row = equipment
        .inventory_items()
        .iter()
        .position(|&id| id == ui_item(&menus, 155))
        .unwrap();
    let before = serde_json::to_value(equipment.party()).unwrap();
    assert_eq!(press_book(&mut equipment, confirm), Some(2));
    assert_eq!(equipment.inventory.focus, Focus::Target);
    assert_eq!(press_book(&mut equipment, cancel), Some(3));
    assert_eq!(equipment.inventory.focus, Focus::List);
    assert_eq!(serde_json::to_value(equipment.party()).unwrap(), before);
    assert_eq!(press_book(&mut equipment, confirm), Some(2));
    assert_eq!(press_book(&mut equipment, confirm), Some(2));
    assert_eq!(equipment.inventory.focus, Focus::List);
    assert_eq!(equipment.party().members[0].equipment[0], Some(item(155)));
    assert!(!equipment.party().items.contains_key(&item(155)));
    let equipped = serde_json::to_value(equipment.party()).unwrap();
    press_book(&mut equipment, cancel);
    assert_eq!(serde_json::to_value(equipment.party()).unwrap(), equipped);
}

#[test]
#[ignore = "requires locally cooked menu/classroom data; no devices"]
fn rename_gem_preserves_names_through_cancel_save_and_dialogue() {
    use resonance_events::{EventRuntime, GameWorld, ResourceLibrary, dialogue::TextToken};
    use resonance_game::menu::{Menu, Page, rename::Focus};
    let mut menu = key_item_menu(70);
    let rename_gem = item(499);
    let data = menu.resources.as_ref().unwrap().session.clone();
    let press = |menu: &mut Menu, action: Action| {
        menu.step(FieldInput::default());
        menu.step(action.input())
    };
    let settle = |menu: &mut Menu| {
        for _ in 0..30 {
            menu.step(FieldInput::default());
        }
    };
    menu.page = Page::Status;
    assert!(!menu.can_rename());
    assert_eq!(press(&mut menu, Accept), None);
    menu.checkpoint
        .as_mut()
        .unwrap()
        .progress_mut()
        .party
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
        assert_eq!(modded.rename.value, name);
        for &key in keys {
            press(&mut modded, key);
        }
        settle(&mut modded);
    };
    rename(&[Up, Accept]);
    rename(&[Right, Alternate, Up, Right, Right, Accept]);
    rename(&[Right, Alternate, Accept, Right, Accept, Cancel, Up, Accept]);
    assert_eq!(modded.character_name(0), "ÉMoydTheSeco");
    modded.party().validate(&data).unwrap();

    assert_eq!(press(&mut menu, Accept), Some(2));
    settle(&mut menu);
    assert_eq!(menu.page, Page::Rename);
    for key in [Accept, Right, Accept] {
        press(&mut menu, key);
    }
    assert_eq!(menu.rename.value, "Mloyd");
    for key in [Cancel, Up, Accept] {
        press(&mut menu, key);
    }
    settle(&mut menu);
    assert_eq!(menu.page, Page::Status);
    assert_eq!(menu.character_name(0), "Mloyd");
    assert_eq!(menu.full_name(0).unwrap(), "Mloyd Irving");
    let saved = serde_json::to_value(menu.checkpoint.as_ref().unwrap()).unwrap();
    press(&mut menu, Accept);
    settle(&mut menu);
    for _ in 0..6 {
        press(&mut menu, Alternate);
    }
    assert_eq!(menu.rename.value, "");
    press(&mut menu, Up);
    assert_eq!(press(&mut menu, Accept), Some(4));
    assert_eq!(menu.rename.focus, Focus::Commands);
    for key in [Right, Accept, Right, Accept] {
        press(&mut menu, key);
    }
    settle(&mut menu);
    assert_eq!(
        serde_json::to_value(menu.checkpoint.as_ref().unwrap()).unwrap(),
        saved
    );
    menu.page = Page::Items;
    menu.inventory.category = 0;
    menu.inventory.row = menu
        .inventory_items()
        .iter()
        .position(|&id| menu.resources.as_ref().unwrap().data.item_ui_key(id) == Some(&rename_gem))
        .unwrap();
    press(&mut menu, Accept);
    settle(&mut menu);
    press(&mut menu, Accept);
    settle(&mut menu);
    assert_eq!(menu.page, Page::Rename);
    for key in [OpenMenu, Accept] {
        press(&mut menu, key);
    }
    for _ in 0..12 {
        press(&mut menu, Accept);
    }
    assert_eq!(menu.rename.position, 5);
    for key in [Cancel, Up, Right, Right, Accept] {
        press(&mut menu, key);
    }
    settle(&mut menu);
    assert_eq!(menu.page, Page::Items);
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

fn key_item_menu(original: u16) -> resonance_game::menu::Menu {
    use resonance_game::menu::Page;
    let data = session_data();
    data.rules.as_ref().unwrap().validate().unwrap();
    let mut session = classroom(classroom_entry(
        &data,
        Party::new(&data, Default::default()).unwrap(),
        2000,
    ));
    advance_to(&mut session, FieldSession::player_has_control, |_, _| false);
    let checkpoint = roundtrip(&session.checkpoint().unwrap());
    let mut menu = checkpoint_menu(Page::Items, checkpoint, data.clone());
    menu.checkpoint
        .as_mut()
        .unwrap()
        .progress_mut()
        .party
        .change_item(&data, &item(original.into()), 1)
        .unwrap();
    menu.inventory.category = 8;
    menu.inventory.row = menu
        .inventory_items()
        .iter()
        .position(|&id| {
            menu.resources.as_ref().unwrap().data.item_ui_key(id) == Some(&item(original.into()))
        })
        .unwrap();
    menu
}

#[test]
#[ignore = "requires locally cooked GQSEAF menu/classroom data; no devices"]
fn figurine_book_filters_saved_ownership_and_preserves_the_checkpoint() {
    use resonance_game::menu::{Menu, Page};
    let mut menu = key_item_menu(72);
    let press = |menu: &mut Menu, input| {
        let cue = menu.step(input);
        for _ in 0..32 {
            menu.step(Default::default());
        }
        cue
    };
    let confirm = Accept.input();
    let cancel = Cancel.input();
    let down = Down.input();
    let next = PageDown.input();
    let previous = PageUp.input();
    assert_eq!(press(&mut menu, confirm), Some(4));
    assert_eq!(menu.page, Page::Items);
    menu.checkpoint
        .as_mut()
        .unwrap()
        .progress_mut()
        .party
        .figurines = (0..13)
        .chain([53, 108, 118, 125, 172, 287])
        .map(common::original)
        .collect();
    let before = serde_json::to_value(&menu.checkpoint).unwrap();
    press(&mut menu, confirm);
    assert_eq!(menu.figurine().unwrap().name, "Lloyd Irving");
    assert_eq!(press(&mut menu, previous), None);
    assert_eq!(press(&mut menu, next), Some(38));
    assert_eq!((menu.figurines.row, menu.figurines.first), (12, 12));
    assert_eq!(press(&mut menu, next), None);
    for _ in 0..6 {
        press(&mut menu, down);
    }
    assert_eq!(menu.figurine().unwrap().number, 288);
    assert_eq!(
        menu.preview().unwrap().id,
        resonance_game::menu::preview::PreviewId::Figurine(common::original(287))
    );
    assert_eq!(press(&mut menu, down), None);
    assert_eq!(press(&mut menu, previous), Some(38));
    assert_eq!((menu.figurines.row, menu.figurines.first), (6, 0));
    assert_eq!(menu.figurines.view.model_row, menu.figurines.row);
    assert_eq!(press(&mut menu, confirm), None);
    press(&mut menu, cancel);
    assert_eq!(menu.page, Page::Items);
    assert_eq!(serde_json::to_value(&menu.checkpoint).unwrap(), before);
    let restored: Option<resonance_game::Checkpoint> =
        serde_json::from_value(before.clone()).unwrap();
    assert_eq!(serde_json::to_value(restored).unwrap(), before);
}

#[test]
#[ignore = "requires locally cooked GQSEAF menu/classroom data; no devices"]
fn training_manual_filters_learned_topics_and_bounds_each_reading_page() {
    use resonance_game::menu::Page;
    let mut menu = key_item_menu(73);
    let press = press_menu;
    let confirm = Accept.input();
    let cancel = Cancel.input();
    let down = Down.input();
    let next = PageDown.input();
    assert_eq!(menu.step(confirm), Some(2));
    assert_eq!(menu.step(down), None);
    press(&mut menu, Default::default());
    assert_eq!(menu.page, Page::Manual);
    assert!(menu.manual_chapters().is_empty());
    assert_eq!(press(&mut menu, confirm), None);
    menu.checkpoint
        .as_mut()
        .unwrap()
        .progress_mut()
        .event_flags
        .extend([104, 108, 114]);
    assert_eq!(
        menu.manual_chapters()
            .iter()
            .map(|(c, _)| c.name.as_str())
            .collect::<Vec<_>>(),
        ["Battle Basics", "Status Effects"]
    );
    assert_eq!(
        menu.manual_chapters()[0]
            .1
            .iter()
            .map(|t| t.name.as_str())
            .collect::<Vec<_>>(),
        ["Movement", "Targeting"]
    );
    let before = serde_json::to_value(&menu.checkpoint).unwrap();
    assert_eq!(press(&mut menu, confirm), Some(2));
    assert_eq!(press(&mut menu, PageUp.input()), None);
    assert_eq!(press(&mut menu, next), Some(38));
    assert_eq!(menu.manual.paragraph, 1);
    assert_eq!(press(&mut menu, next), None);
    press(&mut menu, down);
    assert_eq!((menu.manual.topic, menu.manual.paragraph), (1, 0));
    press(&mut menu, down);
    assert_eq!(menu.manual.topic, 0);
    press(&mut menu, cancel);
    press(&mut menu, down);
    assert_eq!(menu.manual.chapter, 1);
    press(&mut menu, confirm);
    assert_eq!(press(&mut menu, down), None);
    for _ in 0..6 {
        assert_eq!(press(&mut menu, next), Some(38));
    }
    assert_eq!(menu.manual.paragraph, 6);
    assert_eq!(press(&mut menu, next), None);
    press(&mut menu, cancel);
    press(&mut menu, down);
    assert_eq!(menu.manual.chapter, 0);
    press(&mut menu, cancel);
    assert_eq!(menu.page, Page::Items);
    assert_eq!(serde_json::to_value(&menu.checkpoint).unwrap(), before);
    press(&mut menu, confirm);
    assert_eq!(menu.page, Page::Manual);
    assert_eq!(
        (
            menu.manual.chapter,
            menu.manual.topic,
            menu.manual.paragraph
        ),
        (0, 0, 0)
    );
    assert!(!menu.manual.reading);
}

#[test]
#[ignore = "requires locally cooked GQSEAF menu/classroom data; no devices"]
fn world_map_directory_uses_saved_visits_and_preserves_inventory() {
    use resonance_game::menu::{Page, world_map::Focus};
    let mut menu = key_item_menu(69);
    let menus = menu.resources.as_ref().unwrap().data.clone();
    let party = &menu.checkpoint.as_ref().unwrap().progress().party;
    assert_eq!(party.travel.current_location, Some(common::original(2)));
    assert_eq!(party.travel.visited_locations, [common::original(2)].into());
    let press = press_menu;
    let confirm = Accept.input();
    assert_eq!(press(&mut menu, confirm), Some(2));
    assert_eq!(menu.page, Page::WorldMap);
    assert_eq!(
        menu.map_locations()
            .iter()
            .map(|v| v.0.clone())
            .collect::<Vec<_>>(),
        [common::original(2)]
    );
    assert_eq!(menu.step(confirm), Some(2));
    assert_eq!(menu.world_map.focus, Focus::Shops);
    assert_eq!(menu.world_map.shops_opacity, 0);
    assert_eq!(menu.step(confirm), None);
    press(&mut menu, Default::default());
    assert_eq!(press(&mut menu, confirm), Some(4));
    menu.checkpoint
        .as_mut()
        .unwrap()
        .progress_mut()
        .party
        .travel
        .visited_shops
        .insert(common::original(1));
    let before = serde_json::to_value(&menu.checkpoint).unwrap();
    assert_eq!(press(&mut menu, confirm), Some(2));
    assert_eq!(menu.world_map.focus, Focus::Items);
    assert_eq!(press(&mut menu, PageDown.input()), Some(38));
    assert_eq!((menu.world_map.item, menu.world_map.first_item), (8, 8));
    menu.step(Up.input());
    assert_eq!(
        (
            menu.world_map.item,
            menu.world_map.first_item,
            menu.world_map.item_scroll
        ),
        (7, 7, -1)
    );
    assert_eq!(menu.step(Down.input()), None);
    assert_eq!(menu.world_map.item, 7, "scrolling accepted navigation");
    press(&mut menu, Default::default());
    let cancel = Cancel.input();
    for _ in 0..3 {
        press(&mut menu, cancel);
    }
    assert_eq!(menu.page, Page::Items);
    assert_eq!(serde_json::to_value(&menu.checkpoint).unwrap(), before);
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
    menu.checkpoint
        .as_mut()
        .unwrap()
        .progress_mut()
        .party
        .travel
        .visited_locations
        .extend(towns.iter().cloned());
    assert_eq!(
        menu.map_locations()
            .into_iter()
            .map(|(key, _)| key)
            .collect::<Vec<_>>(),
        towns
    );
}

#[test]
#[ignore = "requires locally cooked GQSEAF menu/classroom data; no devices"]
fn monster_list_browsing_preserves_discoveries_and_pages_like_the_oracle() {
    use resonance_events::party::MonsterKnowledge;
    use resonance_game::menu::{Menu, Page};
    let mut menu = key_item_menu(71);
    let party = &mut menu.checkpoint.as_mut().unwrap().progress_mut().party;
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
    let press = |menu: &mut Menu, input| {
        let cue = menu.step(input);
        for _ in 0..32 {
            menu.step(Default::default());
        }
        cue
    };
    let confirm = Accept.input();
    let cancel = Cancel.input();
    let alternate = Alternate.input();
    let right = Right.input();
    let down = Down.input();
    assert_eq!(press(&mut menu, confirm), Some(2));
    assert_eq!(menu.page, Page::Monsters);
    assert_eq!(menu.step(right), Some(1));
    assert_eq!(menu.monsters.row, 1);
    assert_eq!(menu.monsters.view.model_row, 0);
    menu.step(Default::default());
    assert_eq!(menu.monsters.view.model_opacity, 223);
    assert_eq!(menu.monsters.view.model_row, 0);
    assert_eq!(
        menu.step(right),
        None,
        "input waits for the old preview to fade"
    );
    press(&mut menu, Default::default());
    assert_eq!(menu.monsters.view.model_row, 1);
    for _ in 0..2 {
        press(&mut menu, right);
    }
    assert_eq!(menu.monster().unwrap().0.number, 4);
    assert_eq!(
        menu.preview().unwrap().id,
        resonance_game::menu::preview::PreviewId::Monster(common::original(3))
    );
    assert_eq!(
        press(&mut menu, down),
        None,
        "unscanned repeat statistics stay hidden"
    );
    menu.checkpoint
        .as_mut()
        .unwrap()
        .progress_mut()
        .party
        .monsters
        .get_mut(&common::original(3))
        .unwrap()
        .scanned = true;
    let before = serde_json::to_value(&menu.checkpoint).unwrap();
    assert_eq!(press(&mut menu, down), Some(1));
    assert_eq!(menu.monsters.variant, 1);
    assert_eq!(press(&mut menu, down), None);
    assert_eq!(press(&mut menu, alternate), Some(1));
    assert_eq!(press(&mut menu, PageDown.input()), Some(38));
    assert_eq!((menu.monsters.list_row, menu.monsters.first), (15, 12));
    assert_eq!(press(&mut menu, PageUp.input()), Some(38));
    assert_eq!((menu.monsters.list_row, menu.monsters.first), (3, 0));
    press(&mut menu, down);
    press(&mut menu, cancel);
    assert_eq!((menu.monsters.row, menu.monsters.variant), (3, 1));
    press(&mut menu, alternate);
    press(&mut menu, down);
    press(&mut menu, confirm);
    assert_eq!((menu.monsters.row, menu.monsters.variant), (4, 0));
    press(&mut menu, Next.input());
    assert_eq!(menu.monsters.row, 14);
    press(&mut menu, right);
    press(&mut menu, right);
    assert_eq!(menu.monsters.row, 0);
    for _ in 0..100 {
        menu.step(FieldInput {
            preview_direction: [1., 1.],
            ..Default::default()
        });
    }
    assert_eq!(menu.monsters.distance, 1400.);
    press(&mut menu, Start.input());
    assert_eq!((menu.monsters.yaw, menu.monsters.distance), (330., 960.));
    let sample = menu.monsters.view.animation_tick;
    menu.busy = true;
    press(&mut menu, right);
    assert_eq!(menu.monsters.view.animation_tick, sample);
    assert_eq!(menu.monsters.row, 0);
    menu.busy = false;
    press(&mut menu, cancel);
    assert_eq!(menu.page, Page::Items);
    assert_eq!(serde_json::to_value(&menu.checkpoint).unwrap(), before);
    menu.checkpoint
        .as_mut()
        .unwrap()
        .progress_mut()
        .party
        .monsters
        .clear();
    press(&mut menu, confirm);
    assert_eq!(menu.page, Page::Monsters);
    assert!(menu.monster().is_none());
    assert_eq!(press(&mut menu, alternate), None);
    assert_eq!(press(&mut menu, cancel), Some(3));
}

#[test]
#[ignore = "requires locally cooked GQSEAF menu/classroom data; no devices"]
fn status_title_changes_survive_menu_close_and_save_reload_and_change_growth() {
    use resonance_content::menu_data::Element;
    use resonance_game::menu::Page;
    let data: Arc<SessionData> = session_data();
    let menus: MenuData = common::menu();
    menus.validate().unwrap();
    let mut party = Party::new(&data, Default::default()).unwrap();
    let namespace = data.namespace.as_ref().unwrap();
    let title_bindings = namespace
        .document::<std::collections::BTreeMap<
            resonance_content::characters::Key,
            resonance_content::resources::NativeBindings<resonance_content::titles::Entry>,
        >>("bindings/titles.jsonc")
        .unwrap();
    let costume_bindings = namespace
        .document::<std::collections::BTreeMap<
            resonance_content::characters::Key,
            resonance_content::resources::NativeBindings<resonance_content::costumes::Entry>,
        >>("bindings/costumes.jsonc")
        .unwrap();
    let second_title = title_bindings[&character(1)].target(2).unwrap().clone();
    let second_costume = costume_bindings[&character(1)].target(2).unwrap().clone();
    let item = |name| {
        menus
            .items_text()
            .unwrap()
            .items
            .iter()
            .find_map(|(key, caption)| {
                caption
                    .as_ref()
                    .is_some_and(|text| text.name == name)
                    .then(|| key.clone())
            })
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
    party.formation = formation(&[1, 2, 3]);
    party.members[0].titles.insert(second_title.clone());
    party.members[0].costume = second_costume.clone();
    let mut session = classroom(classroom_entry(&data, party, 2000));
    advance_to(&mut session, FieldSession::player_has_control, |_, _| false);
    let field_tick = session.events.world.tick;
    let effect_tick = session.effect_clock.tick();
    let played = session.play_time.total();
    let confirm = Accept.input();
    let down = Down.input();
    let cancel = Cancel.input();
    press(&mut session, OpenMenu.input());
    for _ in 0..3 {
        press(&mut session, Right.input());
    }
    let start = Start.input();
    press(&mut session, start);
    assert!(session.menu.as_ref().unwrap().party_statistics);
    press(&mut session, confirm);
    assert_eq!(
        session.menu.as_ref().unwrap().page,
        Page::Character(resonance_game::menu::CharacterMenu::Status)
    );
    press(&mut session, start);
    assert!(!session.menu.as_ref().unwrap().party_statistics);
    press(&mut session, confirm);
    assert_eq!(session.menu.as_ref().unwrap().page, Page::Status);
    for (input, character) in [(Next, 1), (Previous, 0), (Previous, 2), (Next, 0)] {
        press(&mut session, input.input());
        let menu = session.menu.as_ref().unwrap();
        assert_eq!(menu.character, character);
        assert!(!menu.status.details);
        assert_eq!(menu.status.focus, resonance_game::menu::status::Focus::Name);
    }
    press(&mut session, PageDown.input());
    assert_eq!(session.menu.as_ref().unwrap().character, 0);
    assert!(session.menu.as_ref().unwrap().status.details);
    press(&mut session, Next.input());
    assert_eq!(session.menu.as_ref().unwrap().character, 1);
    assert!(session.menu.as_ref().unwrap().status.details);
    press(&mut session, Previous.input());
    press(&mut session, confirm);
    assert_eq!(
        session.menu.as_ref().unwrap().page,
        Page::Status,
        "renaming is locked"
    );
    press(&mut session, PageUp.input());
    assert_eq!(session.menu.as_ref().unwrap().character, 0);
    assert!(!session.menu.as_ref().unwrap().status.details);
    press(&mut session, down);
    for (input, character) in [(Next, 1), (Previous, 0)] {
        press(&mut session, input.input());
        assert_eq!(session.menu.as_ref().unwrap().character, character);
        assert_eq!(
            session.menu.as_ref().unwrap().status.focus,
            resonance_game::menu::status::Focus::Title
        );
    }
    press(&mut session, confirm);
    assert_eq!(session.menu.as_ref().unwrap().page, Page::Titles);
    press(&mut session, down);
    press(&mut session, confirm);
    assert_eq!(
        session.events.world.party.as_ref().unwrap().members[0].title,
        second_title
    );
    assert_eq!(
        session.events.world.tick, field_tick,
        "field scripts advanced under the menu"
    );
    assert_eq!(
        u64::from(session.effect_clock.tick() - effect_tick),
        session.play_time.total() - played,
        "effect phase must advance while field scripts are paused"
    );
    session.step(cancel).unwrap();
    for _ in 0..11 {
        session.step(FieldInput::default()).unwrap();
    }
    let menu = session.menu.as_ref().unwrap();
    assert_eq!((menu.page, menu.status.page_fade), (Page::Status, 255));
    assert!(!menu.status.closing);
    assert!(session.checkpoint().is_err());
    session.step(FieldInput::default()).unwrap();
    let menu = session.menu.as_ref().unwrap();
    assert_eq!((menu.page, menu.main_fade), (Page::Main, 206));
    assert_eq!(session.events.world.tick, field_tick);
    settle_menu_motion(&mut session);
    session.step(cancel).unwrap();
    settle_menu_motion(&mut session);
    assert!(session.player_has_control());
    let saved: FieldCheckpoint = roundtrip(&session.checkpoint().unwrap());
    let assets: FieldAssets = common::field(340);
    let loaded = classroom(
        saved
            .clone()
            .entry(&assets, data.clone(), fields(&[340]))
            .unwrap(),
    );
    let mut party = loaded.events.world.party.clone().unwrap();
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

    // Every title preserves the independent outfit, even across story variants.
    // Costume selection changes only appearance, and Default follows the story.
    for (angel_progress, presea_recovered) in [(0, false), (1000, true)] {
        let mut checkpoint = saved.clone();
        checkpoint.progress.script_globals
            [usize::from(resonance_content::appearance::ANGEL_PROGRESS / 4)] = angel_progress;
        checkpoint.progress.event_flags.remove(&28);
        if presea_recovered {
            checkpoint.progress.event_flags.insert(28);
        }
        checkpoint.progress.party.formation = formation(&[1]);
        checkpoint.progress.party.field_leader = Some(character(1));
        let mut menu = checkpoint_menu(Page::Titles, checkpoint, data.clone());
        for owner in data.characters.keys() {
            let party = &mut menu.checkpoint.as_mut().unwrap().progress_mut().party;
            let index = party.member_index(owner).unwrap();
            party.formation[0] = owner.clone();
            party.field_leader = Some(owner.clone());
            let outfit = costume_bindings[owner].target(2).unwrap().clone();
            for (id, title) in menus
                .titles
                .iter()
                .filter(|(_, title)| &title.character == owner)
            {
                let member = &mut menu
                    .checkpoint
                    .as_mut()
                    .unwrap()
                    .progress_mut()
                    .party
                    .members[index];
                member.titles = [id.clone()].into();
                member.title = id.clone();
                member.costume = outfit.clone();
                menu.page = Page::Titles;
                menu.status = resonance_game::menu::status::Status {
                    title_opacity: 255,
                    ..Default::default()
                };
                assert_eq!(press_menu(&mut menu, Accept.input()), Some(2));
                assert_eq!(menu.member().costume, outfit, "member {owner}, title {id}");

                // Open the separate selector from the status header.
                menu.status.focus = resonance_game::menu::status::Focus::Title;
                menu.step(Down.input());
                menu.step(Default::default());
                assert_eq!(
                    menu.status.focus,
                    resonance_game::menu::status::Focus::Costume
                );
                assert_eq!(press_menu(&mut menu, Accept.input()), Some(2));
                let choices = menu.costumes();
                assert_eq!(choices.len(), 1 + usize::from(title.costume.is_some()));
                let original_party = serde_json::to_value(menu.party()).unwrap();
                menu.step(Down.input());
                menu.step(Default::default());
                assert_eq!(press_menu(&mut menu, Cancel.input()), Some(3));
                assert_eq!(menu.page, Page::Status);
                assert_eq!(
                    serde_json::to_value(menu.party()).unwrap(),
                    original_party,
                    "browsing and cancelling costumes must not change the party"
                );
                assert_eq!(press_menu(&mut menu, Accept.input()), Some(2));
                let original_stats = menu.member().base_stats;
                for (choice, unlocked) in choices.iter().enumerate().rev() {
                    menu.page = Page::Titles;
                    menu.status.row = choice;
                    menu.status.title_opacity = 255;
                    menu.status.title_closing = false;
                    assert_eq!(press_menu(&mut menu, Accept.input()), Some(2));
                    let expected = match unlocked {
                        resonance_game::menu::status::Choice::Default => {
                            let selector = if owner == &character(2) && angel_progress != 0
                                || owner == &character(7) && !presea_recovered
                            {
                                3
                            } else {
                                0
                            };
                            costume_bindings[owner].target(selector).unwrap().clone()
                        }
                        resonance_game::menu::status::Choice::Title(key) => {
                            menus.titles[key].costume.clone().unwrap()
                        }
                    };
                    assert_eq!(
                        menu.member().costume,
                        expected,
                        "member {}, costume {choice}",
                        index + 1
                    );
                    assert_eq!(&menu.member().title, id);
                    assert_eq!(menu.member().base_stats, original_stats);
                    let restored: Party = roundtrip(menu.party());
                    assert_eq!(restored.members[index].costume, expected);
                    assert_eq!(&restored.members[index].title, id);
                }
            }
        }
    }
}
fn ready(session: &FieldSession) -> bool {
    session.dialogue.values().any(readable)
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
        session
            .step(FieldInput {
                pressed_buttons: Buttons::default().with(Button::Accept, interact),
                ..Default::default()
            })
            .unwrap();
        session.events.world.audio_commands.clear();
    }
    assert!(
        reached(session),
        "field {} checkpoint not reached: {:?}",
        session.field,
        session.checkpoint().err()
    );
}

#[test]
#[ignore = "requires locally imported Steam classroom assets; no devices"]
fn skit_playback_suspends_field_and_persists_viewed_state() {
    let skits = Arc::new(common::skits());
    let data: Arc<SessionData> = session_data();
    let mut party = Party::new(&data, Default::default()).unwrap();
    party.formation = formation(&[1, 2, 3]);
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
    session
        .events
        .world
        .party
        .as_mut()
        .unwrap()
        .settings
        .preferences
        .skit_notifications = false;
    let prompt = session.skit_prompt().expect("skit button stays visible");
    assert!(
        !prompt.title_visible,
        "disabled setting hides only the title"
    );
    session
        .events
        .world
        .party
        .as_mut()
        .unwrap()
        .settings
        .preferences
        .skit_notifications = true;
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
    session.events.world.party.as_mut().unwrap().formation.pop();
    session.step(Default::default()).unwrap();
    assert!(
        session.skit_prompt().is_none(),
        "required party member is absent"
    );

    let assets: FieldAssets = common::field(340);
    let mut entry = checkpoint
        .entry(&assets, data.clone(), fields(&[340]))
        .unwrap();
    entry.skits = Some(skits.clone());
    let mut restored = classroom(entry);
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
    let library = common::library();
    let mut snapshot = library.snapshot();
    let (selected, program) =
        resonance_content::skit::document::capture_scenario(&mut snapshot, &key, &|| false)
            .unwrap();
    let selected = Arc::new(selected);
    assert!(
        resonance_game::skit::Prepared::load_one(
            skits.clone(),
            &menu_files(),
            restored.events.resources(),
            &key,
            program.clone(),
        )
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
    let files = resonance_content::prepared::Files::capture_snapshot(
        &snapshot,
        || false,
        resonance_content::diagnostics::Diagnostics::new(true),
    )
    .unwrap();
    let prepared = resonance_game::skit::Prepared::load_one(
        selected,
        &files,
        restored.events.resources(),
        &key,
        program.clone(),
    )
    .unwrap();
    restored
        .events
        .world
        .party
        .as_mut()
        .unwrap()
        .settings
        .preferences
        .skit_notifications = false;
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
    assert!(
        saved
            .progress
            .party
            .viewed_skits
            .contains(&common::original(600))
    );
    for _ in 0..1200 {
        restored.step(Default::default()).unwrap();
    }
    assert!(
        restored.skit_prompt().is_none(),
        "viewed skit was announced again"
    );
    let mut entry = before_playback
        .entry(&assets, data, fields(&[340]))
        .unwrap();
    entry.skits = Some(skits);
    let mut skipped = classroom(entry);
    advance_to(&mut skipped, |s| s.skit_prompt().is_some(), |_, _| false);
    skipped.step(open).unwrap();
    skipped.activate_skit(prepared).unwrap();
    let skip = OpenMenu.input();
    skipped.step(skip).unwrap();
    assert!(
        skipped.active_skit.is_some(),
        "skip was accepted before the opening guard"
    );
    for _ in 0..119 {
        skipped.step(Default::default()).unwrap();
    }
    skipped.step(skip).unwrap();
    assert!(skipped.active_skit.is_none());
    assert!(
        skipped
            .checkpoint()
            .unwrap()
            .progress
            .party
            .viewed_skits
            .contains(&key)
    );
}

#[test]
#[ignore = "requires locally cooked GQSEAF classroom assets; no devices"]
fn classroom_examination_and_rewards_survive_repeated_interaction_and_reload() {
    use std::collections::BTreeMap;
    let data: Arc<SessionData> = session_data();
    let reward_title = data
        .document::<BTreeMap<
            resonance_content::characters::Key,
            resonance_content::resources::NativeBindings<resonance_content::titles::Entry>,
        >>("bindings/titles.jsonc")
        .unwrap()[&character(2)]
        .target(3)
        .unwrap()
        .clone();
    let interact = |session: &mut FieldSession, id| {
        let position = session.events.world.actors[&id].position;
        let approach = [position[0], position[1] - 80., position[2]];
        assert!(
            session.collision().ground_surface(approach).is_some(),
            "target has no reachable approach"
        );
        let player = session
            .events
            .world
            .actors
            .get_mut(&session.events.world.controlled_actor)
            .unwrap();
        player.position = approach;
        player.face(180.);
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
            session
                .step(FieldInput {
                    pressed_buttons: Buttons::default().with(Button::Accept, tick % 30 == 10),
                    ..Default::default()
                })
                .unwrap();
            session.events.world.audio_commands.clear();
            if session.player_has_control() {
                return pages.into_values().collect::<Vec<_>>();
            }
        }
        panic!("interaction {id} did not return control");
    };
    for story in [1000, 2000] {
        let mut party = Party::new(&data, Default::default()).unwrap();
        party.formation = if story == 1000 {
            formation(&[1])
        } else {
            formation(&[1, 2, 3])
        };
        let mut session = classroom(classroom_entry(&data, party, story));
        advance_to(&mut session, FieldSession::player_has_control, |_, _| false);
        assert!(!session.events.world.actors[&202].visible);
        // Consecutive source positions across the hole's interaction boundary.
        for (y, target) in [(492., None), (496., Some(202))] {
            let player = session.events.world.actors.get_mut(&1).unwrap();
            player.position = [-441., y, 0.];
            player.face(180.);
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
            assert!(
                !session.events.world.party.as_ref().unwrap().members[1]
                    .titles
                    .contains(&reward_title)
            );
            continue;
        }
        assert!(hole.iter().any(|p| p.contains("Klutz")));
        assert!(
            session.events.world.party.as_ref().unwrap().members[1]
                .titles
                .contains(&reward_title)
        );
        assert!(
            interact(&mut session, 303)
                .iter()
                .any(|p| p == "Acquired Magic Lens.")
        );
        assert_eq!(
            session.events.world.party.as_ref().unwrap().items[&item(37)],
            1
        );
        let checkpoint = session.checkpoint().unwrap();
        let assets: FieldAssets = common::field(340);
        let mut restored = classroom(
            checkpoint
                .entry(&assets, data.clone(), fields(&[340]))
                .unwrap(),
        );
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
        assert_eq!(
            restored.events.world.party.as_ref().unwrap().items[&item(37)],
            1
        );
        assert!(
            restored.events.world.party.as_ref().unwrap().members[1]
                .titles
                .contains(&reward_title)
        );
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
    let data: Arc<SessionData> = session_data();
    let idle: Vec<_> = [4u16, 0, 0, 0, 0x20ff]
        .into_iter()
        .flat_map(u16::to_be_bytes)
        .collect();
    let idle = Arc::new(symphonia_script::Program::decode(&idle).unwrap());
    for (key, _) in catalog.definitions.iter() {
        let result = (|| -> anyhow::Result<()> {
            let mut snapshot = library.snapshot();
            let (selected, program) =
                resonance_content::skit::document::capture_scenario(&mut snapshot, key, &|| false)?;
            let selected = Arc::new(selected);
            let files = resonance_content::prepared::Files::capture_snapshot(
                &snapshot,
                || false,
                resonance_content::diagnostics::Diagnostics::new(true),
            )?;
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
            world.party = Some(resonance_events::party::Party::new(
                &data,
                Default::default(),
            )?);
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
                for portrait in playback
                    .events
                    .world
                    .skit
                    .as_ref()
                    .unwrap()
                    .portraits
                    .values()
                {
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
                    let tile_size = resonance_content::skit::TILE_SIZE;
                    anyhow::ensure!(
                        portrait.tiles.len()
                            == (asset.size[0].div_ceil(tile_size)
                                * asset.size[1].div_ceil(tile_size))
                                as usize
                            && portrait.tiles.iter().all(|tile| {
                                asset
                                    .images
                                    .get(usize::from(tile.image))
                                    .is_some_and(|image| {
                                        tile.block
                                            < image.size[0].div_ceil(tile_size)
                                                * image.size[1].div_ceil(tile_size)
                                    })
                            }),
                        "portrait references an uncooked image block"
                    );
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
    let actor = session.events.world.actors.get_mut(&player).unwrap();
    actor.position = [-52., -619., 0.];
    actor.face(180.);
    for _ in 0..240 {
        session.step(FieldInput::default()).unwrap();
    }
    let mut binding = None;
    let mut previous_sample = 0.;
    let mut loops = 0;
    for update in 0..535 {
        // Recorded near-camera Dolphin route: down to the front wall, then
        // repeated left/right passes across the classroom's guarded triggers.
        let direction = match update {
            10..40 => [0., -1.],
            90..150 | 310..430 => [1., 0.],
            170..290 | 450..535 => [-1., 0.],
            _ => [0.; 2],
        };
        session
            .step(FieldInput {
                direction,
                ..Default::default()
            })
            .unwrap();
        session.events.world.audio_commands.clear();
        if direction[0] == 0. {
            binding = None;
            continue;
        }
        assert!(
            session.events.world.input_enabled,
            "spurious input lock at update {update}"
        );
        let animation = session.events.world.actors[&player]
            .animation
            .as_ref()
            .unwrap();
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
        session
            .step(FieldInput {
                pressed_buttons: resonance_events::input::Buttons::default()
                    .with(resonance_events::input::Button::Accept, interact),
                ..Default::default()
            })
            .unwrap();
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

    for _ in 0..10 {
        session.step(FieldInput::default()).unwrap();
    }
    assert!(dust.iter().any(|(id, initial)| {
        session.events.world.billboards.get(id).is_some_and(|p| {
            p.position != initial.position
                || p.size != initial.size
                || p.rotation != initial.rotation
        })
    }));
    for _ in 10..20 {
        session.step(FieldInput::default()).unwrap();
    }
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
    advance_to(
        &mut session,
        |s| {
            s.events.world.actors.get(&4).is_some_and(|actor| {
                actor
                    .motion
                    .as_ref()
                    .is_some_and(|motion| motion.target == first_target)
            })
        },
        |s, _| ready(s),
    );
    advance_to(
        &mut session,
        |s| {
            s.events.world.actors[&4]
                .motion
                .as_ref()
                .is_some_and(|motion| motion.target == ramp_target)
        },
        |s, _| ready(s),
    );
    let start = session.events.world.actors[&4].position;
    let mut previous = start;
    let mut climbed = false;
    let mut climbed_facing_path = false;
    for _ in 0..600 {
        session.step(Default::default()).unwrap();
        let actor = &session.events.world.actors[&4];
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
    let actor = &session.events.world.actors[&4];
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
    assert_eq!(session.events.world.actors[&4].position, settled);
}

#[test]
#[ignore = "requires locally cooked GQSEAF classroom assets; no devices"]
fn conversations_wait_for_facing_then_return_smoothly_for_colette_and_a_classmate() {
    let angle_distance = |a: f32, b: f32| ((a - b + 180.).rem_euclid(360.) - 180.).abs();
    for (id, position) in [(2, [-88., -229., 0.]), (305, [-60., -619., 0.])] {
        let mut session = classroom(Default::default());
        advance_to(
            &mut session,
            |s| s.events.world.input_enabled,
            |s, _| ready(s),
        );
        assert!(session.events.world.input_enabled);
        let previous = session.events.world.actors[&id].target_heading;
        let initial_heading = session.events.world.actors[&id].heading;
        // Place the player within interaction range to isolate conversation sequencing.
        let player = session.events.world.actors.get_mut(&1).unwrap();
        player.position = position;
        player.face(180.);
        assert_eq!(session.interaction_target(), Some(id));
        session.step(Accept.input()).unwrap();
        assert!(!session.events.world.input_enabled);
        let request = session.events.world.dialogue[&0].clone();
        assert_eq!(request.opening_actor, Some(id));
        let facing = session.events.world.actors[&id].target_heading;
        let speaker = &session.events.world.actors[&id];
        let player = &session.events.world.actors[&1];
        let expected = (player.position[0] - speaker.position[0])
            .atan2(speaker.position[1] - player.position[1])
            .to_degrees()
            .rem_euclid(360.);
        assert!(
            angle_distance(facing, expected) < 1.,
            "speaker did not face the player"
        );
        let mut outbound_moved = speaker.heading != initial_heading;
        let mut previous_heading = session.events.world.actors[&id].heading;
        for _ in 0..120 {
            if session
                .dialogue
                .get(&0)
                .is_some_and(|p| p.operation.id() == request.operation.id())
            {
                break;
            }
            assert!(
                session.talking.is_empty(),
                "mouth moved before the window opened"
            );
            assert!(request.operation.is_pending());
            assert!(!session.events.world.input_enabled);
            session.step(FieldInput::default()).unwrap();
            let actor = &session.events.world.actors[&id];
            let heading = actor.heading;
            outbound_moved |= heading != previous_heading;
            assert!(angle_distance(heading, previous_heading) <= actor.turn_speed + 0.01);
            assert!(
                angle_distance(heading, facing) <= angle_distance(previous_heading, facing) + 0.01
            );
            previous_heading = heading;
        }
        assert!(outbound_moved, "speaker never turned toward the player");
        assert_eq!(session.events.world.actors[&id].heading, facing);
        // The held conversation uses Lloyd's event idle, which lasts 30 authored frames.
        assert_eq!(
            session.events.world.actors[&1]
                .animation
                .as_ref()
                .unwrap()
                .slot,
            116
        );
        assert!(
            session
                .dialogue
                .get(&0)
                .is_some_and(|p| p.operation.id() == request.operation.id())
        );
        // Let the normal page player reveal, hold, and dismiss the line.
        for _ in 0..1000 {
            if session.events.world.input_enabled {
                break;
            }
            let ready = session
                .dialogue
                .values()
                .any(|p| !p.closed && p.fully_revealed());
            session
                .step(FieldInput {
                    pressed_buttons: Buttons::default().with(Button::Accept, ready),
                    ..Default::default()
                })
                .unwrap();
            if request.operation.is_pending() {
                assert_eq!(session.events.world.actors[&id].target_heading, facing);
            }
        }
        assert!(session.events.world.input_enabled);
        assert_eq!(session.events.world.actors[&id].target_heading, previous);
        assert_ne!(
            session.events.world.actors[&id].heading, previous,
            "return turn snapped"
        );
        for _ in 0..120 {
            let before = session.events.world.actors[&id].heading;
            if angle_distance(before, previous) < 0.01 {
                break;
            }
            session.step(FieldInput::default()).unwrap();
            let actor = &session.events.world.actors[&id];
            let after = actor.heading;
            assert!(
                angle_distance(after, before) <= actor.turn_speed + 0.01,
                "actor {id} jumped from {before} to {after}"
            );
            assert!(angle_distance(after, previous) <= angle_distance(before, previous) + 0.01);
        }
        assert_eq!(session.events.world.actors[&id].heading, previous);
        assert_eq!(
            session.events.world.actors[&1]
                .animation
                .as_ref()
                .unwrap()
                .slot,
            12
        );
    }
}

#[test]
#[ignore = "requires locally imported Steam classroom assets; no devices"]
fn walking_to_the_door_runs_both_choices_and_joins_the_party_once() {
    let fanfare: resonance_content::sound::Key = common::original(2318);
    let assets: FieldAssets = common::field(340);
    let data: Arc<SessionData> = session_data();
    for stay in [false, true] {
        let mut session = classroom(FieldEntry {
            persistent: PersistentState {
                party: Some(Party::new(&data, Default::default()).unwrap()),
                ..Default::default()
            },
            data: Some(data.clone()),
            ..Default::default()
        });
        advance_to(
            &mut session,
            |s| s.events.world.input_enabled,
            |s, _| ready(s),
        );
        assert_eq!(session.story_progress().unwrap(), 1000);
        // Ordinary camera-relative input across the aisle and up to the door.
        // This must detect the registered line; no direct trigger invocation.
        for (direction, updates) in [([-1., 0.], 138), ([0., 1.], 90), ([-1., 0.], 60)] {
            for _ in 0..updates {
                session
                    .step(FieldInput {
                        direction,
                        ..Default::default()
                    })
                    .unwrap();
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
            session
                .step(FieldInput {
                    direction: if move_choice { [0., -1.] } else { [0., 0.] },
                    pressed_buttons: Buttons::default()
                        .with(Button::Accept, !move_choice && ready(&session)),
                    ..Default::default()
                })
                .unwrap();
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
        assert_eq!(
            session.events.world.party.as_ref().unwrap().formation,
            formation(&[1, 2, 3])
        );
        assert_eq!(joins, 1);
        assert!(!session.events.world.actors.contains_key(&2));
        assert!(!session.events.world.actors.contains_key(&3));
        for _ in 0..120 {
            session.step(FieldInput::default()).unwrap();
        }
        assert!(
            session.player_has_control(),
            "completed doorway scene retriggered"
        );
        assert_eq!(
            session.events.world.party.as_ref().unwrap().formation,
            formation(&[1, 2, 3])
        );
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
        if let Some(movie) = &session.events.world.movie
            && movie.operation.is_pending()
        {
            movie.operation.complete(None).unwrap();
        }
        let interact = session
            .dialogue
            .values()
            .any(|d| !d.closed && !d.persistent && d.fully_revealed() && d.voice_finished());
        session
            .step(FieldInput {
                pressed_buttons: Buttons::default().with(Button::Accept, interact),
                ..Default::default()
            })
            .unwrap();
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
    assert_eq!(
        session
            .events
            .memory()
            .read(0x40, symphonia_script::Width::S32)
            .unwrap(),
        1000
    );
    assert_eq!(session.events.world.actors[&1].position, [92., -679., 0.]);
    let camera = session.events.world.field_camera.as_ref().unwrap();
    // At Lloyd's starting position the Steam classroom clamps both X coordinates.
    assert_eq!(camera.position, [66., -1278., 186.]);
    assert_eq!(camera.target, [83., -329., 87.]);
    // The window-side attribute regions select a different script light.
    // The colors match the classroom-lesson-four-silent Dolphin checkpoint.
    for id in [1, 2, 301, 303, 304, 305] {
        let light = session.character_light(id);
        assert_eq!(light.shade, [45; 3], "actor {id}");
        assert_eq!(light.bright, [60; 3], "actor {id}");
    }
    for id in [3, 302, 306] {
        let light = session.character_light(id);
        assert_eq!(light.shade, [48; 3], "actor {id}");
        assert_eq!(light.bright, [64; 3], "actor {id}");
    }
    assert!((session.events.world.actors[&301].position[2] - 27.141).abs() < 0.001);
    // Walk along the clear aisle, then toward NPC 305. Input, collision, and
    // target selection use the same field service as presentation.
    for _ in 0..38 {
        session.step(Left.input()).unwrap();
    }
    for _ in 0..15 {
        session.step(Up.input()).unwrap();
    }
    assert_eq!(session.interaction_target(), Some(305));
    let previous_heading = session.events.world.actors[&305].target_heading;
    session.step(Accept.input()).unwrap();
    assert!(!session.events.world.input_enabled);
    let player = &session.events.world.actors[&1];
    let npc = &session.events.world.actors[&305];
    let expected_heading = (player.position[0] - npc.position[0])
        .atan2(npc.position[1] - player.position[1])
        .to_degrees()
        .rem_euclid(360.)
        .trunc();
    assert_eq!(npc.target_heading, expected_heading);
    let dialogue = &session.events.world.dialogue[&0];
    let text = format!("{:?}", dialogue.body.tokens);
    assert!(text.contains("Let's leave everything to"));
    let operation = dialogue.operation.clone();
    for _ in 0..10 {
        session.step(Right.input()).unwrap();
    }
    assert!(!session.events.world.input_enabled);
    let waiting = session.events.world.actors[&1].position;
    for _ in 0..120 {
        if session
            .dialogue
            .get(&0)
            .is_some_and(|p| p.operation.id() == operation.id())
        {
            break;
        }
        session.step(FieldInput::default()).unwrap();
    }
    assert!(
        session
            .dialogue
            .get(&0)
            .is_some_and(|p| p.operation.id() == operation.id())
    );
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
    assert_eq!(
        session.events.world.actors[&305].target_heading,
        previous_heading
    );
    assert_eq!(session.events.world.actors[&1].position, waiting);
    assert_eq!(
        session
            .events
            .memory()
            .read(0x40, symphonia_script::Width::S32)
            .unwrap(),
        1000
    );
    // Enumerate the other child scripts directly after the ordinary walk
    // above. This covers dialogue/glyph behavior, not their navigation paths.
    let art: resonance_content::font::DialogueArt = cooked("ui/dialogue.jsonc");
    let font: resonance_content::font::BitmapFont = cooked(art.font);
    let mut saw_quote = false;
    for actor in 301..=306 {
        assert!(session.events.interact(actor).unwrap(), "child {actor}");
        let mut saw_dialogue = false;
        for update in 0..3000 {
            session
                .step(FieldInput {
                    pressed_buttons: Buttons::default().with(Button::Accept, update % 30 == 10),
                    ..Default::default()
                })
                .unwrap();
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
    let mut party = Party::new(&data, Default::default()).unwrap();
    party.formation = formation(&[1, 2, 9, 4, 3, 5]);
    party.travel.saved_formation = party.formation.clone();
    let mut persistent = PersistentState {
        party: Some(party),
        ..Default::default()
    };
    for (address, value) in [(0x40, 4_000_000), (0x4c, 1), (0xe0, 3100)] {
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
    assert_eq!(
        field
            .events
            .memory()
            .read(0xe0, symphonia_script::Width::S32)
            .unwrap(),
        3110
    );
    assert_eq!(field.events.world.controlled_actor, 4);
    for _ in 0..60 {
        field.step(Default::default()).unwrap();
    }
    assert_eq!(
        field.events.world.controlled_actor, 4,
        "the script-selected Raine must remain playable"
    );
    assert!(
        field.checkpoint().unwrap().camera.is_none(),
        "a checkpoint leaves this fixed camera for field setup to rebuild"
    );
    press(&mut field, OpenMenu);
    assert!(field.menu.is_some());
    press(&mut field, Cancel);
    assert!(field.menu.is_none());
    assert!(field.player_has_control());
    assert_eq!(
        field.events.world.controlled_actor, 4,
        "closing an unchanged menu preserves Raine"
    );
}
