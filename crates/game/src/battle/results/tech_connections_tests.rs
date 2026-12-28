//! Live Tech commands use current controller connections and commit edits to the battle.
use super::test_support::{
    PreparedFixture, command_visit, enter_battle, formation_keys, native_battle, native_fixture,
    native_handle, native_key, native_session, prepared_fixture_with_party,
};
use super::*;
use crate::battle::command::{self, Input, View};
use crate::menu::{
    MenuAction,
    MenuAction::*,
    Page,
    script::{Catalog, UiState},
    techniques::Recording,
};
use resonance_battle::{
    ActionDefinition, ActionDefinitions, ActionExecution, ActionKey, Control, ControlDefinition,
    NormalAttack, NormalControl, PreparedAttack, PreparedTechnique, TechniqueTarget,
};
use resonance_content::input::{InputChord, PhysicalInput};

const PLUGGED: [bool; 4] = [false, true, false, false];
const NO_PADS: [bool; 4] = [false; 4];

// Public focus codes in menu::tech_focus.
const CHARACTER: i32 = 0;
const LIST: i32 = 2;
const BINDING_ERROR: i32 = 3;
const REPLACE_BINDING: i32 = 4;
const TARGET: i32 = 5;
const SHORTCUTS: i32 = 8;
const ASSIST_CHARACTER: i32 = 9;
const ASSIST_LIST: i32 = 10;

fn tech(f: &PreparedFixture, key: &str) -> i32 {
    f.candidate
        .editor_value(&format!("menu::tech_state::{key}"))
}

fn tech_row(f: &PreparedFixture, slot: usize, id: u16) -> Result<usize> {
    let view = f.candidate.editor_roster(&NO_PADS, &f.battle)?;
    view.technique_list(slot)?
        .iter()
        .position(|&entry| entry == id)
        .context("missing technique")
}

fn tech_step(
    f: &mut PreparedFixture,
    issuer: ActorId,
    action: MenuAction,
) -> Result<(EditorVisit, Option<Cast>)> {
    f.candidate.advance_editor(
        Page::Tech,
        &mut f.battle,
        &NO_PADS,
        issuer,
        (Default::default(), Some(action)),
    )
}

fn tech_ui(f: &PreparedFixture) -> &UiState {
    &f.candidate.editor().unwrap().ui
}

#[test]
fn tech_and_bindings_mod_share_the_active_roster_and_unison_cursor() -> Result<()> {
    let mut f = native_fixture(
        &[1, 2, 3, 4, 5],
        |party, _, _| {
            party.settings.battle_controls = [0; 4];
            Ok(())
        },
        |actors, setup| {
            setup.story = crate::menu::unison::UNLOCK_STORY as u32;
            native_battle(actors)
        },
    )?;
    f.candidate.open_editor(&f.battle, Page::Tech, i32::MAX)?;
    assert_eq!(f.candidate.editor_character(), Some(0));
    f.candidate.open_editor(&f.battle, Page::Unison, 3)?;
    assert_eq!(f.candidate.editor_character(), Some(0));
    f.edit(Right)?;
    // Interrupt Unison before Cancel and open Tech with the retained member.
    let ui = tech_ui(&f).retained();
    f.candidate.leave_editor();
    f.candidate.begin_editor(Page::Tech, &f.battle, ui)?;
    assert_eq!(f.candidate.editor_character(), Some(1));
    f.edit(NextTab)?;
    let retained = tech_ui(&f).retained();
    assert_eq!(retained.get("menu::battle_state::character", -1), 2);
    assert_eq!(retained.get("menu::unison_state::slot", -1), 1);

    // The mod starts in the list. Cycling back must skip the fifth member.
    f.candidate
        .set_menu_scripts(Arc::new(Catalog::arte_bindings_demo()?));
    f.candidate.open_editor(&f.battle, Page::Tech, 0)?;
    assert_eq!(tech(&f, "columns"), 1);
    assert_eq!(tech(&f, "focus"), LIST);
    assert!(!f.edit(PreviousTab)?.closed);
    assert!(f.edit(Cancel)?.closed);
    assert_eq!(tech(&f, "character"), 3);
    Ok(())
}

fn attack(actions: &mut ActionDefinitions, normal: Option<NormalAttack>) -> ActionKey {
    actions.insert(ActionDefinition {
        normal,
        execution: ActionExecution::Attack(PreparedAttack::new(1)),
        tp_cost: u16::from(normal.is_none()),
    })
}

pub(super) fn fixture_technique(
    actions: &mut ActionDefinitions,
    id: u32,
    target: TechniqueTarget,
) -> Result<PreparedTechnique> {
    Ok(PreparedTechnique {
        action: attack(actions, None),
        catalogue: TechniqueId(native_handle::<ArteEntry>(native_session(), id)?),
        capabilities: resonance_battle::TechniqueCapabilities {
            target,
            ..Default::default()
        },
        player_range: [0., 1000.],
        ai_range: [0., 1000.],
        element: None,
    })
}

pub(super) fn fixture_control(actions: &mut ActionDefinitions) -> Arc<ControlDefinition> {
    Arc::new(ControlDefinition {
        normals: NormalAttack::ALL.map(|kind| NormalControl {
            action: attack(actions, Some(kind)),
            continuation: Default::default(),
            reach: 1.,
            minimum_reach: 0.,
        }),
        walk_speed: 1.,
        run_speed: 2.,
        turn_ticks: 1,
        motions: None,
    })
}

fn control_fixture() -> Result<PreparedFixture> {
    native_fixture(
        &[1, 2, 3],
        |party, session, _| {
            party.settings.battle_controls = [0, 2, 0, 2];
            party.members[2].techniques.insert(native_key(session, 1)?);
            Ok(())
        },
        |mut actors, _| {
            use resonance_battle::{ActorSetup, PreparedBattle};
            actors[1].availability = resonance_battle::ActorAvailability::Absent;
            actors[2].control_slot = resonance_battle::ControllerPort::Three;
            let mut actions = ActionDefinitions::default();
            let mut setups = vec![ActorSetup::default(); actors.len()];
            setups[2].control = Some(fixture_control(&mut actions));
            let ally = fixture_technique(&mut actions, 1, TechniqueTarget::Ally)?;
            setups[2].techniques.push(ally);
            PreparedBattle::new(actors.into_iter().zip(setups).collect(), actions, 1)?.finish()
        },
    )
}

#[test]
fn ally_confirmation_queues_the_selected_live_actor_and_preserves_the_issuer() -> Result<()> {
    let mut f = control_fixture()?;
    f.candidate
        .set_menu_scripts(Arc::new(Catalog::arte_bindings_demo()?));
    let issuer = f.candidate.setup.actors[0].0;
    let caster = f.candidate.setup.actors[2].0;
    f.candidate.open_editor(&f.battle, Page::Tech, 1)?;
    for action in [Menu, Down, Down] {
        assert!(!f.edit(action)?.closed);
        assert_eq!(tech(&f, "focus"), TARGET);
    }
    assert_eq!(tech(&f, "target"), 1);
    assert_eq!(f.battle.pending_technique(caster), None);
    let (visit, cast) = tech_step(&mut f, issuer, Confirm)?;
    assert!(visit.closed);
    assert_eq!(cast, Some(Cast::Ally));
    assert_eq!(f.battle.pending_technique_target(caster), Some(caster));
    assert_eq!(
        f.battle.pending_technique_issuer(caster),
        Some(f.battle.actors()[issuer.index()].control_slot)
    );
    Ok(())
}

fn bind_f11(f: &mut PreparedFixture, owner: usize) -> Result<InputChord> {
    let chord = InputChord(vec![PhysicalInput::Key("F11".into())]);
    let arte: ArteKey = native_key(&f.candidate.session, 1)?;
    let party = &mut f.candidate.party;
    party.members[0].techniques.insert(arte.clone());
    let target = resonance_events::party::TechniqueShortcut {
        character: party.members[0].character.clone(),
        technique: arte,
    };
    party
        .record_arte_binding(owner, target, chord.clone(), None)
        .map_err(anyhow::Error::msg)?;
    Ok(chord)
}

#[test]
fn a_battle_binding_transfer_commits_alone_and_rolls_back_with_a_second_edit() -> Result<()> {
    let mut f = control_fixture()?;
    let chord = bind_f11(&mut f, 0)?;
    let catalog = crate::menu::script::test_controller(
        "tech",
        "update(ui::action());",
        r#"let id = tech::arte(1, 0).id;
        if ui::action() == Action::Confirm {
            tech::edit(1, id, tech::Operation::Record(0));
        } else if ui::action() == Action::Alternate {
            if tech::binding(0, 1, id) == tech::Binding::Valid && tech::binding(1, 1, id) == tech::Binding::Empty {
                tech::edit(1, id, tech::Operation::ClearBinding(0));
            }
        } else if tech::finish_binding(true) && ui::action() == Action::Details {
            tech::control(1, 1);
        }"#,
    )?;
    f.candidate.set_menu_scripts(Arc::new(catalog));
    f.candidate.open_editor(&f.battle, Page::Tech, 1)?;
    f.edit(Confirm)?;
    f.candidate.capture_keys(&["F11"]);
    let previous = f.candidate.party.arte_binding_target(0, &chord).unwrap();

    // Both branches start at the same confirmation prompt.
    let mut mixed = f.candidate.clone();
    let result = mixed.update_editor(&mut f.battle, Some(Details));
    let error = result.err().context("mixed battle transaction accepted")?;
    assert!(format!("{error:#}").contains("finish the current Tech transaction first"));
    for (party, slot) in [(mixed.menu_party(), 1), (mixed.persistent_party(), 2)] {
        assert_eq!(
            party.arte_binding_target(0, &chord).as_ref(),
            Some(&previous)
        );
        assert_eq!(party.settings.battle_controls[slot], 0);
    }
    let actor = mixed.setup.actors[2].0;
    assert_eq!(f.battle.actors()[actor.index()].control, Control::Manual);

    assert!(f.edit(Right)?.changed);
    for party in [f.candidate.menu_party(), f.candidate.persistent_party()] {
        assert_eq!(
            party.arte_binding_target(0, &chord).unwrap().character,
            party.members[2].character
        );
    }
    assert!(f.edit(Alternate)?.changed);
    assert_eq!(f.candidate.party.arte_binding_target(0, &chord), None);
    Ok(())
}

#[test]
fn failed_tech_layout_discards_the_preview_and_the_live_control_edit() -> Result<()> {
    let mut f = control_fixture()?;
    let catalog = crate::menu::script::test_controller(
        "tech",
        "page::paint();",
        "page::paint(); if tech::roster(1).mode == 1 { tech::control(1, 0); }",
    )?;
    f.candidate.set_menu_scripts(Arc::new(catalog));
    let actor = f.candidate.setup.actors[2].0;
    f.candidate.open_editor(&f.battle, Page::Tech, 1)?;
    tech_step(&mut f, actor, Up)?;
    let before = tech_ui(&f).clone();
    let error = tech_step(&mut f, actor, Details)
        .err()
        .context("projection mutation was accepted")?;
    assert!(format!("{error:#}").contains("page mutation outside an admitted input update"));
    assert_eq!(tech_ui(&f), &before);
    assert_eq!(f.candidate.menu_party().settings.battle_controls[1], 0);
    assert_eq!(
        f.candidate.persistent_party().settings.battle_controls[2],
        0
    );
    assert_eq!(f.battle.actors()[actor.index()].control, Control::Manual);
    Ok(())
}

#[test]
fn control_mode_uses_saved_formation_slot_with_an_absent_member() -> Result<()> {
    let mut f = control_fixture()?;
    let actor = f.candidate.setup.actors[2].0;
    for expected in [Control::Manual, Control::SemiAuto] {
        f.candidate
            .show_or_cycle_control_mode(&mut f.battle, actor)?;
        assert_eq!(f.battle.actors()[actor.index()].control, expected);
    }
    assert_eq!(
        f.candidate.persistent_party().settings.battle_controls,
        [0, 2, 1, 2]
    );
    assert_eq!(
        f.candidate.persistent_party().formation,
        formation_keys(&f.candidate.session, &[1, 2, 3])?
    );
    // Genis is the second visible member, still controlled by the third pad.
    f.candidate.open_editor(&f.battle, Page::Tech, 1)?;
    let view = f.candidate.editor_roster(&NO_PADS, &f.battle)?;
    assert_eq!(view.control_mode_at(1), 1);
    assert_eq!(tech(&f, "focus"), SHORTCUTS);
    for action in [Up, Up, Left] {
        tech_step(&mut f, actor, action)?;
    }
    assert_eq!(f.battle.actors()[actor.index()].control, Control::Manual);
    assert_eq!(
        f.candidate.persistent_party().settings.battle_controls,
        [0, 2, 0, 2]
    );
    Ok(())
}

#[test]
#[ignore = "requires prepared battle assets; CPU only"]
fn control_modes_preserve_command_navigation_and_live_and_saved_edits() -> Result<()> {
    use command::{Command, Event};
    use resonance_battle::ControllerPort;

    let mut f = fixture()?;
    let actor = f.candidate.setup.actors[0].0.index();
    let start = |input: Input| Input {
        control_mode: true,
        ..input
    };
    let start_confirm = start(Input::confirm());
    let selected = |f: &PreparedFixture| {
        f.candidate
            .command_script()
            .unwrap()
            .value("menu::battle_state::selected")
    };
    command(&mut f, Input::open())?;
    let strip = command(&mut f, Input::step(1))?;
    assert_eq!(selected(&f), Some(Command::Unison as i32));
    assert_eq!(strip.enabled & Command::Unison.mask(), 0);
    let (frame, events) = command_visit(&mut f, start_confirm)?;
    assert_eq!(events, [Event::Cue(1), Event::Cue(4)]);
    assert_eq!(frame.actors[actor].control_label_ticks, 60);
    assert_eq!(frame.actors[actor].control, Control::Manual);
    assert_eq!(f.candidate.party.settings.battle_controls, [0, 2, 0, 0]);

    command_visit(
        &mut f,
        Input {
            controller: ControllerPort::Two,
            ..start(Input::default())
        },
    )?;
    assert_eq!(f.battle.actors()[actor].control, Control::Manual);
    command(&mut f, Input::step(-1))?;
    assert_eq!(selected(&f), Some(Command::Tech as i32));
    assert_eq!(
        command(&mut f, Input::confirm())?.view,
        View::Editor(Page::Tech)
    );
    f.press(Up)?;
    f.press(Details)?;
    assert_eq!(f.battle.actors()[actor].control, Control::SemiAuto);
    assert_eq!(f.candidate.party.settings.battle_controls, [1, 2, 0, 0]);
    assert_eq!(command(&mut f, Input::shared(Cancel))?.view, View::Strip);
    command(&mut f, start(Input::default()))?;
    assert_eq!(f.battle.actors()[actor].control, Control::Auto);
    assert_eq!(f.candidate.party.settings.battle_controls, [2, 2, 0, 0]);
    let (frame, events) = command_visit(&mut f, start(Input::cancel()))?;
    assert_eq!(
        events,
        [
            Event::Cue(1),
            Event::Cue(3),
            Event::VoiceStreamsPaused(false)
        ]
    );
    assert!(f.lifecycle.command_frame().is_none());
    assert_eq!(frame.actors[actor].control, Control::Manual);

    // Reopening on the last tick lets Start cycle while A enters the selected command.
    for _ in 0..59 {
        command_visit(&mut f, Input::default())?;
    }
    assert_eq!(f.battle.actors()[actor].control_label_ticks, 1);
    command(&mut f, Input::open())?;
    assert_eq!(
        command(&mut f, start_confirm)?.view,
        View::Editor(Page::Tech)
    );
    assert_eq!(f.battle.actors()[actor].control_label_ticks, 60);
    assert_eq!(f.battle.actors()[actor].control, Control::SemiAuto);
    assert_eq!(f.candidate.party.settings.battle_controls, [1, 2, 0, 0]);
    command(&mut f, Input::shared(Cancel))?;
    command_visit(&mut f, Input::cancel())?;

    for _ in 0..60 {
        command_visit(&mut f, Input::default())?;
    }
    assert_eq!(f.battle.actors()[actor].control_label_ticks, 0);
    command(&mut f, Input::open())?;
    let (frame, _) = command_visit(&mut f, start(Input::default()))?;
    assert_eq!(frame.actors[actor].control_label_ticks, 60);
    assert_eq!(frame.actors[actor].control, Control::SemiAuto);
    Ok(())
}

fn fixture() -> Result<PreparedFixture> {
    let mut fixture =
        prepared_fixture_with_party(&[1, 3], 2, &[(1, 1), (3, 66)], |party, session, _| {
            party.settings.battle_controls = [0, 2, 0, 0];
            for (member, id) in [(0, 1), (2, 66)] {
                let key = native_key(session, id)?;
                party.members[member].set_active_shortcuts([Some(key), None, None, None]);
            }
            Ok(())
        })?;
    enter_battle(&mut fixture.candidate, &mut fixture.battle)?;
    Ok(fixture)
}

#[test]
#[ignore = "requires locally cooked battle assets; CPU only"]
fn tech_page_uses_live_cost_and_rejects_unaffordable_confirmation() -> Result<()> {
    use resonance_battle::EquipmentReplacement;
    let mut f = fixture()?;
    let fire_ball: ArteKey = native_key(&f.candidate.session, 66)?;
    let fire_ball_ui = f.candidate.menus.arte_ui_handle(&fire_ball)?;
    let actor = f.candidate.actor_for(3)?;
    let original_conditions = f.battle.actors()[actor.index()].conditions.clone();
    let mut equipped = f.candidate.party.members[2].clone();
    const FAIRY_RING: u16 = 407;
    equipped.equipment[3] = Some(native_key(&f.candidate.session, u32::from(FAIRY_RING))?);
    let (mut attributes, conditions) =
        crate::battle::party::loadout(&f.candidate.menus, &equipped, &f.candidate.session)?
            .equipment_attributes(&equipped, &original_conditions, false)?;
    attributes.max_tp = 3;
    f.battle
        .replace_equipment_batch(vec![EquipmentReplacement {
            actor,
            attributes,
            conditions,
            equipment: None,
        }])?;
    f.candidate.open_editor(&f.battle, Page::Tech, 1)?;
    assert_eq!(tech(&f, "focus"), LIST);
    let row = tech_row(&f, 1, fire_ball_ui)?;
    let ui = f.candidate.script.screen.as_mut().unwrap().ui_mut();
    ui.set_instance("menu::tech_state::row", row as i32);
    let view = f.candidate.editor_roster(&NO_PADS, &f.battle)?;
    assert_eq!(tech(&f, "columns"), 2);
    assert_eq!(view.technique_cost(2, fire_ball_ui), Some(3));
    assert!(view.ready(2, fire_ball_ui));
    assert_eq!(view.technique_cost(2, u16::MAX), None);
    assert!(!view.ready(2, u16::MAX));
    let id = f.candidate.technique_handle(&fire_ball)?;
    let action = f.battle.prepared_technique(actor, id).unwrap().action;
    for enabled in [false, true] {
        let (visit, cast) = tech_step(&mut f, actor, Menu)?;
        assert!(visit.changed && !visit.closed && cast.is_none());
        assert_eq!(f.battle.technique_enabled(actor, action), enabled);
        assert_eq!(
            f.candidate.party.members[2]
                .disabled_techniques
                .contains(&fire_ball),
            !enabled
        );
    }
    let (visit, cast) = tech_step(&mut f, actor, Confirm)?;
    assert!(visit.closed);
    let Some(Cast::Enemy(target)) = cast else {
        anyhow::bail!("Tech did not request an enemy target");
    };
    assert_eq!(target.technique, id);
    f.battle.project_command_target(None)?;
    assert_eq!(
        f.battle.actors()[actor.index()].tp,
        3,
        "selecting a target has not started a cast"
    );

    let attributes = f.battle.actors()[actor.index()].equipment.clone();
    f.battle
        .replace_equipment_batch(vec![EquipmentReplacement {
            actor,
            attributes,
            conditions: original_conditions,
            equipment: None,
        }])?;
    let view = f.candidate.editor_roster(&NO_PADS, &f.battle)?;
    assert_eq!(view.technique_cost(2, fire_ball_ui), Some(7));
    assert!(!view.ready(2, fire_ball_ui));
    let before = tech_ui(&f).clone();
    let (visit, cast) = tech_step(&mut f, actor, Confirm)?;
    assert_eq!(visit.cue, Some(symphonia_constants::ServiceCue::Error));
    assert!(!visit.closed && cast.is_none());
    assert_eq!(tech_ui(&f), &before);
    assert_eq!(f.battle.actors()[actor.index()].tp, 3);
    Ok(())
}

fn command(f: &mut PreparedFixture, input: Input) -> Result<command::Frame> {
    command_visit(f, input)?;
    f.lifecycle
        .command_frame()
        .context("Tech command frame is missing")
}

#[test]
#[ignore = "requires locally cooked battle assets; CPU only"]
fn stock_tech_edits_directional_and_assist_slots_in_the_live_battle() -> Result<()> {
    use resonance_battle::{BattleInput, ControlInput};
    let mut f = fixture()?;
    let owner = f.candidate.setup.actors[0].0;
    let caster = f.candidate.setup.actors[1].0;
    let fire_ball: ArteKey = native_key(&f.candidate.session, 66)?;
    let fire_ball_ui = f.candidate.menus.arte_ui_handle(&fire_ball)?;
    let neutral = f.candidate.party.members[0].shortcut(0).unwrap();
    f.open_command(command::Command::Tech)?;
    assert_eq!(f.view(), View::Editor(Page::Tech));
    let cursor = |f: &PreparedFixture| (tech(f, "focus"), tech(f, "slot"));
    assert_eq!(cursor(&f), (SHORTCUTS, 0));
    assert_eq!(tech(&f, "columns"), 1);
    f.press(Alternate)?;
    assert!(f.candidate.party.members[0].active_shortcuts()[0].is_none());
    f.press(Down)?;
    f.press(Confirm)?;
    assert_eq!(cursor(&f), (LIST, 1));
    f.press(Confirm)?;
    assert_eq!(tech(&f, "focus"), SHORTCUTS);
    let owner_member = &f.candidate.party.members[0];
    assert_eq!(owner_member.shortcut(1), Some(neutral));
    let first: ArteKey = native_key(&f.candidate.session, 1)?;
    assert_eq!(owner_member.active_shortcuts()[1], Some(first));

    // The fifth shortcut belongs to the manual player but casts Genis's arte.
    for action in [Down, Down, Down, Confirm] {
        f.press(action)?;
    }
    assert_eq!(cursor(&f), (ASSIST_CHARACTER, 4));
    f.press(Right)?;
    f.press(Confirm)?;
    assert_eq!(tech(&f, "focus"), ASSIST_LIST);
    assert_eq!(tech(&f, "assist"), 1);
    assert_eq!(tech(&f, "columns"), 2);
    let row = tech_row(&f, 1, fire_ball_ui)?;
    for _ in 0..row / 2 {
        f.press(Down)?;
    }
    if row % 2 != 0 {
        f.press(Right)?;
    }
    assert_eq!(tech(&f, "row"), row as i32);
    f.press(Confirm)?;
    assert_eq!(tech(&f, "focus"), SHORTCUTS);
    let saved = f.candidate.persistent_party();
    let assist = saved.members[0].shortcut(4).unwrap();
    assert_eq!(assist.character, saved.members[2].character);
    assert_eq!(assist.technique, fire_ball);
    // Both the directional command and the remote assist use dynamic assignments.
    assert_eq!(saved.members[0].arte_bindings.len(), 2);
    assert_eq!(saved.members[0].recorded_bindings().count(), 0);
    let assist_id = f.candidate.technique_handle(&assist.technique)?;
    let assist_actor = Candidate::tech_actor(&f.candidate.setup, &assist.character)?;
    assert!(!f.candidate.capturing_arte_binding());
    assert_eq!(command(&mut f, Input::shared(Cancel))?.view, View::Strip);
    command_visit(&mut f, Input::cancel())?;
    let mut input = ControlInput::neutral(owner);
    input.assigned_assist = Some((assist_actor, assist_id));
    let cues = f
        .candidate
        .world_update(&mut f.battle, BattleInput::from(input))?;
    assert!(cues.contains(&resonance_battle::Cue::TechniqueQueued { actor: caster }));
    let facts = &f.battle.ledger().achievements[owner.index()];
    assert_eq!(facts.assist_commands, 1);
    let snapshot = f.candidate.snapshot_party(&f.battle)?;
    assert_eq!(snapshot.members[0].shortcut(4), Some(assist));
    Ok(())
}

fn page_visit(
    f: &mut PreparedFixture,
    connected: [bool; 4],
    input: crate::menu::Input,
) -> Result<(UiState, bool)> {
    let frame = command(
        f,
        Input {
            connected,
            shared_menu: input,
            ..Default::default()
        },
    )?;
    assert_eq!(frame.view, View::Editor(Page::Tech));
    assert_eq!(frame.connected, connected);
    let state = tech_ui(f);
    let available = f
        .candidate
        .editor_roster(&frame.connected, &f.battle)?
        .shortcut_count(state.get("menu::tech_state::character", -1).try_into()?)
        == 4;
    Ok((state.clone(), available))
}

fn open_character(f: &mut PreparedFixture, connected: [bool; 4], bindings: bool) -> Result<()> {
    if bindings {
        f.candidate
            .set_menu_scripts(Arc::new(Catalog::arte_bindings_demo()?));
    }
    let mut memory = command::Memory::default();
    memory.ui.retain("menu::battle_state::character", 1);
    f.lifecycle.restore_menu_memory(memory);
    for input in [Input::open(), Input::default(), Input::confirm()] {
        command(f, Input { connected, ..input })?;
    }
    page_visit(f, connected, Some(Up))?;
    assert_eq!(tech(f, "character"), 1);
    assert_eq!(tech(f, "focus"), CHARACTER);
    assert_eq!(tech(f, "columns"), if bindings { 1 } else { 2 });
    Ok(())
}

#[test]
#[ignore = "requires locally cooked battle assets; CPU only"]
fn tech_opening_recovers_cursor_memory_outside_the_active_party() -> Result<()> {
    let mut f = prepared_fixture_with_party(&[1, 3, 2, 4, 5], 40, &[], |_, _, _| Ok(()))?;
    enter_battle(&mut f.candidate, &mut f.battle)?;
    command(&mut f, Input::open())?;
    assert_eq!(f.candidate.persistent_party().formation.len(), 5);
    for (remembered, expected) in [(0, 0), (3, 3), (4, 0), (6, 0), (i32::MAX, 0), (-1, 0)] {
        let mut memory = command::Memory::default();
        memory
            .ui
            .retain("menu::battle_state::character", remembered);
        f.lifecycle.restore_menu_memory(memory);
        let frame = command(&mut f, Input::confirm())?;
        assert_eq!(frame.view, View::Editor(Page::Tech));
        assert_eq!(tech(&f, "character"), expected);
        let frame = command(&mut f, Input::shared(Cancel))?;
        assert!(matches!(frame.view, View::Strip));
        assert!(!f.battle.is_diagnostic());
    }
    Ok(())
}

#[test]
#[ignore = "requires prepared battle assets; CPU only"]
fn connections_refresh_an_open_page_and_cancel_returns_to_the_command_strip() -> Result<()> {
    let mut f = fixture()?;
    open_character(&mut f, PLUGGED, false)?;
    let controls = f.candidate.party.settings.battle_controls;
    let (state, available) = page_visit(&mut f, PLUGGED, None)?;
    assert!(!available);
    // The suspended strip has its own animation clocks. Its updates
    // must not change any of the editor's typed slots.
    let mut strip = f.candidate.command_script().unwrap().ui.clone();
    for (connected, action, can_open) in [
        (NO_PADS, None, true),
        (PLUGGED, None, false),
        (PLUGGED, Some(Menu), false),
    ] {
        let (retained, available) = page_visit(&mut f, connected, action)?;
        assert_eq!(available, can_open);
        for key in [
            "menu::battle_state::selection_age",
            "menu::battle_state::trail_age",
        ] {
            strip.set_instance(key, strip.get(key, -1) + 1);
        }
        assert_eq!(f.candidate.command_script().unwrap().ui, strip);
        assert_eq!(retained, state);
    }
    let (opened, _) = page_visit(&mut f, NO_PADS, Some(Menu))?;
    assert!(opened.get("menu::tech_state::directions_only", 0) != 0);
    assert_eq!(opened.get("menu::tech_state::focus", -1), SHORTCUTS);
    let (retained, available) = page_visit(&mut f, PLUGGED, None)?;
    assert!(!available && retained.get("menu::tech_state::directions_only", 0) != 0);
    let (panel, _) = page_visit(&mut f, PLUGGED, Some(Cancel))?;
    assert_eq!(panel.get("menu::tech_state::directions_only", -1), 0);
    assert_eq!(panel.get("menu::tech_state::focus", -1), CHARACTER);
    let closed = command(
        &mut f,
        Input {
            connected: PLUGGED,
            shared_menu: Some(Cancel),
            ..Default::default()
        },
    )?;
    assert!(matches!(closed.view, View::Strip));
    assert_eq!(f.candidate.party.settings.battle_controls, controls);
    Ok(())
}

#[test]
#[ignore = "requires prepared battle assets; CPU only"]
fn control_edits_update_live_actors_and_gate_auto_shortcuts() -> Result<()> {
    let mut f = fixture()?;
    open_character(&mut f, NO_PADS, false)?;
    let actor = f.candidate.actor_for(3)?;
    for (saved, live) in [
        (0, Control::Manual),
        (1, Control::SemiAuto),
        (2, Control::Auto),
    ] {
        page_visit(&mut f, NO_PADS, Some(Details))?;
        assert_eq!(f.candidate.party.settings.battle_controls[1], saved);
        assert_eq!(f.battle.actors()[actor.index()].control, live);
        assert_eq!(page_visit(&mut f, NO_PADS, None)?.1, live == Control::Auto);
    }
    assert!(!page_visit(&mut f, PLUGGED, None)?.1);
    assert!(page_visit(&mut f, NO_PADS, None)?.1);
    Ok(())
}

#[test]
#[ignore = "requires locally cooked battle assets; CPU only"]
fn battle_target_navigation_stays_within_the_active_roster() -> Result<()> {
    let mut f = prepared_fixture_with_party(&[1, 3, 2, 4, 5], 2, &[(3, 66)], |party, _, _| {
        party.settings.battle_controls = [0, 2, 0, 0];
        Ok(())
    })?;
    enter_battle(&mut f.candidate, &mut f.battle)?;
    let actor = f.candidate.actor_for(3)?;
    f.candidate.open_editor(&f.battle, Page::Tech, 1)?;
    // Exercise the shared recipient panel against the actual battle roster,
    // which contains only the first four of the five saved party members.
    let ui = f.candidate.script.screen.as_mut().unwrap().ui_mut();
    ui.set_instance("menu::tech_state::focus", TARGET);
    ui.set_instance("menu::tech_state::target", 0);
    let view = f.candidate.editor_roster(&NO_PADS, &f.battle)?;
    assert_eq!(view.party_count(), 4);
    assert_eq!(view.party.formation.len(), 5);
    for action in [Right, Down, Down, Down, Down] {
        let (visit, cast) = tech_step(&mut f, actor, action)?;
        assert!(!visit.closed && cast.is_none());
        assert!(tech(&f, "target") < 4);
    }
    assert_eq!(tech(&f, "target"), 3);
    assert_eq!(f.battle.pending_technique(actor), None);
    Ok(())
}

#[test]
#[ignore = "requires locally cooked battle assets; exercises live recording, execution and save projection"]
fn recorded_auto_arte_combo_replacement_survives_casting_and_save_projection() -> Result<()> {
    use resonance_battle::{BattleInput, ControlInput};
    let mut f = fixture()?;
    let fire_ball: ArteKey = native_key(&f.candidate.session, 66)?;
    let fire_ball_ui = f.candidate.menus.arte_ui_handle(&fire_ball)?;
    let fire_ball_core = f.candidate.technique_handle(&fire_ball)?;
    let actor = f.candidate.actor_for(3)?;
    let prepared = f.battle.prepared_technique(actor, fire_ball_core).unwrap();
    let action = prepared.action;
    let original_shortcuts = f.candidate.party.members[2].active_shortcuts();
    let chord = bind_f11(&mut f, 2)?;
    open_character(&mut f, NO_PADS, true)?;
    f.press(Down)?;
    let row = tech_row(&f, 1, fire_ball_ui)?;
    for _ in 0..row {
        f.press(Down)?;
    }
    // Disable autonomous Fire Ball use so its eventual cast proves the recorded command path.
    f.press(Alternate)?;
    assert!(!f.battle.technique_enabled(actor, action));
    let record = |f: &mut PreparedFixture, keys: &[&str]| -> Result<UiState> {
        f.press(Confirm)?;
        f.candidate.capture_keys(keys);
        // A neutral visit lets the controller resolve the physical recording.
        Ok(page_visit(f, NO_PADS, None)?.0)
    };
    let count = |f: &PreparedFixture, member: usize| {
        f.candidate.party.members[member]
            .recorded_bindings()
            .count()
    };
    let accepted = record(&mut f, &["Escape"])?;
    assert_eq!(accepted.get("menu::tech_state::message", -1), 1);
    for (keys, reason) in [
        (&["Space"][..], "Attack"),
        (&["ShiftLeft", "Tab"], "overlay"),
    ] {
        let rejected = record(&mut f, keys)?;
        assert_eq!(rejected.get("menu::tech_state::focus", -1), BINDING_ERROR);
        let binding = &f.candidate.editor().unwrap().drafts().arte_binding;
        assert!(matches!(binding, Recording::Rejected(message) if message.contains(reason)));
        assert_eq!(count(&f, 2), 2);
        f.press(Cancel)?;
    }
    f.press(Details)?;
    let pending = record(&mut f, &["F11"])?;
    assert_eq!(pending.get("menu::tech_state::focus", -1), REPLACE_BINDING);
    assert_eq!(pending.get("menu::tech_state::yes", -1), 0);
    let Recording::Conflict(binding) = &f.candidate.editor().unwrap().drafts().arte_binding else {
        panic!("expected binding conflict");
    };
    assert_eq!(
        binding.previous.character,
        native_key::<CharacterEntry>(&f.candidate.session, 1)?
    );
    assert_eq!(count(&f, 2), 1);
    f.press(Confirm)?;
    let target = |f: &PreparedFixture| f.candidate.party.arte_binding_target(2, &chord).unwrap();
    assert_eq!(target(&f).character, f.candidate.party.members[0].character);
    record(&mut f, &["F11"])?;
    f.press(Right)?;
    f.press(Confirm)?;
    assert_eq!(target(&f).character, f.candidate.party.members[2].character);
    record(&mut f, &["Enter", "KeyW"])?;
    assert_eq!(count(&f, 2), 1);
    f.press(Details)?;
    assert_eq!(count(&f, 2), 0);
    record(&mut f, &["Escape"])?;
    let frame = command(&mut f, Input::shared(Cancel))?;
    assert!(matches!(frame.view, View::Strip));
    command_visit(&mut f, Input::cancel())?;
    assert!(f.lifecycle.command_frame().is_none());
    assert_eq!(
        f.candidate.party.members[2].active_shortcuts(),
        original_shortcuts
    );
    let uses = |f: &PreparedFixture| f.battle.technique_uses(actor, fire_ball_core).unwrap();
    let prior_uses = uses(&f);
    let mut input = ControlInput::neutral(actor);
    input.assigned_arte = Some(fire_ball_core);
    f.candidate.world_update(&mut f.battle, input.into())?;
    for _ in 0..600 {
        if uses(&f) > prior_uses {
            break;
        }
        f.candidate
            .world_update(&mut f.battle, BattleInput::default())?;
    }
    assert_eq!(uses(&f), prior_uses + 1);
    let saved = f.candidate.snapshot_party(&f.battle)?;
    let loaded: Party = serde_json::from_slice(&serde_json::to_vec(&saved)?)?;
    assert_eq!(loaded.members[2].active_shortcuts(), original_shortcuts);
    assert_eq!(loaded.members[2].recorded_bindings().count(), 1);
    assert!(
        loaded.members[2]
            .recorded_bindings()
            .any(|b| b.technique == fire_ball
                && b.chord == InputChord(vec![PhysicalInput::Key("Escape".into())]))
    );
    Ok(())
}
