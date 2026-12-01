//! Candidate accounting tests isolate known membership while retaining real action admission.
use super::item_tests::{
    Display, PreparedFixture, edge, enter_battle, escape, prepared_fixture_with_party,
};
use super::*;
use crate::battle::{command, lifecycle};
use crate::menu::MenuAction;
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

        if previous.is_none() {
            party.members[0].technique_uses.insert(arte(data, 1)?, 17);
            party.members[2]
                .technique_uses
                .insert(arte(data, 66)?, initial);
            party.members[2].technique_uses.insert(arte(data, 67)?, 432); // Forgotten history, never bound.
        } else {
            // The next preparation must read the committed serialized totals;
            // do not repair persistence using this fixture's expectation.
            assert_eq!(party.members[0].technique_uses[&arte(data, 1)?], 17);
            assert_eq!(party.members[2].technique_uses[&arte(data, 66)?], initial);
            assert_eq!(party.members[2].technique_uses[&arte(data, 67)?], 432);
        }
        Ok(())
    })
}

fn genis(f: &PreparedFixture) -> ActorId {
    f.candidate
        .setup
        .actors
        .iter()
        .find(|(_, character)| {
            *character
                == super::test_support::native_key::<CharacterEntry>(&f.candidate.session, 3)
                    .unwrap()
        })
        .unwrap()
        .0
}

fn command_visit(
    f: &mut PreparedFixture,
    command_input: command::Input,
) -> Result<(BattleFrame, Vec<command::Event>)> {
    let controllers = f
        .lifecycle
        .command_frame()
        .map(|frame| resonance_battle::ControlInput {
            target_step: command_input.step,
            ..resonance_battle::ControlInput::neutral(frame.actor)
        })
        .into_iter()
        .collect();
    let frame = f.lifecycle.step(
        &mut f.battle,
        lifecycle::Input {
            command: command_input,
            battle: BattleInput {
                controllers,
                ..Default::default()
            },
            ..Default::default()
        },
        &mut f.candidate,
        &mut Display,
    )?;
    Ok((frame, f.lifecycle.take_command_events()))
}

fn selected_tech_target(fixture: &PreparedFixture) -> Option<ActorId> {
    match fixture.lifecycle.command_frame()?.view {
        command::View::TechTarget { target } => target,
        _ => None,
    }
}

fn release_fire_ball(f: &mut PreparedFixture, initial: u16) -> Result<()> {
    enter_battle(&mut f.candidate, &mut f.battle)?;
    let actor = genis(f);
    let request = ActionRequest {
        actor,
        target: f.battle.target(actor).context("missing Fire Ball target")?,
        action: f
            .battle
            .prepared_technique(actor, technique(&f.candidate.session, 66)?)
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
        let total = f
            .battle
            .technique_uses(actor, technique(&f.candidate.session, 66)?)
            .unwrap();
        assert_eq!(
            f.candidate.party.members[2].technique_uses[&arte(&f.candidate.session, 66)?],
            initial
        );
        assert!(
            !f.candidate.party.members[2]
                .technique_uses
                .contains_key(&arte(&f.candidate.session, 204)?)
        );
        assert_eq!(
            f.candidate.party.members[2].technique_uses[&arte(&f.candidate.session, 67)?],
            432
        );
        assert!(!f.battle.is_diagnostic());
        chanted |= matches!(f.battle.activity(actor), Activity::Casting { .. });
        if total > initial {
            assert!(chanted);
            let facts = &f.battle.ledger().achievements[actor.index()];
            assert!(facts.acted && facts.used_arte);
            assert_eq!(facts.spell_elements, 1 << 2, "Fire Ball records fire");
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

#[test]
#[ignore = "requires cooked technique/profile assets; CPU only"]
fn tech_command_selector_owns_target_lifetime_and_live_confirmation() -> Result<()> {
    let mut fixture = prepared_fixture_with_party(&[1, 3], 2, &[(1, 1)], |party, data, _| {
        // The command channel also owns targeting for an automatic actor.
        party.settings.battle_controls = [2, 0, 0, 0];
        party.members[0].shortcuts[0] = Some(arte(data, 1)?);
        Ok(())
    })?;
    enter_battle(&mut fixture.candidate, &mut fixture.battle)?;
    let actor = fixture
        .candidate
        .setup
        .actors
        .iter()
        .find(|(_, character)| {
            *character
                == super::test_support::native_key::<CharacterEntry>(&fixture.candidate.session, 1)
                    .unwrap()
        })
        .map(|&(actor, _)| actor)
        .context("Tech fixture lost the Auto caster")?;
    command_visit(
        &mut fixture,
        command::Input {
            controller: ControllerPort::One,
            open: edge(),
            ..Default::default()
        },
    )?;
    assert!(matches!(
        fixture.lifecycle.command_frame().unwrap().view,
        command::View::Strip
    ));
    command_visit(
        &mut fixture,
        command::Input {
            controller: ControllerPort::One,
            confirm_a: edge(),
            ..Default::default()
        },
    )?;
    assert!(matches!(
        fixture.lifecycle.command_frame().unwrap().view,
        command::View::Tech(_)
    ));

    // Drive the real Candidate-backed page to its positive enemy-target exit.
    let mut target_frame = None;
    for visit in 0..100 {
        let (frame, _) = command_visit(
            &mut fixture,
            command::Input {
                controller: ControllerPort::One,
                shared_menu: (visit >= 20).then_some(MenuAction::Menu),
                ..Default::default()
            },
        )?;
        if frame.target_selector == Some(actor) {
            target_frame = Some(frame);
            break;
        }
    }
    assert!(
        target_frame.is_some(),
        "real Tech page did not enter target state"
    );
    let ordinary_target = fixture
        .battle
        .target(actor)
        .context("Tech caster has no ordinary target")?;
    let first_tech_target =
        selected_tech_target(&fixture).context("Tech page has no selected target")?;
    assert!(matches!(
        fixture.lifecycle.command_frame().unwrap().view,
        command::View::TechTarget { .. }
    ));

    // Neutral frames keep the command-owned selector alive and do not change
    // the ordinary controller target.
    let (neutral, neutral_events) = command_visit(
        &mut fixture,
        command::Input {
            controller: ControllerPort::One,
            ..Default::default()
        },
    )?;
    assert_eq!(neutral.target_selector, Some(actor));
    assert_eq!(fixture.battle.target(actor), Some(ordinary_target));
    assert!(!neutral_events.contains(&command::Event::Cue(
        symphonia_constants::BattleCue::TargetChanged.raw()
    )));

    // Direction and A share one command visit.  Direction is applied before
    // confirmation, including for an Auto owner whose BattleInput omits it.
    let (cycled, cycled_events) = command_visit(
        &mut fixture,
        command::Input {
            controller: ControllerPort::One,
            step: 1,
            ..Default::default()
        },
    )?;
    let cycled_target =
        selected_tech_target(&fixture).context("Tech page lost its cycled target")?;
    assert!(cycled.target_selector == Some(actor));
    assert_ne!(cycled_target, first_tech_target);
    assert!(cycled_events.contains(&command::Event::Cue(
        symphonia_constants::BattleCue::TargetChanged.raw()
    )));
    assert_eq!(fixture.battle.target(actor), Some(ordinary_target));

    let expected = fixture
        .battle
        .select_target_step(actor, Some(cycled_target), 1);
    let (second_cycle, _) = command_visit(
        &mut fixture,
        command::Input {
            controller: ControllerPort::One,
            step: 1,
            ..Default::default()
        },
    )?;
    assert_eq!(selected_tech_target(&fixture), expected);
    assert_eq!(second_cycle.targets[actor.index()], expected);
    assert_eq!(fixture.battle.target(actor), Some(ordinary_target));

    let (cancelled, events) = command_visit(
        &mut fixture,
        command::Input {
            controller: ControllerPort::One,
            cancel_b: edge(),
            ..Default::default()
        },
    )?;
    assert!(events.contains(&command::Event::Cue(3)));
    assert!(cancelled.target_selector.is_none());
    assert!(matches!(
        fixture.lifecycle.command_frame().unwrap().view,
        command::View::Strip
    ));
    assert_eq!(fixture.battle.target(actor), Some(ordinary_target));
    assert_eq!(selected_tech_target(&fixture), None);

    // Reopen the page and enter the target state again, then make the live TP
    // admission fail.  A failed A leaves the temporary selector open.
    command_visit(
        &mut fixture,
        command::Input {
            controller: ControllerPort::One,
            confirm_a: edge(),
            ..Default::default()
        },
    )?;
    for visit in 0..100 {
        let (frame, _) = command_visit(
            &mut fixture,
            command::Input {
                controller: ControllerPort::One,
                shared_menu: (visit >= 20).then_some(MenuAction::Menu),
                ..Default::default()
            },
        )?;
        if frame.target_selector == Some(actor) {
            break;
        }
    }
    fixture.battle.set_actor_vitals(actor, 100, 100, 0, 30)?;
    let (low_tp, denied_events) = command_visit(
        &mut fixture,
        command::Input {
            controller: ControllerPort::One,
            confirm_a: edge(),
            ..Default::default()
        },
    )?;
    assert_eq!(low_tp.target_selector, Some(actor));
    assert!(denied_events.contains(&command::Event::Cue(4)));
    assert!(!denied_events.contains(&command::Event::Cue(2)));
    assert_eq!(fixture.battle.pending_technique_target(actor), None);

    // Restore TP and confirm with a same-visit direction.  The successful
    // target confirmation closes to combat and records the caster's physical
    // controller as issuer.
    fixture.battle.set_actor_vitals(actor, 100, 100, 30, 30)?;
    let pre_confirm_target =
        selected_tech_target(&fixture).context("Tech page lost its pre-confirm target")?;
    let (closed, events) = command_visit(
        &mut fixture,
        command::Input {
            controller: ControllerPort::One,
            step: -1,
            confirm_a: edge(),
            ..Default::default()
        },
    )?;
    assert!(closed.target_selector.is_none());
    assert!(fixture.lifecycle.command_frame().is_none());
    assert!(events.contains(&command::Event::VoiceStreamsPaused(false)));
    assert_eq!(
        fixture.battle.pending_technique_issuer(actor),
        Some(ControllerPort::One)
    );
    let queued_target = fixture
        .battle
        .pending_technique_target(actor)
        .context("successful Tech confirmation did not retain a target")?;
    assert_ne!(queued_target, pre_confirm_target);
    assert_eq!(fixture.battle.target(actor), Some(ordinary_target));
    let action = fixture
        .battle
        .prepared_technique(actor, technique(&fixture.candidate.session, 1)?)
        .unwrap()
        .action;
    assert!(!fixture.battle.queue_technique(actor, action)?);
    assert_eq!(
        fixture.battle.pending_technique_target(actor),
        Some(queued_target)
    );
    Ok(())
}

#[test]
#[ignore = "requires current prepared battle assets; CPU only"]
fn learned_technique_appears_on_menu_entry_and_preserves_later_user_edits() -> Result<()> {
    use crate::menu::techniques::Edit;
    let mut f = prepared_fixture_with_party(&[8, 1], 2, &[], |_, _, _| Ok(()))?;
    enter_battle(&mut f.candidate, &mut f.battle)?;
    let learned = arte(&f.candidate.session, 201)?;
    let learned_core = technique(&f.candidate.session, 201)?;
    let learned_ui = f.candidate.menus.arte_ui_handle(&learned)?;
    let actor = f.candidate.setup.actors[0].0;
    let action = f.battle.record_technique_acquisition(actor, learned_core)?;
    f.battle.forget_technique(actor, action)?;
    f.candidate.begin_tech(&mut f.battle, 0, [false; 4])?;
    assert!(!f.candidate.party.members[7].techniques.contains(&learned));
    assert_eq!(
        f.candidate.party.members[7].shortcuts,
        std::array::from_fn(|_| None)
    );
    f.battle.record_technique_acquisition(actor, learned_core)?;
    f.candidate
        .world_update(&mut f.battle, BattleInput::default())?;
    assert_eq!(
        f.battle.technique_is_current(actor, learned_core),
        Some(true)
    );
    assert_eq!(f.battle.shortcuts(actor).unwrap()[0], Some(learned_core));
    assert!(!f.candidate.party.members[7].techniques.contains(&learned));

    let page = f.candidate.begin_tech(&mut f.battle, 0, [false; 4])?;
    let view = f
        .candidate
        .battle_tech_view(&page.state, &page.connected, &f.battle);
    // The page opens on the arte list, so the learned arte is checked as a
    // listed row and through the menu party's automatic first shortcut.
    assert!(view.technique_list().contains(&learned_ui));
    assert!(view.party.members[7].techniques.contains(&learned));
    assert_eq!(
        crate::menu::techniques::shortcut_selection(view.party, 7, 0).map(|s| s.technique),
        Some(learned.clone())
    );
    assert!(view.available(7, learned_ui));
    for edit in [
        Edit::Shortcut {
            member: 7,
            slot: 0,
            selected: None,
        },
        Edit::Enabled {
            member: 7,
            technique: learned.clone(),
            enabled: false,
        },
    ] {
        Candidate::apply_tech_edit(
            &f.candidate.setup,
            &f.candidate.session,
            &mut f.battle,
            &mut f.candidate.party,
            edit,
        )?;
    }
    f.candidate.begin_tech(&mut f.battle, 0, [false; 4])?;
    assert_eq!(f.battle.shortcuts(actor).unwrap()[0], None);
    assert_eq!(f.candidate.party.members[7].shortcuts[0], None);
    assert!(
        f.candidate.party.members[7]
            .disabled_techniques
            .contains(&learned)
    );
    let outcome = escape(&mut f.candidate, &mut f.battle)?;
    let completed = f.candidate.finish(&f.battle, &outcome)?;
    let saved: Party = serde_json::from_slice(&serde_json::to_vec(&completed.party)?)?;
    assert!(saved.members[7].techniques.contains(&learned));
    assert!(saved.members[7].disabled_techniques.contains(&learned));
    assert_eq!(saved.members[7].shortcuts[0], None);
    assert_eq!(saved.members[7].technique_uses[&learned], 0);
    let next = prepared_fixture_with_party(&[8, 1], 2, &[], |party, _, _| {
        *party = saved;
        Ok(())
    })?;
    let learned_core = technique(&next.candidate.session, 201)?;
    let actor = next.candidate.setup.actors[0].0;
    let action = next
        .battle
        .prepared_technique(actor, learned_core)
        .unwrap()
        .action;
    assert_eq!(
        next.battle.technique_is_current(actor, learned_core),
        Some(true)
    );
    assert_eq!(next.battle.shortcuts(actor), Some(&[None; 4]));
    assert!(!next.battle.technique_enabled(actor, action));
    assert_eq!(next.battle.technique_uses(actor, learned_core), Some(0));
    Ok(())
}

#[test]
#[ignore = "requires cooked technique/profile assets; CPU only"]
fn usage_projects_at_menu_and_finish_boundaries_across_two_battles() -> Result<()> {
    let mut saved = None;
    let mut fire_ball = None;
    for (battle_index, formation) in [[1, 3], [3, 1]].into_iter().enumerate() {
        let initial = 49 + battle_index as u16;
        let mut f = fixture(&formation, initial, saved.as_ref())?;
        fire_ball = Some(arte(&f.candidate.session, 66)?);
        let actor = genis(&f);
        assert_eq!(actor.index(), 1 - battle_index);
        release_fire_ball(&mut f, initial)?;
        let total = initial + 1;
        let ledger = f.battle.ledger().clone();
        for _ in 0..3 {
            f.candidate.begin_strategy(&f.battle)?;
            assert_eq!(
                f.candidate.party.members[2].technique_uses[&arte(&f.candidate.session, 66)?],
                total
            );
        }
        assert_eq!(f.battle.ledger(), &ledger);
        assert_eq!(
            f.field.members[2].technique_uses[&arte(&f.candidate.session, 66)?],
            initial
        );
        let forgotten = arte(&f.candidate.session, 67)?;
        let library = f
            .candidate
            .session
            .namespace
            .clone()
            .context("fixture namespace is missing")?;
        let outcome = escape(&mut f.candidate, &mut f.battle)?;
        let completed = f.candidate.finish(&f.battle, &outcome)?;
        assert_eq!(
            completed.party.members[2].technique_uses[fire_ball.as_ref().unwrap()],
            total
        );
        assert_eq!(completed.party.members[2].technique_uses[&forgotten], 432);
        if battle_index == 0 {
            let mut field = super::strategy_tests::field_call(f.field, library)?;
            let request = field
                .world
                .battle_request
                .take()
                .context("missing field caller")?;
            let duplicate = Completed {
                party: completed.party.clone(),
                gameplay_random: completed.gameplay_random,
                result: completed.result,
            };
            completed.commit(&mut field.world, &request)?;
            let bytes = serde_json::to_vec(field.world.party.as_ref().unwrap())?;
            assert!(duplicate.commit(&mut field.world, &request).is_err());
            assert_eq!(
                serde_json::to_vec(field.world.party.as_ref().unwrap())?,
                bytes
            );
            saved = Some(serde_json::from_slice(&bytes)?);
        } else {
            saved = Some(completed.party);
        }
    }
    assert_eq!(
        saved.unwrap().members[2].technique_uses[fire_ball.as_ref().unwrap()],
        51
    );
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
    assert_eq!(
        f.candidate.party.members[2].technique_uses[&arte(&f.candidate.session, 66)?],
        49
    );
    assert_eq!(
        f.candidate.party.members[0].technique_uses[&arte(&f.candidate.session, 1)?],
        17
    );
    assert_eq!(
        f.candidate.party.members[2].technique_uses[&arte(&f.candidate.session, 67)?],
        432
    );
    Ok(())
}
