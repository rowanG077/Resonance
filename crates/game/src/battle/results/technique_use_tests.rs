//! Candidate accounting tests isolate known membership while retaining real action admission.
use super::item_tests::{
    Display, PreparedFixture, enter_battle, escape, prepared_fixture_with_party,
};
use super::*;
use crate::battle::{
    command::{Event, Input, View},
    lifecycle,
};
use crate::menu::{MenuAction, Page};
use resonance_battle::ControllerPort;
use resonance_battle::TechniqueId;
use resonance_battle::{ActionRequest, Activity, BattleFrame, BattleInput};

fn arte(data: &SessionData, original: u32) -> Result<ArteKey> {
    super::test_support::native_key(data, original)
}
fn technique(data: &SessionData, original: u32) -> Result<TechniqueId> {
    Ok(TechniqueId(
        super::test_support::native_handle::<ArteEntry>(data, original)?,
    ))
}

fn fixture(formation: &[u8], initial: u16, previous: Option<&Party>) -> Result<PreparedFixture> {
    prepared_fixture_with_party(formation, 2, &[(1, 1), (3, 66)], |party, data, _| {
        if let Some(previous) = previous {
            *party = previous.clone();
        }
        party.formation = super::test_support::formation_keys(data, formation)?;
        party.field_leader = party.formation.first().cloned();
        party.settings.battle_controls = [0; 4];
        // Keep durable battle stats while limiting level-based learning.
        party.members[0].level = 1;
        party.members[2].level = 2;
        party.members[0].techniques = [arte(data, 1)?].into();
        party.members[2].techniques = [arte(data, 66)?].into();

        // A subsequent preparation must use the committed totals, including forgotten history.
        for (member, id, total) in [(0, 1, 17), (2, 66, initial), (2, 67, 432)] {
            let uses = &mut party.members[member].technique_uses;
            let key = arte(data, id)?;
            if previous.is_none() {
                uses.insert(key, total);
            } else {
                assert_eq!(uses[&key], total);
            }
        }
        Ok(())
    })
}

fn visit(f: &mut PreparedFixture, command_input: Input) -> Result<(BattleFrame, Vec<Event>)> {
    let battle = f
        .lifecycle
        .command_frame()
        .map_or_else(BattleInput::default, |frame| {
            let mut controller = resonance_battle::ControlInput::neutral(frame.actor);
            controller.target_step = command_input.step;
            BattleInput::from(controller)
        });
    let frame = f.lifecycle.step(
        &mut f.battle,
        lifecycle::Input {
            command: command_input,
            battle,
            ..Default::default()
        },
        &mut f.candidate,
        &mut Display,
    )?;
    Ok((frame, f.lifecycle.take_command_events()))
}

fn selected_tech_target(fixture: &PreparedFixture) -> Option<ActorId> {
    match fixture.lifecycle.command_frame()?.view {
        View::TechTarget { target } => target,
        _ => None,
    }
}

fn release_fire_ball(f: &mut PreparedFixture, initial: u16) -> Result<()> {
    enter_battle(&mut f.candidate, &mut f.battle)?;
    let actor = f.candidate.actor_for(3)?;
    let session = f.candidate.session.clone();
    let fire_ball = technique(&session, 66)?;
    let request = ActionRequest {
        actor,
        target: f.battle.target(actor).context("missing Fire Ball target")?,
        action: f
            .battle
            .prepared_technique(actor, fire_ball)
            .unwrap()
            .action,
    };
    let expected = (initial + 1).min(999);
    let mut chanted = false;
    for update in 0..600 {
        f.candidate.world_update(
            &mut f.battle,
            BattleInput {
                actions: if update == 0 { vec![request] } else { vec![] },
                ..Default::default()
            },
        )?;
        // Live usage is immediately observable without publishing a Party snapshot.
        let total = f.battle.technique_uses(actor, fire_ball).unwrap();
        let uses = &f.candidate.party.members[2].technique_uses;
        assert_eq!(uses[&arte(&session, 66)?], initial);
        assert!(!uses.contains_key(&arte(&session, 204)?));
        assert_eq!(uses[&arte(&session, 67)?], 432);
        assert!(!f.battle.is_diagnostic());
        chanted |= matches!(f.battle.activity(actor), Activity::Casting { .. });
        if total > initial {
            assert!(chanted);
            let facts = &f.battle.ledger().achievements[actor.index()];
            assert!(facts.used_arte);
            assert_eq!(total, expected);
            // Casting snapshots the prior total; release does not update it.
            assert_eq!(
                f.battle.actors()[actor.index()].proficiency,
                (initial / 50).min(5) as u8
            );
            return Ok(());
        }
        assert_eq!(total, initial);
    }
    anyhow::bail!("actual Fire Ball did not reach the ordinary release counter")
}

fn open_tech_selector() -> Result<(PreparedFixture, ActorId)> {
    let mut fixture = prepared_fixture_with_party(&[1, 3], 2, &[(1, 1)], |party, data, _| {
        // The command channel also owns targeting for an automatic actor.
        party.settings.battle_controls = [2, 0, 0, 0];
        party.members[0].set_active_shortcuts([Some(arte(data, 1)?), None, None, None]);
        Ok(())
    })?;
    enter_battle(&mut fixture.candidate, &mut fixture.battle)?;
    let actor = fixture.candidate.actor_for(1)?;
    visit(&mut fixture, Input::open())?;
    assert_eq!(fixture.view(), View::Strip);
    select_tech(&mut fixture, actor)?;
    Ok((fixture, actor))
}

fn select_tech(f: &mut PreparedFixture, actor: ActorId) -> Result<()> {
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
    f.lifecycle
        .recover_command_page(&mut f.battle, &mut f.candidate)?;
    assert_eq!(f.view(), View::Strip);
    visit(&mut f, Input::cancel())?;
    assert!(f.lifecycle.command_frame().is_none());
    let before = f.battle.ledger().elapsed_ticks;
    let (frame, _) = visit(&mut f, Input::default())?;
    assert!(frame.target_selector.is_none());
    assert_eq!(f.battle.ledger().elapsed_ticks, before + 1);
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
    assert!(matches!(f.view(), View::TechTarget { .. }));

    // Neutral frames keep the command-owned selector alive and do not change
    // the ordinary controller target.
    let (neutral, neutral_events) = visit(&mut f, Input::default())?;
    assert_eq!(neutral.target_selector, Some(actor));
    assert_eq!(f.battle.target(actor), Some(ordinary_target));
    assert!(!neutral_events.contains(&changed));

    // Direction and A share one command visit.  Direction is applied before
    // confirmation, including for an Auto owner whose BattleInput omits it.
    let (cycled, cycled_events) = visit(&mut f, Input::step(1))?;
    let cycled_target = selected_tech_target(&f).context("Tech page lost its cycled target")?;
    assert!(cycled.target_selector == Some(actor));
    assert_ne!(cycled_target, first_tech_target);
    assert!(cycled_events.contains(&changed));
    assert_eq!(f.battle.target(actor), Some(ordinary_target));

    let expected = f.battle.select_target_step(actor, Some(cycled_target), 1);
    let (second_cycle, _) = visit(&mut f, Input::step(1))?;
    assert_eq!(selected_tech_target(&f), expected);
    assert_eq!(second_cycle.targets[actor.index()], expected);
    assert_eq!(f.battle.target(actor), Some(ordinary_target));

    let (cancelled, events) = visit(&mut f, Input::cancel())?;
    assert!(events.contains(&Event::Cue(3)));
    assert!(cancelled.target_selector.is_none());
    assert!(matches!(f.view(), View::Strip));
    assert_eq!(f.battle.target(actor), Some(ordinary_target));
    assert_eq!(selected_tech_target(&f), None);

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
    assert!(closed.target_selector.is_none());
    assert!(f.lifecycle.command_frame().is_none());
    assert!(events.contains(&Event::VoiceStreamsPaused(false)));
    assert_eq!(
        f.battle.pending_technique_issuer(actor),
        Some(ControllerPort::One)
    );
    let queued_target = f
        .battle
        .pending_technique_target(actor)
        .context("missing queued target")?;
    assert_ne!(queued_target, pre_confirm_target);
    assert_eq!(f.battle.target(actor), Some(ordinary_target));
    let id = technique(&f.candidate.session, 1)?;
    let action = f.battle.prepared_technique(actor, id).unwrap().action;
    assert!(!f.battle.queue_technique(actor, action)?);
    assert_eq!(
        f.battle.pending_technique_target(actor),
        Some(queued_target)
    );
    Ok(())
}

#[test]
#[ignore = "requires current prepared battle assets; CPU only"]
fn learned_technique_appears_on_menu_entry_and_preserves_later_user_edits() -> Result<()> {
    use MenuAction::{Alternate, Confirm, Details, Menu, Right, Up};
    let mut f = prepared_fixture_with_party(&[8, 1], 2, &[], |_, _, _| Ok(()))?;
    enter_battle(&mut f.candidate, &mut f.battle)?;
    let learned = arte(&f.candidate.session, 201)?;
    let learned_core = f.candidate.technique_handle(&learned)?;
    let learned_ui = f.candidate.menus.arte_ui_handle(&learned)?;
    let actor = f.candidate.setup.actors[0].0;
    let action = f.battle.record_technique_acquisition(actor, learned_core)?;
    f.battle.forget_technique(actor, action)?;
    f.candidate.open_editor(&f.battle, Page::Tech, 0)?;
    let before = &f.candidate.party.members[7];
    let empty = [None, None, None, None];
    assert!(!before.techniques.contains(&learned));
    assert_eq!(before.active_shortcuts(), empty);
    f.battle.record_technique_acquisition(actor, learned_core)?;
    f.candidate
        .world_update(&mut f.battle, BattleInput::default())?;
    assert_eq!(
        f.battle.technique_is_current(actor, learned_core),
        Some(true)
    );
    let after = &f.candidate.party.members[7];
    assert!(after.techniques.contains(&learned));
    assert_eq!(after.active_shortcuts()[0], Some(learned.clone()));

    f.candidate.open_editor(&f.battle, Page::Tech, 0)?;
    let view = f.candidate.editor_roster(&[false; 4], &f.battle)?;
    // Both the list and the initial shortcut must show the newly learned arte.
    assert_eq!(f.candidate.editor_value("menu::tech_state::focus"), 8);
    assert_eq!(f.candidate.editor_value("menu::tech_state::slot"), 0);
    let row = view
        .technique_list(0)?
        .iter()
        .position(|&id| id == learned_ui)
        .unwrap();
    assert!(view.party.members[7].techniques.contains(&learned));
    assert_eq!(
        view.party.members[7].shortcut(0).map(|s| s.technique),
        Some(learned.clone())
    );
    assert!(view.available(7, learned_ui));
    // Clear the slot, then toggle the learned arte in the Auto list.
    let mode = view.control_mode_at(0);
    f.edit(Alternate)?;
    f.edit(Up)?;
    for _ in mode..2 {
        f.edit(Details)?;
    }
    f.edit(Confirm)?;
    for _ in 0..row {
        f.edit(Right)?;
    }
    f.edit(Menu)?;
    f.candidate.open_editor(&f.battle, Page::Tech, 0)?;
    let edited = &f.candidate.party.members[7];
    assert_eq!(edited.active_shortcuts()[0], None);
    assert!(edited.disabled_techniques.contains(&learned));
    let outcome = escape(&mut f.candidate, &mut f.battle)?;
    let completed = f.candidate.finish(&f.battle, &outcome)?;
    let saved: Party = serde_json::from_slice(&serde_json::to_vec(&completed.party)?)?;
    assert!(saved.members[7].techniques.contains(&learned));
    assert!(saved.members[7].disabled_techniques.contains(&learned));
    assert_eq!(saved.members[7].active_shortcuts()[0], None);
    assert_eq!(saved.members[7].technique_uses[&learned], 0);
    let next = prepared_fixture_with_party(&[8, 1], 2, &[], |party, _, _| {
        *party = saved;
        Ok(())
    })?;
    let learned_core = technique(&next.candidate.session, 201)?;
    let actor = next.candidate.setup.actors[0].0;
    let prepared = next.battle.prepared_technique(actor, learned_core).unwrap();
    assert_eq!(
        next.battle.technique_is_current(actor, learned_core),
        Some(true)
    );
    assert_eq!(next.candidate.party.members[7].active_shortcuts(), empty);
    assert!(!next.battle.technique_enabled(actor, prepared.action));
    assert_eq!(next.battle.technique_uses(actor, learned_core), Some(0));
    Ok(())
}

#[test]
#[ignore = "requires cooked technique/profile assets; CPU only"]
fn usage_projects_at_menu_and_finish_boundaries_across_two_battles() -> Result<()> {
    let mut saved = None;
    for (battle_index, formation) in [[1, 3], [3, 1]].into_iter().enumerate() {
        let initial = 49 + battle_index as u16;
        let mut f = fixture(&formation, initial, saved.as_ref())?;
        let session = f.candidate.session.clone();
        let fire_ball = arte(&session, 66)?;
        let actor = f.candidate.actor_for(3)?;
        assert_eq!(actor.index(), 1 - battle_index);
        release_fire_ball(&mut f, initial)?;
        let total = initial + 1;
        let ledger = f.battle.ledger().clone();
        for _ in 0..3 {
            f.candidate.open_editor(&f.battle, Page::Strategy, 0)?;
            assert_eq!(
                f.candidate.party.members[2].technique_uses[&fire_ball],
                total
            );
        }
        assert_eq!(f.battle.ledger(), &ledger);
        assert_eq!(f.field.members[2].technique_uses[&fire_ball], initial);
        let forgotten = arte(&f.candidate.session, 67)?;
        let outcome = escape(&mut f.candidate, &mut f.battle)?;
        let completed = f.candidate.finish(&f.battle, &outcome)?;
        assert_eq!(completed.party.members[2].technique_uses[&fire_ball], total);
        assert_eq!(completed.party.members[2].technique_uses[&forgotten], 432);
        let party = if battle_index == 0 {
            super::strategy_tests::commit_once(f.field, &session, completed)?
        } else {
            completed.party
        };
        assert_eq!(party.members[2].technique_uses[&fire_ball], total);
        saved = Some(party);
    }
    Ok(())
}

#[test]
#[ignore = "requires cooked technique/profile assets; CPU only"]
fn failed_vital_snapshot_does_not_publish_technique_counts() -> Result<()> {
    let mut f = fixture(&[3, 1], 49, None)?;
    // Deliberately stale projection rows expose accidental partial writes; no
    // source event is fabricated and the immutable core totals remain 49/17.
    f.candidate.party.members[2]
        .technique_uses
        .insert(arte(&f.candidate.session, 66)?, 1);
    f.candidate.party.members[0]
        .technique_uses
        .insert(arte(&f.candidate.session, 1)?, 2);
    let before = serde_json::to_value(&f.candidate.party)?;
    let late_id = f.candidate.setup.actors[1].0;
    let late = f.battle.actors()[late_id.index()].clone();
    f.battle
        .set_actor_vitals(late_id, 65_536, 65_536, late.tp, late.equipment.max_tp)?;
    assert!(f.candidate.sync_party(&f.battle).is_err());
    assert_eq!(serde_json::to_value(&f.candidate.party)?, before);
    f.battle.set_actor_vitals(
        late_id,
        late.hp,
        late.equipment.max_hp,
        late.tp,
        late.equipment.max_tp,
    )?;
    f.candidate.sync_party(&f.battle)?;
    for (member, id, total) in [(2, 66, 49), (0, 1, 17), (2, 67, 432)] {
        let key = arte(&f.candidate.session, id)?;
        assert_eq!(
            f.candidate.party.members[member].technique_uses[&key],
            total
        );
    }
    Ok(())
}
