//! Native CPU scenarios at prepared Candidate and command boundaries.
use super::{test_support::*, *};
use crate::menu::MenuAction::*;

fn issue_order(f: &mut Scenario, order: QuickOrder, command: Input) -> Result<BattleFrame> {
    f.visit(
        lifecycle::Input {
            order: Some(order),
            command,
            ..Default::default()
        },
        &mut Display,
    )
}

resonance_content::scenarios! {
    "requires cooked Strategy and encounter assets; CPU only";
    setup { let mut installed = Installed::new(&[1, 3], 2, &[])?; }

    lone_general_records_a_completed_strategy_order_with_only_lloyd_alive {
        installed.party.members[2].hp = 0;
        let mut f = installed.enter()?;
        let lloyd = f.leader();
        assert!(
            f.battle.ledger().achievements[lloyd]
                .title_milestones
                .is_empty()
        );
        issue_order(&mut f, QuickOrder::LeftPreset, Default::default())?;
        f.idle(60)?;
        let facts = &f.battle.ledger().achievements[lloyd];
        assert_eq!(facts.orders_as_leader, 1);
        assert!(facts.title_milestones.iter().any(
            |&(event, _, manual)| manual && event == resonance_battle::TitleMilestone::SoleCommand
        ));
    }

    quick_orders_apply_on_entry_and_after_the_combat_notice {
        let members = installed
            .party
            .members
            .iter()
            .map(|member| (member.character.clone(), [2, 1, 6]))
            .collect();
        let preset = installed
            .party
            .preset_mut(&installed.source.session.rules.strategy, 0);
        preset.name = Some("Custom".into());
        preset.members = members;
        let mut f = installed.start()?;
        let open_menu = Input::open();
        let leader = f.leader().index();
        let orders = |f: &Scenario| f.battle.ledger().achievements[leader].orders_as_leader;
        let order = |f: &mut Scenario, order| issue_order(f, order, Default::default());
        trace! {
            order(&mut f, QuickOrder::Cancel) => { f.lifecycle.commands().revision() => 0 }
            issue_order(&mut f, QuickOrder::UpperPreset, open_menu) => |opening| {
                f.lifecycle.commands().revision() => 1,
                f.lifecycle.commands().controller() => None,
                f.candidate.active_order() => QuickOrder::UpperPreset,
                opening.combat_active => false,
                f.battle.ledger().combat_ticks => 0,
            }
        }
        let opening_choices = &f.candidate.session.rules.strategy.presets[1];
        for &(actor, ref character) in &f.candidate.setup.actors {
            assert_eq!(
                f.battle.companion_choices(actor),
                Some(opening_choices[character])
            );
        }
        // Opening updates count toward the 160-update wait to repeat the same order.
        f.idle(158)?;
        f.check_steps(
            [
                (QuickOrder::UpperPreset, 1),
                (QuickOrder::UpperPreset, 2),
                (QuickOrder::LeftPreset, 3),
            ],
            |f, selection| {
                order(f, selection)?;
                Ok(f.lifecycle.commands().revision())
            },
        )?;
        observe!("custom preset";
            f.lifecycle.commands().order() => QuickOrder::LeftPreset;
            f.candidate.preset_name(QuickOrder::LeftPreset)?.as_deref() => Some("Custom");
        );
        trace! {
            f.idle(59) => {
                f.candidate.active_order() => QuickOrder::UpperPreset,
                orders(&f) => 0,
            }
            f.idle(1) => { f.candidate.active_order() => QuickOrder::LeftPreset }
            f.candidate.finish_strategy(&mut f.battle) => { orders(&f) => 1 }
        }
        for &(actor, _) in &f.candidate.setup.actors {
            assert_eq!(f.battle.companion_choices(actor).unwrap(), [2, 1, 6]);
        }
        issue_order(&mut f, QuickOrder::Cancel, open_menu)?;
        trace! {
            f.idle(60) => {
                orders(&f) => 1,
                f.lifecycle.commands().order() => QuickOrder::Cancel,
                f.candidate.active_order() => QuickOrder::LeftPreset,
            }
            f.command(Input::cancel()) => { f.candidate.active_order() => QuickOrder::Cancel }
        }
        for &(actor, ref character) in &f.candidate.setup.actors {
            let personal = f.field.member(character).unwrap().strategy;
            observe!("personal strategy restoration";
                f.battle.companion_choices(actor).unwrap() => personal;
                f.candidate.party.member(character).unwrap().strategy => personal;
            );
        }
    } => [
        orders(&f) => 2,
        f.candidate.party.strategy_presets => f.field.strategy_presets,
    ];
}
fn open(f: &mut Scenario) -> Result<()> {
    let events = f.open_command(Command::Strategy)?;
    observe!(events.contains(&Event::Cue(2)), f.view() => View::Editor(Page::Strategy));
    let strip = f.candidate.command_script().unwrap();
    observe!("opening Strategy";
        strip.value("menu::battle_state::selected") => Some(Command::Strategy as i32);
        f.lifecycle.commands().input_kind() => InputKind::SharedMenu;
    );
    Ok(())
}
fn cursor(f: &Scenario, key: &str) -> i32 {
    f.ui_value(&format!("menu::strategy_state::view.{key}"))
}

fn strategy_options(f: &Scenario) -> Result<(usize, Vec<usize>)> {
    let value = |name| usize::try_from(cursor(f, name));
    let options = f
        .candidate
        .strategy_page()
        .options(value("character")?, value("group")?)?;
    Ok((value("option")?, options.collect()))
}
fn settle(f: &mut Scenario) -> Result<()> {
    for _ in 0..12 {
        f.shared(None)?;
        if cursor(f, "fade") == 0 {
            return Ok(());
        }
    }
    anyhow::bail!("Strategy did not settle")
}
fn close(f: &mut Scenario) -> Result<()> {
    f.shared(Some(Cancel))?;
    for _ in 0..12 {
        let (_, events) = f.shared(None)?;
        assert!(!events.contains(&Event::VoiceStreamsPaused(false)));
        if f.lifecycle.commands().input_kind() == InputKind::Command {
            assert!(matches!(f.view(), View::Strip));
            return Ok(());
        }
    }
    anyhow::bail!("Strategy did not close")
}

fn edit_setting(f: &mut Scenario, choice: u8) -> Result<()> {
    f.shared(Some(Confirm))?;
    let (option, options) = strategy_options(f)?;
    let desired = options
        .iter()
        .position(|&id| id == usize::from(choice))
        .context("fixture Strategy option unavailable")?;
    let action = if desired > option { Down } else { Up };
    for _ in 0..option.abs_diff(desired) {
        f.shared(Some(action))?;
    }
    f.shared(Some(Confirm))?;
    Ok(())
}

#[test]
#[ignore = "requires cooked Strategy and encounter assets; CPU only"]
fn shared_strategy_holds_real_item_and_chant_then_refreshes_before_strip_return() -> Result<()> {
    for casting in [false, true] {
        let mut f = Installed::new(&[3, 1], 2, if casting { &[(3, 66)] } else { &[] })?.enter()?;
        let user = f.reserve_item(casting)?;
        open(&mut f)?;
        let held = f.battle.snapshot();
        let random = f.battle.random_state();
        let ledger = f.battle.ledger().clone();
        let pending = f.battle.pending_item();
        let check_held = |f: &Scenario, frame: &BattleFrame, refreshed: bool| {
            let mut actors = held.actors.clone();
            if refreshed {
                actors[user.index()].guard.recovery_bonus = 25;
            }
            assert_eq!(frame.actors, actors);
            assert_eq!(frame.actions, held.actions);
            assert_eq!(frame.targets, held.targets);
            assert_eq!(f.battle.random_state(), random);
            assert_eq!(f.battle.ledger(), &ledger);
            assert_eq!(f.battle.pending_item(), pending);
        };
        let old_policy = f.battle.companion_choices(user).unwrap();
        settle(&mut f)?;
        assert_eq!(cursor(&f, "focus"), 0);
        for action in [Confirm, Confirm, Down] {
            f.shared(Some(action))?;
        }
        let choice = {
            let (option, options) = strategy_options(&f)?;
            options[option] as u8
        };
        f.shared(Some(Confirm))?;
        assert_eq!(f.candidate.party.members[2].strategy[0], choice);
        assert_eq!(f.field.members[2].strategy, old_policy);
        assert_eq!(f.battle.companion_choices(user), Some(old_policy));
        f.shared(Some(Down))?; // Skill group.
        edit_setting(&mut f, 2)?;
        f.shared(Some(Down))?; // Position group.
        edit_setting(&mut f, 3)?;
        assert_eq!(f.candidate.party.members[2].strategy, [choice, 2, 3]);
        assert_eq!(f.battle.companion_choices(user), Some(old_policy));
        check_held(&f, &f.battle.snapshot(), false);
        assert_eq!(f.battle.item_cooldown(), held.item_cooldown);
        f.shared(Some(Cancel))?; // Setting -> Character.
        close(&mut f)?;
        assert!(matches!(f.view(), View::Strip));
        assert_eq!(f.battle.companion_choices(user).unwrap(), [choice, 2, 3]);
        let (returned, events) = f.command(Default::default())?;
        assert_eq!(f.battle.companion_choices(user).unwrap(), [choice, 2, 3]);
        check_held(&f, &returned, true);
        assert!(matches!(f.view(), View::Strip));
        assert!(!events.contains(&Event::VoiceStreamsPaused(false)));
        let (_, events) = f.command(Input::cancel())?;
        observe!("voice stream transitions";
            events.iter().filter(|event| **event == Event::VoiceStreamsPaused(false)).count() => 1;
            f.lifecycle.commands().frame().is_none();
        );
        // The source action and reservation continue after the actual strip
        // closes; the shared page never restarts or completes either task.
        let item = f.check_release(user)?;
        let owner = f.candidate.party.members[2].character.clone();
        let session = f.candidate.session.clone();
        let outcome = f.candidate.finish_as_escaped(&mut f.battle)?;
        let completed = f.candidate.finish(&f.battle, &outcome)?;
        let reloaded = commit_once(f.field.clone(), &session, completed)?;
        assert_eq!(reloaded.members[2].strategy, [choice, 2, 3]);
        assert_eq!(
            reloaded.battles.items[&owner],
            f.field.battles.items.get(&owner).copied().unwrap_or(0) + 1
        );
        assert_eq!(f.field.items[&item], 2);
    }
    Ok(())
}

#[test]
#[ignore = "requires cooked Strategy and encounter assets; CPU only"]
fn failed_strategy_return_precedes_strip_input_and_invalidates_the_lifecycle() -> Result<()> {
    let mut f = Installed::new(&[3, 1], 2, &[])?.enter()?;
    open(&mut f)?;
    settle(&mut f)?;
    f.shared(Some(Confirm))?;
    edit_setting(&mut f, 2)?;
    f.shared(Some(Cancel))?;
    let first = f.leader();
    let last = f.actor_id(1);
    // A bad saved row prevents publication when the page closes.
    f.candidate.party.members[0].strategy = [9, 1, 1];
    let error = preserves!(close(&mut f);
        f.battle.snapshot().actors, f.battle.random_state(), f.battle.ledger(),
        f.battle.companion_choices(first), f.battle.companion_choices(last),
    )
    .unwrap_err();
    observe!("rejected strategy commit";
        error.to_string().contains("invalid companion strategy choices");
        f.lifecycle.commands().frame().is_none();
        f.lifecycle.take_command_events().is_empty();
        f.battle.phase() => BattlePhase::Finished;
        f.candidate.party.members[2].strategy[0] => 2;
        f.command(Default::default()).is_err();
    );
    Ok(())
}

#[test]
fn strategy_script_edits_the_visible_roster_and_keeps_the_field_suspended() -> Result<()> {
    use symphonia_constants::ServiceCue;
    let mut f = Native::new(&[1, 2, 3, 4, 5, 6])?
        .stage(|actors, _| actors[1].availability = ActorAvailability::Absent)?;
    let before = f.battle.snapshot();
    f.open(Page::Strategy, 0)?;
    let frame = f.candidate.editor_frame().unwrap();
    assert!(frame.managed && frame.paint.is_some());
    assert_eq!(f.edit(PageDown)?.cue, Some(ServiceCue::Page));
    // Five visible members, so the first page can only shift by one.
    observe!(cursor(&f, "character") => 1, cursor(&f, "first") => 1);
    for action in [Confirm, Confirm, Down] {
        assert!(!f.edit(action)?.changed);
    }
    assert!(f.edit(Confirm)?.changed);
    assert_eq!(f.candidate.party.members[2].strategy[0], 1);
    assert_eq!(f.candidate.party.members[1].strategy[0], 0);
    assert_eq!(f.candidate.party.formation, f.field.formation);
    assert_eq!(f.field.members[2].strategy[0], 0);
    let rename = [Cancel, Alternate, Right, Alternate];
    let edit = [NextPosition, PreviousPosition, Confirm, Cancel, Up];
    for action in rename.into_iter().chain(edit) {
        assert!(!f.edit(action)?.changed);
    }
    observe!(cursor(&f, "position") => 1, f.candidate.strategy_page().draft_name() => "Aecond");
    for (action, expected) in [(Confirm, "Aecond"), (Menu, "Second")] {
        assert!(f.edit(action)?.changed);
        let name = f.candidate.preset_name(QuickOrder::UpperPreset)?;
        assert_eq!(name.as_deref(), Some(expected));
    }
    assert!(f.field.strategy_presets.is_none());
    f.edit(Cancel)?;
    assert!(!f.edit(Cancel)?.closed);
    for tick in 1..=11 {
        let visit = f.candidate.update_editor(&mut f.battle, None)?;
        observe!(visit.closed => tick == 11, !visit.changed);
    }
    assert_eq!(f.battle.snapshot().actors, before.actors);
    Ok(())
}

#[test]
fn absent_menu_members_do_not_change_actor_ids_or_saved_formation() -> Result<()> {
    use crate::menu::unison;
    use resonance_battle::ActorAvailability;
    let mut native = Native::new(&[1, 2, 3, 9])?;
    native.party.settings.battle_controls = [0, 1, 1, 2];
    let arte = native_key::<ArteEntry>(native_session(), 1)?;
    let reserve = &mut native.party.members[4];
    native
        .menus
        .unison_members
        .insert(reserve.character.clone());
    native
        .menus
        .techniques
        .get_mut(&arte)
        .unwrap()
        .unison_usable = true;
    reserve.techniques.insert(arte.clone());
    reserve.set_active_shortcuts([Some(arte.clone()), None, None, None]);
    reserve.unison_arte = Some(arte);
    let mut f = native.stage(|actors, setup| {
        setup.story = unison::UNLOCK_STORY as u32;
        for (slot, actor) in actors.iter_mut().take(4).enumerate() {
            actor.control_slot = resonance_battle::ControllerPort::from_index(slot).unwrap();
        }
        actors[1].availability = ActorAvailability::Absent;
        actors[2].hp = 0;
        actors[3].availability = ActorAvailability::Petrified;
    })?;
    f.candidate.begin_menu(&f.battle, Page::Strategy)?;
    let visible = formation_keys(&f.candidate.session, &[1, 3, 9])?;
    let saved = formation_keys(&f.candidate.session, &[1, 2, 3, 9])?;
    observe!("compact command roster";
        f.candidate.menu_actors.iter().map(|(id, _)| id.index()).collect::<Vec<_>>() => [0, 2, 3];
        f.candidate.items().roster => &f.candidate.menu_actors;
        f.draft().formation => visible;
        f.party().formation => saved;
    );
    f.open(Page::Tech, 2)?;
    let connected = [false, false, false, true];
    let tech = f.roster(&connected)?;
    observe!("visible Tech roster";
        tech.party_count() => 3;
        tech.member_index(2)? => 8;
        tech.control_mode_at(2) => 2;
        tech.shortcut_count(2) == 0, "Kratos still belongs to controller slot three";
        f.candidate.strategy_page().party.formation => visible;
    );
    assert_eq!(tech.party.formation, visible);
    let draft = f.candidate.menu_party.as_mut().unwrap();
    draft.settings.battle_controls[1] = 0;
    f.candidate.publish_menu_edits();
    observe!("restored menu formation";
        f.party().formation => saved;
        f.party().settings.battle_controls => [0, 1, 0, 2];
        f.battle.actors()[2].availability => ActorAvailability::Dead;
        f.battle.actors()[3].availability => ActorAvailability::Petrified;
    );
    f.candidate
        .party
        .formation
        .extend(formation_keys(&f.candidate.session, &[5, 6, 7, 8])?);
    // The first reserve appears on the fourth Unison row without a live actor.
    let mut ui = crate::menu::script::UiState::default();
    ui.retain("menu::unison_state::slot", 3);
    f.candidate.begin_editor(Page::Unison, &f.battle, ui)?;
    f.edit(Confirm)?;
    assert_eq!(f.ui_value("menu::unison_state::listing"), 1);
    preserves!(f.reject_edit(Confirm)?; f.ui());
    f.edit(Cancel)?;
    assert!(f.edit(Alternate)?.changed);
    let reserve = &f.party().members[4];
    observe!("reserve loadout";
        reserve.unison_arte => None;
        reserve.active_shortcuts() => f.field.members[4].active_shortcuts();
    );

    let mut ui = crate::menu::script::UiState::default();
    ui.set_encounter("menu::equip_state::battle_character", 7);
    f.candidate.begin_editor(Page::Equip, &f.battle, ui)?;
    observe!(f.candidate.editor_character() => Some(2), f.draft().formation => visible);
    for (action, expected) in [(NextTab, 0), (PreviousTab, 2)] {
        f.edit(action)?;
        assert_eq!(f.candidate.editor_character(), Some(expected));
    }
    super::test_support::close_equipment(&mut f.candidate, &mut f.battle)?;
    assert_eq!(
        f.party().formation,
        formation_keys(&f.candidate.session, &[1, 2, 3, 9, 5, 6, 7, 8])?
    );
    // The second actor is knocked out even if first in the saved formation.
    f.candidate.party.formation.swap(0, 2);
    f.open(Page::Tech, 0)?;
    f.edit_all(&[Up, Right])?;
    assert_eq!(f.candidate.editor_character(), Some(2));
    Ok(())
}

#[cfg(feature = "test-support")]
mod elemental_knowledge;
