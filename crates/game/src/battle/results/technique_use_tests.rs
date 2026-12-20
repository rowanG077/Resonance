//! Candidate accounting tests isolate known membership while retaining real action admission.
use super::{test_support::*, *};
use resonance_battle::Activity;

fn arte(data: &SessionData, original: u32) -> Result<ArteKey> {
    super::test_support::native_key(data, original)
}

fn fixture(formation: &[u8], initial: u16, previous: Option<&Party>) -> Result<Scenario> {
    let mut installed = Installed::new(formation, 2, &[(1, 1), (3, 66)])?;
    let party = &mut installed.party;
    let data = &installed.source.session;
    if let Some(previous) = previous {
        *party = previous.clone();
    }
    party.formation = super::test_support::formation_keys(data, formation)?;
    party.field_leader = party.formation.first().cloned();
    party.settings.battle_controls = [0; 4];
    // Keep durable battle stats while limiting level-based learning.
    party.members[0].level = 1;
    party.members[2].level = 2;
    party.members[0].training.techniques = [arte(data, 1)?].into();
    party.members[2].training.techniques = [arte(data, 66)?].into();

    // A subsequent preparation must use the committed totals, including forgotten history.
    for (member, id, total) in [(0, 1, 17), (2, 66, initial), (2, 67, 432)] {
        let uses = &mut party.members[member].training.technique_uses;
        let key = arte(data, id)?;
        if previous.is_none() {
            uses.insert(key, total);
        } else {
            assert_eq!(uses[&key], total);
        }
    }
    installed.start()
}

fn visit(f: &mut Scenario, command_input: Input) -> Result<(BattleFrame, Vec<Event>)> {
    let battle = f
        .lifecycle
        .commands()
        .frame()
        .map_or_else(BattleInput::default, |frame| {
            let mut controller = resonance_battle::ControlInput::neutral(frame.actor);
            controller.target_step = command_input.step;
            BattleInput::from(controller)
        });
    f.command_with(command_input, battle)
}

fn selected_tech_target(fixture: &Scenario) -> Option<ActorId> {
    match fixture.lifecycle.commands().frame()?.view {
        View::TechTarget(tech) => tech.selected,
        _ => None,
    }
}

fn release_fire_ball(f: &mut Scenario, initial: u16) -> Result<()> {
    f.enter()?;
    let actor = f.live().actor_for(3)?;
    let session = f.live().session.clone();
    let fire_ball = technique(&session, 66)?;
    let mut input = f.cast_request(actor, fire_ball)?;
    let expected = (initial + 1).min(999);
    let mut chanted = false;
    for _ in 0..600 {
        f.lifecycle
            .live_mut()
            .world_update(&mut f.battle, std::mem::take(&mut input))?;
        // Live usage is immediately observable without publishing a Party snapshot.
        let total = f.battle.technique_uses(actor, fire_ball).unwrap();
        let uses = &f.live().party.members[2].training.technique_uses;
        assert_eq!(uses[&arte(&session, 66)?], initial);
        assert!(!uses.contains_key(&arte(&session, 204)?));
        assert_eq!(uses[&arte(&session, 67)?], 432);
        assert!(!f.battle.is_diagnostic());
        chanted |= matches!(f.battle.activity(actor), Activity::Casting { .. });
        if total > initial {
            assert!(chanted);
            let facts = &f.battle.ledger().achievements[actor];
            observe!(facts.used_arte, total => expected);
            // Casting snapshots the prior total; release does not update it.
            assert_eq!(f.actor(actor).proficiency, (initial / 50).min(5) as u8);
            return Ok(());
        }
        assert_eq!(total, initial);
    }
    anyhow::bail!("actual Fire Ball did not reach the ordinary release counter")
}

fn open_tech_selector() -> Result<(Scenario, ActorId)> {
    let mut installed = Installed::new(&[1, 3], 2, &[(1, 1)])?;
    // The command channel also owns targeting for an automatic actor.
    installed.party.settings.battle_controls = [2, 0, 0, 0];
    installed.party.members[0].set_active_shortcuts([
        Some(arte(&installed.source.session, 1)?),
        None,
        None,
        None,
    ]);
    let mut fixture = installed.enter()?;
    let actor = fixture.live().actor_for(1)?;
    visit(&mut fixture, Input::open())?;
    assert_eq!(fixture.view(), View::Strip);
    select_tech(&mut fixture, actor)?;
    Ok((fixture, actor))
}

fn select_tech(f: &mut Scenario, actor: ActorId) -> Result<()> {
    visit(f, Input::confirm())?;
    assert_eq!(f.view(), View::Editor(Page::Tech));
    for tick in 0..100 {
        let (frame, _) = visit(
            f,
            Input {
                shared_menu: (tick >= 20).then_some(MenuAction::Confirm),
                ..Default::default()
            },
        )?;
        if frame.target_selector == Some(actor) {
            return Ok(());
        }
    }
    anyhow::bail!("real Tech page did not enter target state")
}

#[test]
#[ignore = "requires cooked technique/profile assets; CPU only"]
fn failed_target_draw_releases_combat_and_allows_reopening() -> Result<()> {
    let (mut f, _) = open_tech_selector()?;
    f.recover_page()?;
    assert_eq!(f.view(), View::Strip);
    visit(&mut f, Input::cancel())?;
    assert!(f.lifecycle.commands().frame().is_none());
    let before = f.battle.ledger().elapsed_ticks;
    let (frame, _) = visit(&mut f, Input::default())?;
    observe!(frame.target_selector.is_none(), f.battle.ledger().elapsed_ticks => before + 1);
    visit(&mut f, Input::open())?;
    assert_eq!(f.view(), View::Strip);
    Ok(())
}

#[test]
#[ignore = "requires cooked technique/profile assets; CPU only"]
fn tech_command_selector_owns_target_lifetime_and_live_confirmation() -> Result<()> {
    let (mut f, actor) = open_tech_selector()?;
    let changed = Event::Cue(symphonia_constants::BattleCue::TargetChanged.raw());
    let ordinary_target = f.battle.target(actor).context("missing ordinary target")?;
    let first_tech_target = selected_tech_target(&f).context("Tech page has no selected target")?;
    assert!(matches!(f.view(), View::TechTarget(_)));

    // Neutral frames keep the command-owned selector alive and do not change
    // the ordinary controller target.
    trace! {
        visit(&mut f, Input::default()) => |(frame, events)| {
            frame.target_selector => Some(actor),
            f.battle.target(actor) => Some(ordinary_target),
            events.contains(&changed) => false,
        }
        visit(&mut f, Input::step(1)) => |(frame, events)| {
            frame.target_selector => Some(actor),
            events.contains(&changed) => true,
            f.battle.target(actor) => Some(ordinary_target),
        }
    }
    let cycled_target = selected_tech_target(&f).context("Tech page lost its cycled target")?;
    assert_ne!(cycled_target, first_tech_target);

    let expected = f.battle.select_target_step(actor, Some(cycled_target), 1);
    trace! {
        visit(&mut f, Input::step(1)) => |(frame, _)| {
            selected_tech_target(&f) => expected,
            frame.actors[actor.index()].target => expected,
            f.battle.target(actor) => Some(ordinary_target),
        }
        visit(&mut f, Input::cancel()) => |(frame, events)| {
            events.contains(&Event::Cue(3)) => true,
            frame.target_selector => None,
            f.view() => View::Strip,
            f.battle.target(actor) => Some(ordinary_target),
            selected_tech_target(&f) => None,
        }
    }

    // Reopen the page and enter the target state again, then make the live TP
    // admission fail.  A failed A leaves the temporary selector open.
    select_tech(&mut f, actor)?;
    f.battle.set_actor_vitals(actor, 100, 100, 0, 30)?;
    let (low_tp, denied_events) = visit(&mut f, Input::confirm())?;
    assert_eq!(low_tp.target_selector, Some(actor));
    assert!(denied_events.contains(&Event::Cue(4)));
    assert!(!denied_events.contains(&Event::Cue(2)));
    assert_eq!(f.battle.pending_technique_target(actor), None);

    // Restore TP and confirm with a same-visit direction.  The successful
    // target confirmation closes to combat and records the caster's physical
    // controller as issuer.
    f.battle.set_actor_vitals(actor, 100, 100, 30, 30)?;
    let pre_confirm_target =
        selected_tech_target(&f).context("Tech page lost its pre-confirm target")?;
    let (closed, events) = visit(
        &mut f,
        Input {
            step: -1,
            ..Input::confirm()
        },
    )?;
    observe!("closed Tech selector";
        closed.target_selector.is_none();
        f.lifecycle.commands().frame().is_none();
        events.contains(&Event::VoiceStreamsPaused(false));
        f.battle.pending_technique_issuer(actor) => Some(ControllerPort::One);
    );
    let queued_target = f
        .battle
        .pending_technique_target(actor)
        .context("missing queued target")?;
    assert_ne!(queued_target, pre_confirm_target);
    assert_eq!(f.battle.target(actor), Some(ordinary_target));
    let id = technique(&f.live().session, 1)?;
    let action = f.battle.prepared_technique(actor, id).unwrap().action;
    observe!("rejected live queue";
        !f.battle.queue_technique(actor, action)?;
        f.battle.pending_technique_target(actor) => Some(queued_target);
    );
    Ok(())
}

#[test]
#[ignore = "requires current prepared battle assets; CPU only"]
fn learned_technique_appears_on_menu_entry_and_preserves_later_user_edits() -> Result<()> {
    use MenuAction::{Alternate, Confirm, Details, Menu, Right, Up};
    let mut f = Scenario::active(&[8, 1], 2)?;
    let (learned, learned_core, learned_ui) = f.arte(201)?;
    let actor = f.leader();
    let action = f.battle.record_technique_acquisition(actor, learned_core)?;
    f.battle.forget_technique(actor, action)?;
    f.open(Page::Tech, 0)?;
    let before = &f.live().party.members[7];
    let empty = [None, None, None, None];
    observe!(!before.training.techniques.contains(&learned), before.active_shortcuts() => empty);
    f.battle.record_technique_acquisition(actor, learned_core)?;
    f.lifecycle
        .live_mut()
        .world_update(&mut f.battle, BattleInput::default())?;
    assert_eq!(
        f.battle.technique_is_current(actor, learned_core),
        Some(true)
    );
    let after = &f.live().party.members[7];
    assert!(after.training.techniques.contains(&learned));
    assert_eq!(after.active_shortcuts()[0], Some(learned.clone()));

    f.open(Page::Tech, 0)?;
    let view = f.roster(&[false; 4])?;
    // Both the list and the initial shortcut must show the newly learned arte.
    observe!(
        f.ui_value("menu::tech_state::focus") => crate::common::tech::Focus::Shortcuts,
        f.ui_value("menu::tech_state::slot") => 0,
    );
    let row = view
        .technique_list(0)?
        .iter()
        .position(|&id| id == learned_ui)
        .unwrap();
    observe!("newly learned Tech";
        view.party.members[7].training.techniques.contains(&learned);
        view.party.members[7].shortcut(0).map(|s| s.technique) => Some(learned.clone());
        view.available(7, learned_ui);
    );
    // Clear the slot, then toggle the learned arte in the Auto list.
    let mode = view.control_mode_at(0);
    f.edit_all(&[Alternate, Up])?;
    for _ in mode..2 {
        f.edit(Details)?;
    }
    f.edit(Confirm)?;
    for _ in 0..row {
        f.edit(Right)?;
    }
    f.edit(Menu)?;
    f.open(Page::Tech, 0)?;
    let edited = &f.live().party.members[7];
    observe!(edited.active_shortcuts()[0] => None, edited.disabled_techniques.contains(&learned));
    let saved = f.escape_save()?;
    assert!(saved.members[7].training.techniques.contains(&learned));
    assert!(saved.members[7].disabled_techniques.contains(&learned));
    assert_eq!(saved.members[7].active_shortcuts()[0], None);
    assert_eq!(saved.members[7].training.technique_uses[&learned], 0);
    let next = Scenario::reload(&[8, 1], 2, saved)?;
    let learned_core = technique(&next.live().session, 201)?;
    let actor = next.live().setup.actors[0].0;
    let prepared = next.battle.prepared_technique(actor, learned_core).unwrap();
    observe!("reloaded action set";
        next.battle.technique_is_current(actor, learned_core) => Some(true);
        next.live().party.members[7].active_shortcuts() => empty;
        !next.battle.technique_enabled(actor, prepared.action);
        next.battle.technique_uses(actor, learned_core) => Some(0);
    );
    Ok(())
}

resonance_content::scenarios! { "requires cooked technique/profile assets; CPU only";
    setup {}
    usage_projects_at_menu_and_finish_boundaries_across_two_battles {
        let mut saved = None;
        for (battle_index, formation) in [[1, 3], [3, 1]].into_iter().enumerate() {
            let initial = 49 + battle_index as u16;
            let mut f = fixture(&formation, initial, saved.as_ref())?;
            let session = f.live().session.clone();
            let fire_ball = arte(&session, 66)?;
            let actor = f.live().actor_for(3)?;
            assert_eq!(actor.index(), 1 - battle_index);
            release_fire_ball(&mut f, initial)?;
            let total = initial + 1;
            let ledger = f.battle.ledger().clone();
            for _ in 0..3 {
                f.open(Page::Strategy, 0)?;
                assert_eq!(
                    f.live().party.members[2].training.technique_uses[&fire_ball],
                    total
                );
            }
            assert_eq!(f.battle.ledger(), &ledger);
            assert_eq!(f.field.members[2].training.technique_uses[&fire_ball], initial);
            let forgotten = arte(&f.live().session, 67)?;
            let completed = f.settle_escape()?;
            assert_eq!(completed.party.members[2].training.technique_uses[&fire_ball], total);
            assert_eq!(completed.party.members[2].training.technique_uses[&forgotten], 432);
            let party = if battle_index == 0 {
                super::test_support::commit_once(f.field, &session, completed)?
            } else {
                completed.party
            };
            assert_eq!(party.members[2].training.technique_uses[&fire_ball], total);
            saved = Some(party);
        }
    }

    failed_vital_snapshot_does_not_publish_technique_counts {
        let mut f = fixture(&[3, 1], 49, None)?;
        // Deliberately stale projection rows expose accidental partial writes; no
        // source event is fabricated and the immutable core totals remain 49/17.
        let candidate = f.lifecycle.live_mut();
        for (index, id, uses) in [(2,66,1), (0,1,2)] {
            candidate.party.members[index].training.technique_uses.insert(arte(&candidate.session,id)?, uses);
        }
        let late_id = f.actor_id(1);
        let late = f.actor(late_id).clone();
        f.battle
            .set_actor_vitals(late_id, 65_536, 65_536, late.tp, late.equipment.max_tp)?;
        assert!(preserves!(f.lifecycle.live_mut().sync_party(&f.battle); f.party_value()?).is_err());
        f.battle.set_actor_vitals(
            late_id,
            late.hp,
            late.equipment.max_hp,
            late.tp,
            late.equipment.max_tp,
        )?;
        f.lifecycle.live_mut().sync_party(&f.battle)?;
        for (member, id, total) in [(2, 66, 49), (0, 1, 17), (2, 67, 432)] {
            let key = arte(&f.live().session, id)?;
            assert_eq!(
                f.live().party.members[member].training.technique_uses[&key],
                total
            );
        }
    }
}
