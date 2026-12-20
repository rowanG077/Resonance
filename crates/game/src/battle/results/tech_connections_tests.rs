//! Live Tech commands use current controller connections and commit edits to the battle.
use super::{test_support::*, *};
use crate::common::tech::Focus;
use crate::menu::{MenuAction::*, script::Catalog, techniques::Recording};
use resonance_battle::TechniqueTarget;
use resonance_content::input::{InputChord, PhysicalInput};

const PLUGGED: [bool; 4] = [false, true, false, false];
const NO_PADS: [bool; 4] = [false; 4];

impl Scenario {
    fn tech(&self, key: &str) -> i32 {
        self.ui_value(&format!("menu::tech_state::{key}"))
    }

    fn tech_row(&self, slot: usize, id: u16) -> Result<usize> {
        let view = self.roster(&NO_PADS)?;
        view.technique_list(slot)?
            .iter()
            .position(|&entry| entry == id)
            .context("missing technique")
    }

    fn tech_step(&mut self, issuer: ActorId, action: MenuAction) -> Result<(Visit, Option<Cast>)> {
        self.lifecycle.live_mut().advance_editor(
            Page::Tech,
            &mut self.battle,
            &NO_PADS,
            issuer,
            (Default::default(), Some(action)),
        )
    }

    fn bind_f11(&mut self, owner: usize) -> Result<InputChord> {
        let chord = InputChord(vec![PhysicalInput::Key("F11".into())]);
        let arte: ArteKey = native_key(&self.live().session, 1)?;
        let party = &mut self.lifecycle.live_mut().party;
        party.members[0].training.techniques.insert(arte.clone());
        let target = resonance_events::party::TechniqueShortcut {
            character: party.members[0].character.clone(),
            technique: arte,
        };
        party
            .record_arte_binding(owner, target, chord.clone(), None)
            .map_err(anyhow::Error::msg)?;
        Ok(chord)
    }

    fn page_visit(
        &mut self,
        connected: [bool; 4],
        input: crate::menu::Input,
    ) -> Result<(UiState, bool)> {
        let frame = self.menu_step(Input {
            connected,
            shared_menu: input,
            ..Default::default()
        })?;
        observe!(frame.view => View::Editor(Page::Tech), frame.connected => connected);
        let state = self.ui();
        let available = self
            .roster(&frame.connected)?
            .shortcut_count(state.get("menu::tech_state::character", -1).try_into()?)
            == 4;
        Ok((state.clone(), available))
    }

    fn open_character(&mut self, connected: [bool; 4], bindings: bool) -> Result<()> {
        if bindings {
            self.lifecycle
                .live_mut()
                .set_menu_scripts(Arc::new(Catalog::arte_bindings_demo()?));
        }
        let mut memory = UiState::default();
        memory.retain("menu::battle_state::character", 1);
        self.lifecycle.restore_menu_memory(memory);
        for input in [Input::open(), Input::default(), Input::confirm()] {
            self.menu_step(Input { connected, ..input })?;
        }
        self.page_visit(connected, Some(Up))?;
        assert_eq!(self.tech("character"), 1);
        assert_eq!(self.tech("focus"), Focus::Character);
        assert_eq!(self.tech("columns"), if bindings { 1 } else { 2 });
        Ok(())
    }
}

#[test]
fn tech_and_bindings_mod_share_the_active_roster_and_unison_cursor() -> Result<()> {
    let mut native = Native::new(&[1, 2, 3, 4, 5])?;
    native.party.settings.battle_controls = [0; 4];
    let mut f = native.stage(|_, setup| setup.story = crate::menu::unison::UNLOCK_STORY as u32)?;
    trace! {
        f.open(Page::Tech, i32::MAX) => { f.live().editor_character() => Some(0) }
        f.open(Page::Unison, 3) => { f.live().editor_character() => Some(0) }
    }
    f.edit(Right)?;
    // Interrupt Unison before Cancel and open Tech with the retained member.
    let ui = f.ui().retained();
    f.lifecycle.live_mut().leave_editor();
    f.lifecycle
        .live_mut()
        .begin_editor(Page::Tech, &f.battle, ui)?;
    assert_eq!(f.live().editor_character(), Some(1));
    f.edit(NextTab)?;
    let retained = f.ui().retained();
    assert_eq!(retained.get("menu::battle_state::character", -1), 2);
    assert_eq!(retained.get("menu::unison_state::slot", -1), 1);

    // The mod starts in the list. Cycling back must skip the fifth member.
    f.lifecycle
        .live_mut()
        .set_menu_scripts(Arc::new(Catalog::arte_bindings_demo()?));
    f.open(Page::Tech, 0)?;
    assert_eq!(f.tech("columns"), 1);
    assert_eq!(f.tech("focus"), Focus::List);
    assert!(!f.edit(PreviousTab)?.closed);
    assert!(f.edit(Cancel)?.closed);
    assert_eq!(f.tech("character"), 3);
    Ok(())
}

fn control_fixture() -> Result<Scenario> {
    let mut native = Native::new(&[1, 2, 3])?;
    native.party.settings.battle_controls = [0, 2, 0, 2];
    native.party.members[2]
        .training
        .techniques
        .insert(native_key(native_session(), 1)?);
    native.bindings[2].control = Some(fixture_control(&mut native.actions));
    native.bindings[2].techniques.push(fixture_technique(
        &mut native.actions,
        1,
        TechniqueTarget::Ally,
    )?);
    native.stage(|actors, _| {
        actors[1].availability = resonance_battle::ActorAvailability::Absent;
        actors[2].control_slot = resonance_battle::ControllerPort::Three;
    })
}

resonance_content::scenarios! {
    setup { let mut f = control_fixture()?; }

    ally_confirmation_queues_the_selected_live_actor_and_preserves_the_issuer {
        f.lifecycle.live_mut().set_menu_scripts(Arc::new(Catalog::arte_bindings_demo()?));
        let issuer = f.leader();
        let caster = f.actor_id(2);
        f.open(Page::Tech, 1)?;
        f.check_steps(
            [Menu, Down, Down].map(|key| (key, (false, Focus::Target))),
            |f, key| Ok((f.edit(key)?.closed, f.tech("focus"))),
        )?;
        assert_eq!(f.tech("target"), 1);
        assert_eq!(f.battle.pending_technique(caster), None);
        trace! {
            f.tech_step(issuer, Confirm) => |(visit, cast)| {
                visit.closed => true,
                cast => Some(Cast::Ally),
                f.battle.pending_technique_target(caster) => Some(caster),
                f.battle.pending_technique_issuer(caster) => Some(f.actor(issuer).control_slot),
            }
        }
    }

    failed_tech_layout_discards_the_preview_and_the_live_control_edit {
        let catalog = crate::menu::script::test_controller(
            "tech",
            "page::paint();",
            "page::paint(); if tech::roster(1).mode == 1 { tech::control(1, 0); }",
        )?;
        f.lifecycle.live_mut().set_menu_scripts(Arc::new(catalog));
        let actor = f.actor_id(2);
        f.open(Page::Tech, 1)?;
        f.tech_step(actor, Up)?;
        let rejected = preserves!(f.tech_step(actor, Details); f.ui());
        let error = rejected.err().context("projection mutation was accepted")?;
        observe!("rejected layout mutation";
            format!("{error:#}").contains("page mutation outside an admitted input update");
            f.draft().settings.battle_controls[1] => 0;
            f.party().settings.battle_controls[2] => 0;
            f.actor(actor).control => Control::Manual;
        );
    }

    control_mode_uses_saved_formation_slot_with_an_absent_member {
        let actor = f.actor_id(2);
        for expected in [Control::Manual, Control::SemiAuto] {
            f.lifecycle.live_mut().show_or_cycle_control_mode(&mut f.battle, actor)?;
            assert_eq!(f.actor(actor).control, expected);
        }
        assert_eq!(f.party().settings.battle_controls, [0, 2, 1, 2]);
        assert_eq!(
            f.party().formation,
            formation_keys(&f.live().session, &[1, 2, 3])?
        );
        // Genis is the second visible member, still controlled by the third pad.
        f.open(Page::Tech, 1)?;
        let view = f.roster(&NO_PADS)?;
        assert_eq!(view.control_mode_at(1), 1);
        assert_eq!(f.tech("focus"), Focus::Shortcuts);
        for action in [Up, Up, Left] {
            f.tech_step(actor, action)?;
        }
        observe!("saved manual control";
            f.actor(actor).control => Control::Manual;
            f.party().settings.battle_controls => [0, 2, 0, 2];
        );
    }
}

#[test]
fn a_battle_binding_transfer_commits_alone_and_rolls_back_with_a_second_edit() -> Result<()> {
    let mut f = control_fixture()?;
    let chord = f.bind_f11(0)?;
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
    f.lifecycle.live_mut().set_menu_scripts(Arc::new(catalog));
    f.open(Page::Tech, 1)?;
    f.edit(Confirm)?;
    f.lifecycle.live_mut().capture_keys(&["F11"]);
    let previous = f.live().party.arte_binding_target(0, &chord).unwrap();

    // Both branches start at the same confirmation prompt.
    let mut mixed = f.live().clone();
    let result = mixed.update_editor(&mut f.battle, Some(Details));
    let error = result.err().context("mixed battle transaction accepted")?;
    assert!(format!("{error:#}").contains("finish the current Tech transaction first"));
    for (party, slot) in [(mixed.menu_party(), 1), (mixed.persistent_party(), 2)] {
        observe!("mixed transaction rollback";
            party.arte_binding_target(0, &chord).as_ref() => Some(&previous);
            party.settings.battle_controls[slot] => 0;
        );
    }
    let actor = mixed.setup.actors[2].0;
    observe!(f.actor(actor).control => Control::Manual, f.edit(Right)?.changed);
    for party in [f.draft(), f.party()] {
        assert_eq!(
            party.arte_binding_target(0, &chord).unwrap().character,
            party.members[2].character
        );
    }
    observe!(f.edit(Alternate)?.changed, f.live().party.arte_binding_target(0, &chord) => None);
    Ok(())
}

#[test]
#[ignore = "requires prepared battle assets; CPU only"]
fn control_modes_preserve_command_navigation_and_live_and_saved_edits() -> Result<()> {
    use command::{Command, Event};
    use resonance_battle::ControllerPort;

    let mut f = fixture()?;
    let actor = f.leader();
    let start = |input| Input {
        control_mode: true,
        ..input
    };
    let other = Input {
        controller: ControllerPort::Two,
        ..start(Input::default())
    };
    let selected = |f: &Scenario| {
        f.live()
            .command_script()
            .unwrap()
            .value("menu::battle_state::selected")
    };
    let modes = |f: &Scenario| {
        (
            f.actor(actor).control,
            f.live().party.settings.battle_controls,
        )
    };
    f.menu_step(Input::open())?;
    trace! {
        f.menu_step(Input::step(1)) => |strip| {
            selected(&f) => Some(Command::Unison as i32),
            strip.enabled & Command::Unison.mask() => 0,
        }
        f.command(start(Input::confirm())) => |(frame, events)| {
            events => [Event::Cue(1), Event::Cue(4)],
            frame.actors[actor].control_label_ticks => 60,
            frame.actors[actor].control => Control::Manual,
            f.live().party.settings.battle_controls => [0, 2, 0, 0],
        }
        f.command(other) => { f.actor(actor).control => Control::Manual }
        f.menu_step(Input::step(-1)) => { selected(&f) => Some(Command::Tech as i32) }
        f.menu_step(Input::confirm()) => |frame| { frame.view => View::Editor(Page::Tech) }
        f.press_all(&[Up, Details]) => { modes(&f) => (Control::SemiAuto, [1, 2, 0, 0]) }
        f.menu_step(Input::shared(Cancel)) => |frame| { frame.view => View::Strip }
        f.menu_step(start(Input::default())) => { modes(&f) => (Control::Auto, [2, 2, 0, 0]) }
        f.command(start(Input::cancel())) => |(frame, events)| {
            events => [Event::Cue(1), Event::Cue(3), Event::VoiceStreamsPaused(false)],
            f.lifecycle.commands().frame().is_none() => true,
            frame.actors[actor].control => Control::Manual,
        }
    }
    // Reopening on the last tick lets Start cycle while A enters the selected command.
    f.idle(59)?;
    assert_eq!(f.actor(actor).control_label_ticks, 1);
    f.menu_step(Input::open())?;
    trace! {
        f.menu_step(start(Input::confirm())) => |frame| {
            frame.view => View::Editor(Page::Tech),
            f.actor(actor).control_label_ticks => 60,
            modes(&f) => (Control::SemiAuto, [1, 2, 0, 0]),
        }
    }
    f.menu_step(Input::shared(Cancel))?;
    f.command(Input::cancel())?;
    f.idle(60)?;
    assert_eq!(f.actor(actor).control_label_ticks, 0);
    f.menu_step(Input::open())?;
    let (frame, _) = f.command(start(Input::default()))?;
    assert_eq!(frame.actors[actor].control_label_ticks, 60);
    assert_eq!(frame.actors[actor].control, Control::SemiAuto);
    Ok(())
}

fn fixture() -> Result<Scenario> {
    let mut installed = Installed::new(&[1, 3], 2, &[(1, 1), (3, 66)])?;
    installed.party.settings.battle_controls = [0, 2, 0, 0];
    for (member, id) in [(0, 1), (2, 66)] {
        let key = native_key(&installed.source.session, id)?;
        installed.party.members[member].set_active_shortcuts([Some(key), None, None, None]);
    }
    installed.enter()
}

resonance_content::scenarios! {
    "requires locally cooked battle assets; CPU only";
    setup { let mut f = fixture()?; }

    tech_page_uses_live_cost_and_rejects_unaffordable_confirmation {
        use resonance_battle::EquipmentReplacement;
        let (fire_ball, _, fire_ball_ui) = f.arte(66)?;
        let actor = f.live().actor_for(3)?;
        let original_conditions = f.actor(actor).conditions.clone();
        let mut equipped = f.live().party.members[2].clone();
        const FAIRY_RING: u16 = 407;
        equipped.equipment[3] = Some(native_key(&f.live().session, u32::from(FAIRY_RING))?);
        let (mut attributes, conditions) = crate::battle::party::loadout(
            &equipped,
            &f.live().session,
        )?
        .refresh(&original_conditions);
        attributes.max_tp = 3;
        f.battle
            .replace_equipment_batch(vec![EquipmentReplacement {
                actor,
                attributes,
                conditions,
                equipment: None,
            }])?;
        f.open(Page::Tech, 1)?;
        assert_eq!(f.tech("focus"), Focus::List);
        let row = f.tech_row(1, fire_ball_ui)?;
        let ui = &mut f.lifecycle.live_mut().script.screen.as_mut().unwrap().ui;
        ui.set_instance("menu::tech_state::row", row as i32);
        let view = f.roster(&NO_PADS)?;
        assert_eq!(f.tech("columns"), 2);
        assert_eq!(view.technique_cost(2, fire_ball_ui), Some(3));
        assert!(view.ready(2, fire_ball_ui));
        assert_eq!(view.technique_cost(2, u16::MAX), None);
        assert!(!view.ready(2, u16::MAX));
        let id = f.live().technique_handle(&fire_ball)?;
        let action = f.battle.prepared_technique(actor, id).unwrap().action;
        for enabled in [false, true] {
            let (visit, cast) = f.tech_step(actor, Menu)?;
            observe!("accepted live edit";
                visit.changed && !visit.closed && cast.is_none();
                f.battle.technique_enabled(actor, action) => enabled;
                f.live().party.members[2].disabled_techniques.contains(&fire_ball) => !enabled;
            );
        }
        let (visit, cast) = f.tech_step(actor, Confirm)?;
        assert!(visit.closed);
        let Some(Cast::Enemy(target)) = cast else {
            anyhow::bail!("Tech did not request an enemy target");
        };
        assert_eq!(target.technique, id);
        f.battle.clear_command_target();
        assert_eq!(
            f.actor(actor).tp,
            3,
            "selecting a target has not started a cast"
        );

        let attributes = f.actor(actor).equipment.clone();
        f.battle
            .replace_equipment_batch(vec![EquipmentReplacement {
                actor,
                attributes,
                conditions: original_conditions,
                equipment: None,
            }])?;
        let view = f.roster(&NO_PADS)?;
        assert_eq!(view.technique_cost(2, fire_ball_ui), Some(7));
        assert!(!view.ready(2, fire_ball_ui));
        let (visit, cast) = preserves!(f.tech_step(actor, Confirm)?; f.ui());
    } => [
        visit.cue => Some(symphonia_constants::ServiceCue::Error),
        !visit.closed && cast.is_none(),
        f.actor(actor).tp => 3,
    ];

    stock_tech_edits_directional_and_assist_slots_in_the_live_battle {
        use resonance_battle::{BattleInput, ControlInput};
        let owner = f.leader();
        let caster = f.actor_id(1);
        let (fire_ball, _, fire_ball_ui) = f.arte(66)?;
        let neutral = f.live().party.members[0].shortcut(0).unwrap();
        let cursor = |f: &Scenario| (f.tech("focus"), f.tech("slot"));
        trace! {
            f.open_command(command::Command::Tech) => {
                f.view() => View::Editor(Page::Tech),
                cursor(&f) => (Focus::Shortcuts, 0),
                f.tech("columns") => 1,
            }
            f.press(Alternate) => { f.live().party.members[0].active_shortcuts()[0] => None }
            f.press_all(&[Down, Confirm]) => { cursor(&f) => (Focus::List, 1) }
            f.press(Confirm) => { f.tech("focus") => Focus::Shortcuts }
        }
        let owner_member = &f.live().party.members[0];
        assert_eq!(owner_member.shortcut(1), Some(neutral));
        let first: ArteKey = native_key(&f.live().session, 1)?;
        assert_eq!(owner_member.active_shortcuts()[1], Some(first));

        // The fifth shortcut belongs to the manual player but casts Genis's arte.
        f.press_all(&[Down, Down, Down, Confirm])?;
        assert_eq!(cursor(&f), (Focus::AssistCharacter, 4));
        f.press_all(&[Right, Confirm])?;
        assert_eq!(f.tech("focus"), Focus::AssistList);
        assert_eq!(f.tech("assist"), 1);
        assert_eq!(f.tech("columns"), 2);
        let row = f.tech_row(1, fire_ball_ui)?;
        for _ in 0..row / 2 {
            f.press(Down)?;
        }
        if row % 2 != 0 {
            f.press(Right)?;
        }
        assert_eq!(f.tech("row"), row as i32);
        f.press(Confirm)?;
        assert_eq!(f.tech("focus"), Focus::Shortcuts);
        let saved = f.party();
        let assist = saved.members[0].shortcut(4).unwrap();
        assert_eq!(assist.character, saved.members[2].character);
        assert_eq!(assist.technique, fire_ball);
        // Both the directional command and the remote assist use dynamic assignments.
        assert_eq!(saved.members[0].training.arte_bindings.len(), 2);
        assert_eq!(saved.members[0].recorded_bindings().count(), 0);
        let assist_id = f.live().technique_handle(&assist.technique)?;
        let assist_actor = f.live().tech_actor(&assist.character)?;
        assert!(!f.live().capturing_arte_binding());
        assert_eq!(f.menu_step(Input::shared(Cancel))?.view, View::Strip);
        f.command(Input::cancel())?;
        let mut input = ControlInput::neutral(owner);
        input.assigned_assist = Some((assist_actor, assist_id));
        let cues = f
            .lifecycle.live_mut().world_update(&mut f.battle, BattleInput::from(input))?;
        assert!(cues.contains(&resonance_battle::Cue::TechniqueQueued { actor: caster }));
        let facts = &f.battle.ledger().achievements[owner];
        assert_eq!(facts.assist_commands, 1);
        let snapshot = f.snapshot()?;
        assert_eq!(snapshot.members[0].shortcut(4), Some(assist));
    }
}

#[test]
#[ignore = "requires locally cooked battle assets; CPU only"]
fn tech_opening_recovers_cursor_memory_outside_the_active_party() -> Result<()> {
    let mut f = Scenario::active(&[1, 3, 2, 4, 5], 40)?;
    f.menu_step(Input::open())?;
    assert_eq!(f.party().formation.len(), 5);
    for (remembered, expected) in [(0, 0), (3, 3), (4, 0), (6, 0), (i32::MAX, 0), (-1, 0)] {
        let mut memory = UiState::default();
        memory.retain("menu::battle_state::character", remembered);
        f.lifecycle.restore_menu_memory(memory);
        let frame = f.menu_step(Input::confirm())?;
        observe!(frame.view => View::Editor(Page::Tech), f.tech("character") => expected);
        let frame = f.menu_step(Input::shared(Cancel))?;
        assert!(matches!(frame.view, View::Strip));
        assert!(!f.battle.is_diagnostic());
    }
    Ok(())
}

resonance_content::scenarios! {
    setup { let mut f = fixture()?; }

    #[ignore = "requires prepared battle assets; CPU only"]
    connections_refresh_an_open_page_and_cancel_returns_to_the_command_strip {
        f.open_character(PLUGGED, false)?;
        let controls = f.live().party.settings.battle_controls;
        let (state, available) = f.page_visit(PLUGGED, None)?;
        assert!(!available);
        // The suspended strip has its own animation clocks. Its updates
        // must not change any of the editor's typed slots.
        let mut strip = f.live().command_script().unwrap().ui.clone();
        for (connected, action, can_open) in [
            (NO_PADS, None, true),
            (PLUGGED, None, false),
            (PLUGGED, Some(Menu), false),
        ] {
            let (retained, available) = f.page_visit(connected, action)?;
            assert_eq!(available, can_open);
            for key in [
                "menu::battle_state::selection_age",
                "menu::battle_state::trail_age",
            ] {
                strip.set_instance(key, strip.get(key, -1) + 1);
            }
            assert_eq!(f.live().command_script().unwrap().ui, strip);
            assert_eq!(retained, state);
        }
        let (opened, _) = f.page_visit(NO_PADS, Some(Menu))?;
        assert!(opened.get("menu::tech_state::directions_only", 0) != 0);
        assert_eq!(opened.get("menu::tech_state::focus", -1), Focus::Shortcuts);
        let (retained, available) = f.page_visit(PLUGGED, None)?;
        assert!(!available && retained.get("menu::tech_state::directions_only", 0) != 0);
        let (panel, _) = f.page_visit(PLUGGED, Some(Cancel))?;
        assert_eq!(panel.get("menu::tech_state::directions_only", -1), 0);
        assert_eq!(panel.get("menu::tech_state::focus", -1), Focus::Character);
        let closed = f.menu_step(Input {
            connected: PLUGGED,
            shared_menu: Some(Cancel),
            ..Default::default()
        })?;
    } => [
        matches!(closed.view, View::Strip),
        f.live().party.settings.battle_controls => controls,
    ];

    #[ignore = "requires prepared battle assets; CPU only"]
    control_edits_update_live_actors_and_gate_auto_shortcuts {
        f.open_character(NO_PADS, false)?;
        let actor = f.live().actor_for(3)?;
        f.check_steps(
            [
                (Details, (0, Control::Manual, false)),
                (Details, (1, Control::SemiAuto, false)),
                (Details, (2, Control::Auto, true)),
            ],
            |f, action| {
                f.page_visit(NO_PADS, Some(action))?;
                let saved = f.live().party.settings.battle_controls[1];
                let live = f.actor(actor).control;
                Ok((saved, live, f.page_visit(NO_PADS, None)?.1))
            },
        )?;
        f.check_steps([(PLUGGED, false), (NO_PADS, true)], |f, pads| {
            Ok(f.page_visit(pads, None)?.1)
        })?;
    }

    #[ignore = "requires locally cooked battle assets; exercises live recording, execution and save projection"]
    recorded_auto_arte_combo_replacement_survives_casting_and_save_projection {
        use resonance_battle::{BattleInput, ControlInput};
        let (fire_ball, fire_ball_core, fire_ball_ui) = f.arte(66)?;
        let actor = f.live().actor_for(3)?;
        let prepared = f.battle.prepared_technique(actor, fire_ball_core).unwrap();
        let action = prepared.action;
        let original_shortcuts = f.live().party.members[2].active_shortcuts();
        let chord = f.bind_f11(2)?;
        f.open_character(NO_PADS, true)?;
        f.press(Down)?;
        let row = f.tech_row(1, fire_ball_ui)?;
        for _ in 0..row {
            f.press(Down)?;
        }
        // Disable autonomous Fire Ball use so its eventual cast proves the recorded command path.
        f.press(Alternate)?;
        assert!(!f.battle.technique_enabled(actor, action));
        let record = |f: &mut Scenario, keys: &[&str]| -> Result<UiState> {
            f.press(Confirm)?;
            f.lifecycle.live_mut().capture_keys(keys);
            // A neutral visit lets the controller resolve the physical recording.
            Ok(f.page_visit(NO_PADS, None)?.0)
        };
        let count = |f: &Scenario, member: usize| {
            f.live().party.members[member]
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
            assert_eq!(rejected.get("menu::tech_state::focus", -1), Focus::BindingError);
            let binding = &f.live().editor().unwrap().drafts().arte_binding;
            assert!(matches!(binding, Recording::Rejected(message) if message.contains(reason)));
            assert_eq!(count(&f, 2), 2);
            f.press(Cancel)?;
        }
        f.press(Details)?;
        let pending = record(&mut f, &["F11"])?;
        assert_eq!(pending.get("menu::tech_state::focus", -1), Focus::ReplaceBinding);
        assert_eq!(pending.get("menu::tech_state::yes", -1), 0);
        let Recording::Conflict(binding) = &f.live().editor().unwrap().drafts().arte_binding else {
            panic!("expected binding conflict");
        };
        observe!("binding conflict";
            binding.previous.character => native_key::<CharacterEntry>(&f.live().session, 1)?;
            count(&f, 2) => 1;
        );
        f.press(Confirm)?;
        let target = |f: &Scenario| f.live().party.arte_binding_target(2, &chord).unwrap();
        assert_eq!(target(&f).character, f.live().party.members[0].character);
        record(&mut f, &["F11"])?;
        f.press_all(&[Right, Confirm])?;
        assert_eq!(target(&f).character, f.live().party.members[2].character);
        record(&mut f, &["Enter", "KeyW"])?;
        assert_eq!(count(&f, 2), 1);
        f.press(Details)?;
        assert_eq!(count(&f, 2), 0);
        record(&mut f, &["Escape"])?;
        let frame = f.menu_step(Input::shared(Cancel))?;
        assert!(matches!(frame.view, View::Strip));
        f.command(Input::cancel())?;
        observe!("exit after recording";
            f.lifecycle.commands().frame().is_none();
            f.live().party.members[2].active_shortcuts() => original_shortcuts;
        );
        let uses = |f: &Scenario| f.battle.technique_uses(actor, fire_ball_core).unwrap();
        let prior_uses = uses(&f);
        let mut input = ControlInput::neutral(actor);
        input.assigned_arte = Some(fire_ball_core);
        f.lifecycle.live_mut().world_update(&mut f.battle, input.into())?;
        for _ in 0..600 {
            if uses(&f) > prior_uses {
                break;
            }
            f.lifecycle.live_mut().world_update(&mut f.battle, BattleInput::default())?;
        }
        assert_eq!(uses(&f), prior_uses + 1);
        let saved = f.snapshot()?;
        let loaded: Party = serde_json::from_slice(&serde_json::to_vec(&saved)?)?;
        assert_eq!(loaded.members[2].active_shortcuts(), original_shortcuts);
        assert_eq!(loaded.members[2].recorded_bindings().count(), 1);
        assert!(
            loaded.members[2]
                .recorded_bindings()
                .any(|b| b.technique == fire_ball
                    && b.chord == InputChord(vec![PhysicalInput::Key("Escape".into())]))
        );
    }
}

#[test]
#[ignore = "requires locally cooked battle assets; CPU only"]
fn battle_target_navigation_stays_within_the_active_roster() -> Result<()> {
    let mut installed = Installed::new(&[1, 3, 2, 4, 5], 2, &[(3, 66)])?;
    installed.party.settings.battle_controls = [0, 2, 0, 0];
    let mut f = installed.enter()?;
    let actor = f.live().actor_for(3)?;
    f.open(Page::Tech, 1)?;
    // Exercise the shared recipient panel against the actual battle roster,
    // which contains only the first four of the five saved party members.
    let ui = &mut f.lifecycle.live_mut().script.screen.as_mut().unwrap().ui;
    ui.set_instance("menu::tech_state::focus", Focus::Target);
    ui.set_instance("menu::tech_state::target", 0);
    let view = f.roster(&NO_PADS)?;
    observe!(view.party_count() => 4, view.party.formation.len() => 5);
    for action in [Right, Down, Down, Down, Down] {
        let (visit, cast) = f.tech_step(actor, action)?;
        assert!(!visit.closed && cast.is_none());
        assert!(f.tech("target") < 4);
    }
    observe!(f.tech("target") => 3, f.battle.pending_technique(actor) => None);
    Ok(())
}
