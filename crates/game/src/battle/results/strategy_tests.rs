//! Native CPU scenarios at prepared Candidate and command boundaries.
use super::test_support::{
    Display, PreparedFixture, command_visit as visit, edge, enter_battle, escape, native_battle,
    prepared_fixture, step,
};
#[cfg(feature = "test-support")]
use super::test_support::{LoadedFixture, load_fixture, prepared_fixture_with_party};
use super::test_support::{formation_keys, native_handle, native_key};
use super::*;
#[cfg(feature = "test-support")]
use crate::battle::encounter::PrepareOptions;
use crate::battle::{command, lifecycle};
use crate::menu::{
    MenuAction,
    strategy::{Focus, Strategy},
};
use resonance_battle::{ActionRequest, Activity, BattleFrame, BattleInput, item::Release};
#[cfg(feature = "test-support")]
use resonance_content::diagnostics::Diagnostics;

fn issue_order(
    f: &mut PreparedFixture,
    order: QuickOrder,
    command: command::Input,
) -> Result<BattleFrame> {
    f.lifecycle.step(
        &mut f.battle,
        lifecycle::Input {
            order: Some(order),
            command,
            ..Default::default()
        },
        &mut f.candidate,
        &mut Display,
    )
}

#[test]
#[ignore = "requires cooked Strategy and encounter assets; CPU only"]
fn lone_general_records_a_completed_strategy_order_with_only_lloyd_alive() -> Result<()> {
    let mut f =
        super::test_support::prepared_fixture_with_party(&[1, 3], 2, &[], |party, _, _| {
            party.members[2].hp = 0;
            Ok(())
        })?;
    enter_battle(&mut f.candidate, &mut f.battle)?;
    let lloyd = f.candidate.setup.actors[0].0;
    assert!(
        f.battle.ledger().achievements[lloyd.index()]
            .title_milestones
            .is_empty()
    );
    issue_order(&mut f, QuickOrder::LeftPreset, Default::default())?;
    for _ in 0..60 {
        visit(&mut f, Default::default())?;
    }
    let facts = &f.battle.ledger().achievements[lloyd.index()];
    assert_eq!(facts.orders_as_leader, 1);
    assert!(facts.title_milestones.iter().any(
        |&(event, _, manual)| manual && event == resonance_battle::TitleMilestone::SoleCommand
    ));
    Ok(())
}

#[test]
#[ignore = "requires cooked Strategy and encounter assets; CPU only"]
fn quick_orders_apply_on_entry_and_after_the_combat_notice() -> Result<()> {
    let mut f =
        super::test_support::prepared_fixture_with_party(&[1, 3], 2, &[], |party, _, menus| {
            let members = party
                .members
                .iter()
                .map(|member| (member.character.clone(), [2, 1, 6]))
                .collect();
            let preset = party.preset_mut(&menus.strategy, 0);
            preset.name = Some("Custom".into());
            preset.members = members;
            Ok(())
        })?;
    let open_menu = command::Input {
        open: edge(),
        ..Default::default()
    };
    issue_order(&mut f, QuickOrder::Cancel, Default::default())?;
    assert_eq!(f.lifecycle.order_revision(), 0);
    let frame = issue_order(&mut f, QuickOrder::UpperPreset, open_menu)?;
    assert_eq!(f.lifecycle.order_revision(), 1);
    assert_eq!(f.lifecycle.command_controller(), None);
    assert_eq!(f.candidate.active_order(), QuickOrder::UpperPreset);
    let opening_choices = &f.candidate.menus.strategy.presets[1];
    for &(actor, ref character) in &f.candidate.setup.actors {
        assert_eq!(
            f.battle.companion_choices(actor),
            Some(opening_choices[character])
        );
    }
    assert!(!frame.combat_active);
    assert_eq!(f.battle.ledger().combat_ticks, 0);

    // Opening updates count toward the 160-update wait to repeat the same order.
    for _ in 1..159 {
        visit(&mut f, Default::default())?;
    }
    issue_order(&mut f, QuickOrder::UpperPreset, Default::default())?;
    assert_eq!(f.lifecycle.order_revision(), 1);
    issue_order(&mut f, QuickOrder::UpperPreset, Default::default())?;
    assert_eq!(f.lifecycle.order_revision(), 2);

    issue_order(&mut f, QuickOrder::LeftPreset, Default::default())?;
    assert_eq!(f.lifecycle.order_selection(), QuickOrder::LeftPreset);
    assert_eq!(f.lifecycle.order_revision(), 3);
    assert_eq!(
        f.candidate.preset_name(QuickOrder::LeftPreset)?.as_deref(),
        Some("Custom")
    );
    for _ in 0..59 {
        visit(&mut f, Default::default())?;
    }
    assert_eq!(f.candidate.active_order(), QuickOrder::UpperPreset);
    assert_eq!(
        f.battle.ledger().achievements[f.candidate.setup.actors[0].0.index()].orders_as_leader,
        0
    );
    visit(&mut f, Default::default())?;
    assert_eq!(f.candidate.active_order(), QuickOrder::LeftPreset);
    f.candidate.finish_strategy(&mut f.battle)?;
    assert_eq!(
        f.battle.ledger().achievements[f.candidate.setup.actors[0].0.index()].orders_as_leader,
        1
    );
    for &(actor, _) in &f.candidate.setup.actors {
        assert_eq!(f.battle.companion_choices(actor).unwrap(), [2, 1, 6]);
    }
    issue_order(&mut f, QuickOrder::Cancel, open_menu)?;
    for _ in 0..60 {
        visit(&mut f, Default::default())?;
    }
    assert_eq!(
        f.battle.ledger().achievements[f.candidate.setup.actors[0].0.index()].orders_as_leader,
        1
    );
    assert_eq!(f.lifecycle.order_selection(), QuickOrder::Cancel);
    assert_eq!(f.candidate.active_order(), QuickOrder::LeftPreset);
    visit(
        &mut f,
        command::Input {
            cancel_b: edge(),
            ..Default::default()
        },
    )?;
    assert_eq!(f.candidate.active_order(), QuickOrder::Cancel);
    for &(actor, ref character) in &f.candidate.setup.actors {
        let personal = f.field.member(character).unwrap().strategy;
        assert_eq!(f.battle.companion_choices(actor).unwrap(), personal);
        assert_eq!(
            f.candidate.party.member(character).unwrap().strategy,
            personal
        );
    }
    assert_eq!(
        f.battle.ledger().achievements[f.candidate.setup.actors[0].0.index()].orders_as_leader,
        2
    );
    assert_eq!(f.candidate.party.strategy_presets, f.field.strategy_presets);
    Ok(())
}
fn shared(
    f: &mut PreparedFixture,
    input: crate::menu::Input,
) -> Result<(BattleFrame, Vec<command::Event>)> {
    // Slot3 deliberately differs from the slot0 command owner. The physical
    // four-pad merge belongs to presentation; this verifies its game boundary.
    visit(
        f,
        command::Input {
            controller: resonance_battle::ControllerPort::Four,
            shared_menu: input,
            ..Default::default()
        },
    )
}
fn open(f: &mut PreparedFixture) -> Result<()> {
    let (_, events) = visit(
        f,
        command::Input {
            open: edge(),
            ..Default::default()
        },
    )?;
    assert!(events.contains(&command::Event::VoiceStreamsPaused(true)));
    assert!(matches!(
        f.lifecycle.command_frame().unwrap().view,
        command::View::Strip
    ));
    for _ in 0..2 {
        visit(
            f,
            command::Input {
                step: 1,
                ..Default::default()
            },
        )?;
    }
    let (_, events) = visit(
        f,
        command::Input {
            confirm_a: edge(),
            ..Default::default()
        },
    )?;
    assert!(events.contains(&command::Event::Cue(2)));
    let frame = f.lifecycle.command_frame().unwrap();
    assert!(matches!(frame.view, command::View::Strategy(_)));
    assert_eq!(frame.selected, command::Command::Strategy);
    assert_eq!(
        f.lifecycle.command_input_kind(),
        command::InputKind::SharedMenu
    );
    Ok(())
}
fn strategy_pose(f: &PreparedFixture) -> Strategy {
    let command::View::Strategy(state) = f.lifecycle.command_frame().unwrap().view else {
        panic!("missing Strategy frame")
    };
    state
}
fn settle(f: &mut PreparedFixture) -> Result<()> {
    for _ in 0..12 {
        shared(f, None)?;
        if strategy_pose(f).transition.page_fade == 0 {
            return Ok(());
        }
    }
    anyhow::bail!("Strategy did not settle")
}
fn close(f: &mut PreparedFixture) -> Result<()> {
    shared(f, Some(MenuAction::Cancel))?;
    for _ in 0..12 {
        let (_, events) = shared(f, None)?;
        assert!(!events.contains(&command::Event::VoiceStreamsPaused(false)));
        if f.lifecycle.command_input_kind() == command::InputKind::Command {
            assert!(matches!(
                f.lifecycle.command_frame().unwrap().view,
                command::View::Strip
            ));
            return Ok(());
        }
    }
    anyhow::bail!("Strategy did not close")
}

fn edit_setting(f: &mut PreparedFixture, choice: u8) -> Result<()> {
    shared(f, Some(MenuAction::Confirm))?;
    let state = strategy_pose(f);
    let desired = f
        .candidate
        .strategy_page(&state)
        .options()
        .iter()
        .position(|&id| id == usize::from(choice))
        .context("fixture Strategy option unavailable")?;
    for _ in 0..state.option.abs_diff(desired) {
        shared(
            f,
            Some(if desired > state.option {
                MenuAction::Down
            } else {
                MenuAction::Up
            }),
        )?;
    }
    shared(f, Some(MenuAction::Confirm))?;
    Ok(())
}
pub(super) fn field_call(
    party: Party,
    library: resonance_content::library::Library,
) -> Result<resonance_events::EventRuntime> {
    use resonance_events::{EventRuntime, GameWorld, ResourceLibrary};
    use symphonia_script::{NativeCall, Program};
    let mut world = GameWorld::default();
    world.party = Some(party);
    // The same suspended native caller as the existing once-only return tests.
    let mut words = vec![4u16, 0, 0, 0];
    for arg in [1i32, 13, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0] {
        words.extend([
            0x0200,
            arg as u16,
            (arg as u32 >> 16) as u16,
            0x3000,
            0x4000,
        ]);
    }
    words.extend([0x2000 | NativeCall::StartBattle as u16, 0x3000, 0x20ff]);
    EventRuntime::with_state(
        Arc::new(Program::decode(
            &words
                .into_iter()
                .flat_map(u16::to_be_bytes)
                .collect::<Vec<_>>(),
        )?),
        Arc::new(ResourceLibrary {
            library: Some(library),
            ..Default::default()
        }),
        world,
        Default::default(),
    )
}

#[test]
#[ignore = "requires cooked Strategy and encounter assets; CPU only"]
fn shared_strategy_holds_real_item_and_chant_then_refreshes_before_strip_return() -> Result<()> {
    for casting in [false, true] {
        let mut f = prepared_fixture(&[3, 1], 2, if casting { &[(3, 66)] } else { &[] })?;
        enter_battle(&mut f.candidate, &mut f.battle)?;
        let user = f.candidate.setup.actors[0].0;
        if casting {
            let target = f.battle.target(user).context("missing Fire Ball target")?;
            let action = f
                .battle
                .prepared_technique(
                    user,
                    resonance_battle::TechniqueId(native_handle::<ArteEntry>(
                        &f.candidate.session,
                        66,
                    )?),
                )
                .unwrap()
                .action;
            f.candidate.world_update(
                &mut f.battle,
                BattleInput::from(ActionRequest {
                    actor: user,
                    action,
                    target,
                }),
            )?;
            for _ in 0..4 {
                step(&mut f.candidate, &mut f.battle)?;
            }
            assert!(matches!(
                f.battle.activity(user),
                Activity::Casting { held: false }
            ));
        }
        f.battle.queue_item(Release {
            user,
            target: user,
            item: super::item_tests::native_item_id(&f.candidate.session, 1)?,
        })?;
        if !casting {
            step(&mut f.candidate, &mut f.battle)?;
            assert_eq!(f.battle.activity(user), Activity::Item);
        }
        open(&mut f)?;
        let held = f.battle.snapshot();
        let random = f.battle.random_state();
        let ledger = f.battle.ledger().clone();
        let pending = f.battle.pending_item();
        let old_policy = f.battle.companion_choices(user).unwrap();
        settle(&mut f)?;
        assert_eq!(strategy_pose(&f).focus, Focus::Character);
        shared(&mut f, Some(MenuAction::Confirm))?;
        shared(&mut f, Some(MenuAction::Confirm))?;
        shared(&mut f, Some(MenuAction::Down))?;
        let choice = {
            let state = strategy_pose(&f);
            f.candidate.strategy_page(&state).options()[state.option] as u8
        };
        shared(&mut f, Some(MenuAction::Confirm))?;
        assert_eq!(f.candidate.party.members[2].strategy[0], choice);
        assert_eq!(f.field.members[2].strategy, old_policy);
        assert_eq!(f.battle.companion_choices(user), Some(old_policy));
        shared(&mut f, Some(MenuAction::Down))?; // Skill group.
        edit_setting(&mut f, 2)?;
        shared(&mut f, Some(MenuAction::Down))?; // Position group.
        edit_setting(&mut f, 3)?;
        assert_eq!(f.candidate.party.members[2].strategy, [choice, 2, 3]);
        assert_eq!(f.battle.companion_choices(user), Some(old_policy));
        assert_eq!(f.battle.snapshot().actors, held.actors);
        assert_eq!(f.battle.snapshot().actions, held.actions);
        assert_eq!(f.battle.snapshot().targets, held.targets);
        assert_eq!(f.battle.random_state(), random);
        assert_eq!(f.battle.ledger(), &ledger);
        assert_eq!(f.battle.pending_item(), pending);
        assert_eq!(f.battle.item_cooldown(), held.item_cooldown);
        shared(&mut f, Some(MenuAction::Cancel))?; // Setting -> Character.
        close(&mut f)?;
        assert!(matches!(
            f.lifecycle.command_frame().unwrap().view,
            command::View::Strip
        ));
        assert_eq!(f.battle.companion_choices(user).unwrap(), [choice, 2, 3]);
        let mut refreshed = held.actors.clone();
        refreshed[user.index()].guard.recovery_bonus = 25;
        let (returned, events) = visit(&mut f, Default::default())?;
        assert_eq!(f.battle.companion_choices(user).unwrap(), [choice, 2, 3]);
        assert_eq!(returned.actors, refreshed);
        assert_eq!(returned.actions, held.actions);
        assert_eq!(returned.targets, held.targets);
        assert_eq!(f.battle.random_state(), random);
        assert_eq!(f.battle.ledger(), &ledger);
        assert_eq!(f.battle.pending_item(), pending);
        assert!(matches!(
            f.lifecycle.command_frame().unwrap().view,
            command::View::Strip
        ));
        assert!(!events.contains(&command::Event::VoiceStreamsPaused(false)));
        let (_, events) = visit(
            &mut f,
            command::Input {
                cancel_b: edge(),
                ..Default::default()
            },
        )?;
        assert_eq!(
            events
                .iter()
                .filter(|event| **event == command::Event::VoiceStreamsPaused(false))
                .count(),
            1
        );
        assert!(f.lifecycle.command_frame().is_none());
        // The source action and reservation continue after the actual strip
        // closes; the shared page never restarts or completes either task.
        for _ in 0..600 {
            step(&mut f.candidate, &mut f.battle)?;
            if f.battle.pending_item().is_none() {
                break;
            }
        }
        assert!(f.battle.pending_item().is_none());
        assert_eq!(
            f.candidate.party.items
                [&native_key::<resonance_content::items::Entry>(&f.candidate.session, 1)?],
            1
        );
        assert_eq!(f.battle.ledger().items[user.index()], 1);
        assert!(!f.battle.is_diagnostic());
        let owner = f.candidate.party.members[2].character.clone();
        let item: ItemKey = native_key(&f.candidate.session, 1)?;
        let library = f
            .candidate
            .session
            .namespace
            .clone()
            .context("fixture namespace is missing")?;
        let outcome = escape(&mut f.candidate, &mut f.battle)?;
        let completed = f.candidate.finish(&f.battle, &outcome)?;
        let mut events = field_call(f.field.clone(), library)?;
        let request = events
            .world
            .battle_request
            .take()
            .context("missing suspended field caller")?;
        let duplicate = Completed {
            party: completed.party.clone(),
            gameplay_random: completed.gameplay_random,
            result: completed.result,
        };
        completed.commit(&mut events.world, &request)?;
        let saved = serde_json::to_vec(events.world.party.as_ref().unwrap())?;
        assert!(duplicate.commit(&mut events.world, &request).is_err());
        assert_eq!(
            serde_json::to_vec(events.world.party.as_ref().unwrap())?,
            saved
        );
        let reloaded: Party = serde_json::from_slice(&saved)?;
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
    let mut f = prepared_fixture(&[3, 1], 2, &[])?;
    enter_battle(&mut f.candidate, &mut f.battle)?;
    open(&mut f)?;
    settle(&mut f)?;
    shared(&mut f, Some(MenuAction::Confirm))?;
    edit_setting(&mut f, 2)?;
    shared(&mut f, Some(MenuAction::Cancel))?;
    let first = f.candidate.setup.actors[0].0;
    let last = f.candidate.setup.actors[1].0;
    let first_policy = f.battle.companion_choices(first);
    let last_policy = f.battle.companion_choices(last);
    // A bad saved row prevents publication when the page closes.
    f.candidate.party.members[0].strategy = [9, 1, 1];
    let held = f.battle.snapshot();
    let random = f.battle.random_state();
    let ledger = f.battle.ledger().clone();
    let error = close(&mut f).unwrap_err();
    assert!(
        error
            .to_string()
            .contains("invalid companion strategy choices")
    );
    assert!(f.lifecycle.command_frame().is_none());
    assert!(f.lifecycle.take_command_events().is_empty());
    assert_eq!(f.battle.phase(), BattlePhase::Finished);
    assert_eq!(f.battle.snapshot().actors, held.actors);
    assert_eq!(f.battle.random_state(), random);
    assert_eq!(f.battle.ledger(), &ledger);
    assert_eq!(f.battle.companion_choices(first), first_policy);
    assert_eq!(f.battle.companion_choices(last), last_policy);
    assert_eq!(f.candidate.party.members[2].strategy[0], 2);
    assert!(visit(&mut f, Default::default()).is_err());
    Ok(())
}

#[test]
fn absent_menu_members_do_not_change_actor_ids_or_saved_formation() -> Result<()> {
    use crate::menu::unison;
    use resonance_battle::ActorAvailability;
    let mut f = super::item_tests::native_fixture(
        &[1, 2, 3, 9],
        |party, session, menus| {
            party.settings.battle_controls = [0, 1, 1, 2];
            let arte = native_key::<ArteEntry>(session, 1)?;
            let reserve = &mut party.members[4];
            menus.unison_members.insert(reserve.character.clone());
            menus.techniques.get_mut(&arte).unwrap().unison_usable = true;
            reserve.techniques.insert(arte.clone());
            reserve.shortcuts[0] = Some(arte.clone());
            reserve.unison_arte = Some(arte);
            Ok(())
        },
        |mut actors, setup| {
            setup.story = unison::UNLOCK_STORY as u32;
            for (slot, actor) in actors.iter_mut().take(4).enumerate() {
                actor.control_slot = resonance_battle::ControllerPort::from_index(slot).unwrap();
            }
            actors[1].availability = ActorAvailability::Absent;
            actors[2].hp = 0;
            actors[3].availability = ActorAvailability::Petrified;
            native_battle(actors)
        },
    )?;
    f.candidate.begin_menu(&f.battle)?;
    assert_eq!(
        f.candidate
            .menu_actors
            .iter()
            .map(|(id, _)| id.index())
            .collect::<Vec<_>>(),
        [0, 2, 3]
    );
    assert_eq!(f.candidate.items().roster, &f.candidate.menu_actors);
    assert_eq!(
        f.candidate.menu_party().formation,
        formation_keys(&f.candidate.session, &[1, 3, 9])?
    );
    assert_eq!(
        f.candidate.persistent_party().formation,
        formation_keys(&f.candidate.session, &[1, 2, 3, 9])?
    );
    let state = crate::menu::techniques::Tech {
        character: 2,
        ..Default::default()
    };
    let connected = [false, false, false, true];
    let tech = f.candidate.battle_tech_view(&state, &connected, &f.battle);
    assert_eq!(tech.party_count(), 3);
    assert_eq!(tech.member_index(), 8);
    assert!(tech.tech_auto());
    assert!(
        !tech.tech_unison_available(),
        "Kratos still belongs to controller slot three"
    );
    assert_eq!(
        f.candidate
            .strategy_page(&Strategy::opening())
            .party
            .formation,
        formation_keys(&f.candidate.session, &[1, 3, 9])?
    );
    assert_eq!(
        f.candidate
            .equipment_page(&f.battle, &crate::menu::equipment::Equipment::opening(), 2)
            .party
            .formation,
        formation_keys(&f.candidate.session, &[1, 3, 9])?
    );
    f.candidate
        .menu_party
        .as_mut()
        .unwrap()
        .settings
        .battle_controls[1] = 0;
    f.candidate.publish_menu_edits();
    assert_eq!(
        f.candidate.persistent_party().formation,
        formation_keys(&f.candidate.session, &[1, 2, 3, 9])?
    );
    assert_eq!(
        f.candidate.persistent_party().settings.battle_controls,
        [0, 1, 0, 2]
    );
    assert_eq!(f.battle.actors()[2].availability, ActorAvailability::Dead);
    assert_eq!(
        f.battle.actors()[3].availability,
        ActorAvailability::Petrified
    );
    f.candidate
        .party
        .formation
        .extend(formation_keys(&f.candidate.session, &[5, 6, 7, 8])?);
    // The first reserve appears on the fourth Unison row without a live actor.
    let mut page = f.candidate.begin_unison(&f.battle, 3)?;
    let mut step_unison = |page: &mut unison::Unison, action| {
        f.candidate.step_unison(&mut f.battle, page, Some(action))
    };
    step_unison(&mut page, MenuAction::Confirm)?;
    assert_eq!(page.focus, unison::Focus::List);
    let list = page.clone();
    let rejected = step_unison(&mut page, MenuAction::Confirm)?;
    assert_eq!(rejected.cue, Some(symphonia_constants::ServiceCue::Error));
    assert!(!rejected.changed && !rejected.closed);
    assert_eq!(page, list);
    step_unison(&mut page, MenuAction::Cancel)?;
    assert!(step_unison(&mut page, MenuAction::Alternate)?.changed);
    let reserve = &f.candidate.persistent_party().members[4];
    assert_eq!(reserve.unison_arte, None);
    assert_eq!(reserve.shortcuts, f.field.members[4].shortcuts);

    let (mut equipment, mut character) = f.candidate.begin_equipment(&mut f.battle, 7)?;
    assert_eq!(character, 2);
    assert_eq!(
        f.candidate.menu_party().formation,
        formation_keys(&f.candidate.session, &[1, 3, 9])?
    );
    for (action, expected) in [(MenuAction::NextTab, 0), (MenuAction::PreviousTab, 2)] {
        f.candidate
            .step_equipment(&mut f.battle, &mut equipment, &mut character, Some(action))?;
        assert_eq!(character, expected);
    }
    super::item_tests::close_equipment(
        &mut f.candidate,
        &mut f.battle,
        &mut equipment,
        &mut character,
    )?;
    assert_eq!(
        f.candidate.persistent_party().formation,
        formation_keys(&f.candidate.session, &[1, 2, 3, 9, 5, 6, 7, 8])?
    );
    Ok(())
}

#[cfg(feature = "test-support")]
mod elemental_knowledge;
