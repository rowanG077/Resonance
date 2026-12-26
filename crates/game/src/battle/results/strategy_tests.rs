//! Native CPU scenarios at prepared Candidate and command boundaries.
use super::test_support::{
    Display, PreparedFixture, command_visit as visit, enter_battle, escape, native_battle,
    native_fixture, prepared_fixture, prepared_fixture_with_party, step,
};
#[cfg(feature = "test-support")]
use super::test_support::{LoadedFixture, load_fixture};
use super::test_support::{formation_keys, native_handle, native_key};
use super::*;
#[cfg(feature = "test-support")]
use crate::battle::encounter::PrepareOptions;
use crate::battle::{
    command::{Command, Event, Input, InputKind, View},
    lifecycle,
};
use crate::menu::{MenuAction::*, Page};
use resonance_battle::{ActionRequest, Activity, BattleFrame, BattleInput, item::Release};
#[cfg(feature = "test-support")]
use resonance_content::diagnostics::Diagnostics;

fn idle(f: &mut PreparedFixture, ticks: usize) -> Result<()> {
    for _ in 0..ticks {
        visit(f, Default::default())?;
    }
    Ok(())
}

fn issue_order(f: &mut PreparedFixture, order: QuickOrder, command: Input) -> Result<BattleFrame> {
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
    let mut f = prepared_fixture_with_party(&[1, 3], 2, &[], |party, _, _| {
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
    idle(&mut f, 60)?;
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
    let mut f = prepared_fixture_with_party(&[1, 3], 2, &[], |party, _, menus| {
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
    let open_menu = Input::open();
    let leader = f.candidate.setup.actors[0].0.index();
    let orders = |f: &PreparedFixture| f.battle.ledger().achievements[leader].orders_as_leader;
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
    idle(&mut f, 158)?;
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
    idle(&mut f, 59)?;
    assert_eq!(f.candidate.active_order(), QuickOrder::UpperPreset);
    assert_eq!(orders(&f), 0);
    visit(&mut f, Default::default())?;
    assert_eq!(f.candidate.active_order(), QuickOrder::LeftPreset);
    f.candidate.finish_strategy(&mut f.battle)?;
    assert_eq!(orders(&f), 1);
    for &(actor, _) in &f.candidate.setup.actors {
        assert_eq!(f.battle.companion_choices(actor).unwrap(), [2, 1, 6]);
    }
    issue_order(&mut f, QuickOrder::Cancel, open_menu)?;
    idle(&mut f, 60)?;
    assert_eq!(orders(&f), 1);
    assert_eq!(f.lifecycle.order_selection(), QuickOrder::Cancel);
    assert_eq!(f.candidate.active_order(), QuickOrder::LeftPreset);
    visit(&mut f, Input::cancel())?;
    assert_eq!(f.candidate.active_order(), QuickOrder::Cancel);
    for &(actor, ref character) in &f.candidate.setup.actors {
        let personal = f.field.member(character).unwrap().strategy;
        assert_eq!(f.battle.companion_choices(actor).unwrap(), personal);
        assert_eq!(
            f.candidate.party.member(character).unwrap().strategy,
            personal
        );
    }
    assert_eq!(orders(&f), 2);
    assert_eq!(f.candidate.party.strategy_presets, f.field.strategy_presets);
    Ok(())
}
pub(super) fn shared(
    f: &mut PreparedFixture,
    input: crate::menu::Input,
) -> Result<(BattleFrame, Vec<Event>)> {
    // Slot3 deliberately differs from the slot0 command owner. The physical
    // four-pad merge belongs to presentation; this verifies its game boundary.
    visit(
        f,
        Input {
            controller: resonance_battle::ControllerPort::Four,
            shared_menu: input,
            ..Default::default()
        },
    )
}
fn open(f: &mut PreparedFixture) -> Result<()> {
    let events = f.open_command(Command::Strategy)?;
    assert!(events.contains(&Event::Cue(2)));
    assert_eq!(f.view(), View::Editor(Page::Strategy));
    let strip = f.candidate.command_script().unwrap();
    assert_eq!(
        strip.value("menu::battle_state::selected"),
        Some(Command::Strategy as i32)
    );
    assert_eq!(f.lifecycle.command_input_kind(), InputKind::SharedMenu);
    Ok(())
}
fn cursor(f: &PreparedFixture, key: &str) -> i32 {
    f.candidate
        .editor_value(&format!("menu::strategy_state::view.{key}"))
}

fn strategy_options(f: &PreparedFixture) -> Result<(usize, Vec<usize>)> {
    let value = |name| usize::try_from(cursor(f, name));
    let options = f
        .candidate
        .strategy_page()
        .options(value("character")?, value("group")?)?;
    Ok((value("option")?, options.collect()))
}
fn settle(f: &mut PreparedFixture) -> Result<()> {
    for _ in 0..12 {
        shared(f, None)?;
        if cursor(f, "fade") == 0 {
            return Ok(());
        }
    }
    anyhow::bail!("Strategy did not settle")
}
fn close(f: &mut PreparedFixture) -> Result<()> {
    shared(f, Some(Cancel))?;
    for _ in 0..12 {
        let (_, events) = shared(f, None)?;
        assert!(!events.contains(&Event::VoiceStreamsPaused(false)));
        if f.lifecycle.command_input_kind() == InputKind::Command {
            assert!(matches!(f.view(), View::Strip));
            return Ok(());
        }
    }
    anyhow::bail!("Strategy did not close")
}

fn edit_setting(f: &mut PreparedFixture, choice: u8) -> Result<()> {
    shared(f, Some(Confirm))?;
    let (option, options) = strategy_options(f)?;
    let desired = options
        .iter()
        .position(|&id| id == usize::from(choice))
        .context("fixture Strategy option unavailable")?;
    let action = if desired > option { Down } else { Up };
    for _ in 0..option.abs_diff(desired) {
        shared(f, Some(action))?;
    }
    shared(f, Some(Confirm))?;
    Ok(())
}
// Strategy and Unison must both preserve a live item reservation and chant.
pub(super) fn queue_item(f: &mut PreparedFixture, casting: bool) -> Result<ActorId> {
    let user = f.candidate.setup.actors[0].0;
    if casting {
        let target = f.battle.target(user).context("missing Fire Ball target")?;
        let fire_ball = TechniqueId(native_handle::<ArteEntry>(&f.candidate.session, 66)?);
        let action = f.battle.prepared_technique(user, fire_ball).unwrap().action;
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

    Ok(user)
}

pub(super) fn finish_item(f: &mut PreparedFixture, user: ActorId) -> Result<ItemKey> {
    for _ in 0..600 {
        step(&mut f.candidate, &mut f.battle)?;
        if f.battle.pending_item().is_none() {
            break;
        }
    }
    assert!(f.battle.pending_item().is_none());

    let item: ItemKey = native_key(&f.candidate.session, 1)?;
    assert_eq!(f.candidate.party.items[&item], 1);
    assert_eq!(f.battle.ledger().items[user.index()], 1);
    assert!(!f.battle.is_diagnostic());
    Ok(item)
}

pub(super) fn commit_once(
    field: Party,
    session: &SessionData,
    completed: Completed,
) -> Result<Party> {
    let library = session
        .namespace
        .clone()
        .context("fixture namespace is missing")?;
    let mut events = field_call(field, library)?;
    let world = &mut events.world;
    let request = world
        .battle_request
        .take()
        .context("missing suspended field caller")?;
    let duplicate = Completed {
        party: completed.party.clone(),
        gameplay_random: completed.gameplay_random,
        result: completed.result,
    };
    completed.commit(world, &request)?;
    let saved = serde_json::to_vec(world.party.as_ref().unwrap())?;
    assert!(duplicate.commit(world, &request).is_err());
    assert_eq!(serde_json::to_vec(world.party.as_ref().unwrap())?, saved);

    Ok(serde_json::from_slice(&saved)?)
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
    for arg in [1u16, 13, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0] {
        words.extend([0x0200, arg, 0, 0x3000, 0x4000]);
    }
    words.extend([0x2000 | NativeCall::StartBattle as u16, 0x3000, 0x20ff]);
    let bytes = words
        .into_iter()
        .flat_map(u16::to_be_bytes)
        .collect::<Vec<_>>();
    EventRuntime::with_state(
        Arc::new(Program::decode(&bytes)?),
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
        let user = queue_item(&mut f, casting)?;
        open(&mut f)?;
        let held = f.battle.snapshot();
        let random = f.battle.random_state();
        let ledger = f.battle.ledger().clone();
        let pending = f.battle.pending_item();
        let old_policy = f.battle.companion_choices(user).unwrap();
        settle(&mut f)?;
        assert_eq!(cursor(&f, "focus"), 0);
        for action in [Confirm, Confirm, Down] {
            shared(&mut f, Some(action))?;
        }
        let choice = {
            let (option, options) = strategy_options(&f)?;
            options[option] as u8
        };
        shared(&mut f, Some(Confirm))?;
        assert_eq!(f.candidate.party.members[2].strategy[0], choice);
        assert_eq!(f.field.members[2].strategy, old_policy);
        assert_eq!(f.battle.companion_choices(user), Some(old_policy));
        shared(&mut f, Some(Down))?; // Skill group.
        edit_setting(&mut f, 2)?;
        shared(&mut f, Some(Down))?; // Position group.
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
        shared(&mut f, Some(Cancel))?; // Setting -> Character.
        close(&mut f)?;
        assert!(matches!(f.view(), View::Strip));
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
        assert!(matches!(f.view(), View::Strip));
        assert!(!events.contains(&Event::VoiceStreamsPaused(false)));
        let (_, events) = visit(&mut f, Input::cancel())?;
        assert_eq!(
            events
                .iter()
                .filter(|event| **event == Event::VoiceStreamsPaused(false))
                .count(),
            1
        );
        assert!(f.lifecycle.command_frame().is_none());
        // The source action and reservation continue after the actual strip
        // closes; the shared page never restarts or completes either task.
        let item = finish_item(&mut f, user)?;
        let owner = f.candidate.party.members[2].character.clone();
        let session = f.candidate.session.clone();
        let outcome = escape(&mut f.candidate, &mut f.battle)?;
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
    let mut f = prepared_fixture(&[3, 1], 2, &[])?;
    enter_battle(&mut f.candidate, &mut f.battle)?;
    open(&mut f)?;
    settle(&mut f)?;
    shared(&mut f, Some(Confirm))?;
    edit_setting(&mut f, 2)?;
    shared(&mut f, Some(Cancel))?;
    let first = f.candidate.setup.actors[0].0;
    let last = f.candidate.setup.actors[1].0;
    let first_policy = f.battle.companion_choices(first);
    let last_policy = f.battle.companion_choices(last);
    // A bad saved row prevents publication when the page closes.
    f.candidate.party.members[0].strategy = [9, 1, 1];
    let held = f.battle.snapshot();
    let random = f.battle.random_state();
    let ledger = f.battle.ledger().clone();
    let error = close(&mut f).unwrap_err().to_string();
    assert!(error.contains("invalid companion strategy choices"));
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
fn strategy_script_edits_the_visible_roster_and_keeps_the_field_suspended() -> Result<()> {
    use symphonia_constants::ServiceCue;
    let mut f = native_fixture(
        &[1, 2, 3, 4, 5, 6],
        |_, _, _| Ok(()),
        |mut actors, _| {
            actors[1].availability = ActorAvailability::Absent;
            native_battle(actors)
        },
    )?;
    let before = f.battle.snapshot();
    f.candidate.open_editor(&f.battle, Page::Strategy, 0)?;
    let frame = f.candidate.editor_frame().unwrap();
    assert!(frame.managed && frame.paint.is_some());
    assert_eq!(f.edit(PageDown)?.cue, Some(ServiceCue::Page));
    // Five visible members, so the first page can only shift by one.
    assert_eq!(cursor(&f, "character"), 1);
    assert_eq!(cursor(&f, "first"), 1);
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
    assert_eq!(cursor(&f, "position"), 1);
    assert_eq!(f.candidate.strategy_page().draft_name, "Aecond");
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
        assert_eq!(visit.closed, tick == 11);
        assert!(!visit.changed);
    }
    assert_eq!(f.battle.snapshot().actors, before.actors);
    Ok(())
}

#[test]
fn absent_menu_members_do_not_change_actor_ids_or_saved_formation() -> Result<()> {
    use crate::menu::unison;
    use resonance_battle::ActorAvailability;
    let mut f = native_fixture(
        &[1, 2, 3, 9],
        |party, session, menus| {
            party.settings.battle_controls = [0, 1, 1, 2];
            let arte = native_key::<ArteEntry>(session, 1)?;
            let reserve = &mut party.members[4];
            menus.unison_members.insert(reserve.character.clone());
            menus.techniques.get_mut(&arte).unwrap().unison_usable = true;
            reserve.techniques.insert(arte.clone());
            reserve.set_active_shortcuts([Some(arte.clone()), None, None, None]);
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
    let visible = formation_keys(&f.candidate.session, &[1, 3, 9])?;
    let saved = formation_keys(&f.candidate.session, &[1, 2, 3, 9])?;
    assert_eq!(
        f.candidate
            .menu_actors
            .iter()
            .map(|(id, _)| id.index())
            .collect::<Vec<_>>(),
        [0, 2, 3]
    );
    assert_eq!(f.candidate.items().roster, &f.candidate.menu_actors);
    assert_eq!(f.candidate.menu_party().formation, visible);
    assert_eq!(f.candidate.persistent_party().formation, saved);
    f.candidate.open_editor(&f.battle, Page::Tech, 2)?;
    let connected = [false, false, false, true];
    let tech = f.candidate.editor_roster(&connected, &f.battle)?;
    assert_eq!(tech.party_count(), 3);
    assert_eq!(tech.member_index(2)?, 8);
    assert_eq!(tech.control_mode_at(2), 2);
    assert!(
        tech.shortcut_count(2) == 0,
        "Kratos still belongs to controller slot three"
    );
    assert_eq!(f.candidate.strategy_page().party.formation, visible);
    assert_eq!(
        crate::menu::equipment::Page::for_roster(f.candidate.editor().unwrap(), tech)
            .party
            .formation,
        visible
    );
    let draft = f.candidate.menu_party.as_mut().unwrap();
    draft.settings.battle_controls[1] = 0;
    f.candidate.publish_menu_edits();
    assert_eq!(f.candidate.persistent_party().formation, saved);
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
    let mut ui = crate::menu::script::UiState::default();
    ui.retain("menu::unison_state::slot", 3);
    f.candidate.begin_editor(Page::Unison, &f.battle, ui)?;
    f.edit(Confirm)?;
    assert_eq!(f.candidate.editor_value("menu::unison_state::listing"), 1);
    let list = f.candidate.editor().unwrap().ui.clone();
    let rejected = f.edit(Confirm)?;
    assert_eq!(rejected.cue, Some(symphonia_constants::ServiceCue::Error));
    assert!(!rejected.changed && !rejected.closed);
    assert_eq!(f.candidate.editor().unwrap().ui, list);
    f.edit(Cancel)?;
    assert!(f.edit(Alternate)?.changed);
    let reserve = &f.candidate.persistent_party().members[4];
    assert_eq!(reserve.unison_arte, None);
    assert_eq!(
        reserve.active_shortcuts(),
        f.field.members[4].active_shortcuts()
    );

    let mut ui = crate::menu::script::UiState::default();
    ui.set_encounter("menu::equip_state::battle_character", 7);
    f.candidate.begin_editor(Page::Equip, &f.battle, ui)?;
    assert_eq!(f.candidate.editor_character(), Some(2));
    assert_eq!(f.candidate.menu_party().formation, visible);
    for (action, expected) in [(NextTab, 0), (PreviousTab, 2)] {
        f.edit(action)?;
        assert_eq!(f.candidate.editor_character(), Some(expected));
    }
    super::item_tests::close_equipment(&mut f.candidate, &mut f.battle)?;
    assert_eq!(
        f.candidate.persistent_party().formation,
        formation_keys(&f.candidate.session, &[1, 2, 3, 9, 5, 6, 7, 8])?
    );
    // The second actor is knocked out even if first in the saved formation.
    f.candidate.party.formation.swap(0, 2);
    f.candidate.open_editor(&f.battle, Page::Tech, 0)?;
    f.edit(Up)?;
    f.edit(Right)?;
    assert_eq!(f.candidate.editor_character(), Some(2));
    Ok(())
}

#[cfg(feature = "test-support")]
mod elemental_knowledge;
