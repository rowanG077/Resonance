use super::*;
use crate::battle::results::{
    Results,
    item_tests::{PreparedFixture, native_battle, native_fixture},
};
use resonance_battle::{ActorAvailability, PreparedBattle, Side};

// Prepare terminal combat state; the lifecycle owns recognition and every result transition.
fn fixture(defeated: Option<Side>) -> Result<PreparedFixture> {
    fixture_with_performance(defeated, true)
}

fn fixture_with_performance(defeated: Option<Side>, perform: bool) -> Result<PreparedFixture> {
    native_fixture(
        &[1],
        |party, _, _| {
            party.members[0].base_stats[1] = 40;
            party.members[0].tp = 9;
            Ok(())
        },
        |mut actors, setup| {
            for actor in &mut actors {
                if Some(actor.side) == defeated {
                    actor.hp = 0;
                    actor.availability = ActorAvailability::Dead;
                }
            }
            setup.style.play_music = true;
            setup.style.celebrate = true;
            setup.style.victory_performance = perform;
            setup.victory_voices.insert(
                setup.actors[0].1.clone(),
                vec![[Some(resonance_battle::Sound::Stream(29)); 2]; 5],
            );
            setup.enemies[0].reward.gald = 50;
            native_battle(actors)
        },
    )
}

#[derive(Default)]
struct Display {
    paused: bool,
    requests: Vec<Request>,
    fail_present: bool,
    pages_remaining: u8,
}

#[test]
fn battle_entry_cover_fades_on_live_updates_or_yields_to_shatter() -> Result<()> {
    for color in [[0; 3], [255; 3]] {
        check_entry_fade(color)?;
    }
    let mut f = fixture(None)?;
    f.lifecycle = f.lifecycle.without_entry_fade();
    let mut frame = f.battle.snapshot();
    f.lifecycle.apply_view(&mut frame)?;
    assert!(
        frame.event_fade.is_none(),
        "shatter must reveal the opening pose"
    );
    let frame = f.lifecycle.step(
        &mut f.battle,
        Input::default(),
        &mut f.candidate,
        &mut Display::default(),
    )?;
    assert!(
        frame.event_fade.is_none(),
        "entry cover must not return after shattering"
    );
    Ok(())
}

fn check_entry_fade(color: [u8; 3]) -> Result<()> {
    let mut f = fixture(None)?;
    if color != [0; 3] {
        f.lifecycle = f.lifecycle.with_entry_color(color);
    }
    assert!(!f.lifecycle.has_events());
    let mut frame = f.battle.snapshot();
    f.lifecycle.apply_view(&mut frame)?;
    let fade = frame.event_fade.as_ref().unwrap();
    assert_eq!((fade.color, fade.alpha), (color, 255));
    let mut display = Display::default();
    for (paused, alpha) in [(true, 255), (false, 239), (true, 239), (false, 223)] {
        let frame = f.lifecycle.step(
            &mut f.battle,
            Input {
                battle: BattleInput {
                    paused,
                    ..Default::default()
                },
                ..Default::default()
            },
            &mut f.candidate,
            &mut display,
        )?;
        let fade = frame.event_fade.unwrap();
        assert_eq!((fade.color, fade.alpha), (color, alpha));
    }
    for _ in 0..14 {
        frame = f.lifecycle.step(
            &mut f.battle,
            Input::default(),
            &mut f.candidate,
            &mut display,
        )?;
    }
    assert!(frame.event_fade.is_none());
    Ok(())
}

#[test]
fn enemy_retreat_returns_after_departure_without_rewards_or_escape_history() -> Result<()> {
    use resonance_battle::{
        ActionDefinition, ActionExecution, ActionKey, ActorSetup, EnemyBehavior, EnemyChoice,
        EnemyDecisionDefinition, PreparedAttack, TargetPolicy,
    };
    let mut fixture = native_fixture(
        &[1],
        |_, _, _| Ok(()),
        |mut actors, setup| {
            setup.enemies[0].reward.gald = 50;
            setup.enemies[0].reward.experience = 100;
            let enemy = actors.last_mut().unwrap();
            enemy.hp = 1;
            enemy.equipment.max_hp = 2;
            let decision = EnemyDecisionDefinition {
                enemy_id: resonance_battle::EnemyId(0),
                engagement: resonance_content::battle_action::Engagement {
                    nearby: 300.,
                    small_party_limit: 2,
                    normal_capacity: 3,
                    unrestricted_difficulty: 2,
                    unrestricted_capacity: 8,
                    back_row_roll: 100.try_into().unwrap(),
                },
                disabled_choices: Vec::new(),
                strategy: TargetPolicy::Nearest,
                difficulty: resonance_battle::Difficulty::Normal,
                choices: vec![EnemyChoice {
                    action: ActionKey(0),
                    physical_arte: false,
                    weight: 0,
                    chain_group: 0,
                    followup_chance: 0,
                    requirements: Default::default(),
                    target_policy: None,
                    target_allies: false,
                    return_to_formation: false,
                    returning: None,
                    return_speed: None,
                    guard_chance: 0,
                    range: [0, 1],
                    tp: 0,
                    approach_minimum: 0.,
                    approach_range: 1.,
                    approach: None,
                }],
                back_row: vec![],
                walk_speed: 1.,
                walk_override: None,
                cast_override: None,
                behavior: Some(EnemyBehavior::Retreat {
                    hp_percent: 50,
                    after_ticks: 3600,
                }),
                walk_motion: None,
                run_motion: None,
                turn_ticks: 1,
            };
            PreparedBattle::new(
                actors
                    .into_iter()
                    .map(|actor| {
                        let setup = ActorSetup {
                            enemy_decision: (actor.side == Side::Enemy).then(|| decision.clone()),
                            ..Default::default()
                        };
                        (actor, setup)
                    })
                    .collect(),
                vec![ActionDefinition {
                    normal: None,
                    tp_cost: 0,
                    execution: ActionExecution::Attack(PreparedAttack::new(0)),
                }]
                .into(),
                1,
            )?
            .finish()
        },
    )?;
    let mut display = Display::default();
    let mut outcome = None;
    for visit in 0..=66 {
        let frame = fixture.lifecycle.step(
            &mut fixture.battle,
            Input::default(),
            &mut fixture.candidate,
            &mut display,
        )?;
        assert_eq!(frame.outcome.is_some(), visit == 66);
        let transition = fixture.battle.transition().unwrap();
        assert_eq!(transition.color, [0; 3]);
        assert_eq!(transition.alpha, (visit * 4).min(255) as u8);
        assert_eq!(
            transition.wipe.as_ref().unwrap().progress,
            visit.min(65) * 16,
        );
        if frame.outcome.is_some() {
            outcome = frame.outcome;
        }
    }
    let outcome = outcome.expect("health retreat must complete");
    assert_eq!(outcome.result, BattleResult::Escaped);
    assert_eq!(fixture.battle.ledger().elapsed_ticks, 66);
    assert_eq!(fixture.battle.ledger().combat_ticks, 0);
    assert!(fixture.battle.ledger().ordinary_escape.is_none());
    assert!(fixture.candidate.pending_results().is_none());
    assert!(display.requests.is_empty());
    let completed = fixture.candidate.finish(&fixture.battle, &outcome)?;
    assert_eq!(
        completed.party.battles.escaped,
        fixture.field.battles.escaped
    );
    assert_eq!(
        completed.party.battles.ordinary_escape_used,
        fixture.field.battles.ordinary_escape_used
    );
    assert_eq!(completed.party.items, fixture.field.items);
    assert_eq!(completed.party.gald, fixture.field.gald);
    let vitals = |party: &resonance_events::party::Party| {
        party
            .members
            .iter()
            .map(|member| (member.hp, member.tp, member.experience))
            .collect::<Vec<_>>()
    };
    assert_eq!(vitals(&completed.party), vitals(&fixture.field));
    Ok(())
}

impl Presentation for Display {
    fn present(&mut self, frame: &BattleFrame) -> Result<()> {
        self.paused = frame.clock.paused();
        ensure!(!self.fail_present, "injected presentation failure");
        Ok(())
    }
    fn results_on_last_page(&self) -> bool {
        self.pages_remaining == 0
    }
    fn request(&mut self, request: Request, _: Option<&Results>, _: &Battle) -> Result<()> {
        if request == Request::NextResultPage {
            self.pages_remaining -= 1;
        }
        self.requests.push(request);
        Ok(())
    }
}

#[test]
fn menus_hold_feedback_and_presentation_failure_invalidates_the_encounter() -> Result<()> {
    let mut fixture = fixture(None)?;
    let mut display = Display::default();
    let before = fixture.battle.snapshot();
    let ledger = fixture.battle.ledger().clone();
    let frame = fixture.lifecycle.step(
        &mut fixture.battle,
        Input {
            battle: BattleInput {
                paused: true,
                ..Default::default()
            },
            ..Default::default()
        },
        &mut fixture.candidate,
        &mut display,
    )?;
    assert_eq!(frame.actors, before.actors);
    assert_eq!(fixture.battle.ledger(), &ledger);
    assert!(display.paused);
    assert!(display.requests.is_empty());

    display.fail_present = true;
    assert!(
        fixture
            .lifecycle
            .step(
                &mut fixture.battle,
                Input::default(),
                &mut fixture.candidate,
                &mut display
            )
            .is_err()
    );
    assert_eq!(fixture.battle.phase(), BattlePhase::Finished);
    assert!(fixture.lifecycle.command_frame().is_none());
    assert!(fixture.lifecycle.take_command_events().is_empty());
    assert!(fixture.battle.finish_result().is_err());
    assert!(
        fixture
            .lifecycle
            .step(
                &mut fixture.battle,
                Input::default(),
                &mut fixture.candidate,
                &mut display
            )
            .is_err()
    );
    Ok(())
}

#[test]
fn defeat_plays_music_once_and_finishes_without_constructing_rewards() -> Result<()> {
    let mut fixture = fixture(Some(Side::Party))?;
    let mut display = Display::default();
    let requests = [
        Request::DefeatNotice,
        Request::StopMusic { fade_ms: 1_500 },
        Request::PlayMusic {
            track: DEFEAT_MUSIC,
            fade_ms: 100,
        },
    ];
    let mut outcome = None;
    for visit in 0..=222 {
        let frame = fixture.lifecycle.step(
            &mut fixture.battle,
            Input {
                confirm: true,
                ..Default::default()
            },
            &mut fixture.candidate,
            &mut display,
        )?;
        let expected = if visit < 91 {
            &requests[..2]
        } else {
            &requests
        };
        assert_eq!(display.requests, expected, "defeat update {visit}");
        assert_eq!(fixture.battle.transition().is_some(), visit >= 92);
        assert_eq!(frame.outcome.is_some(), visit == 222);
        if let Some(transition) = fixture.battle.transition() {
            assert_eq!(transition.alpha, ((visit - 92) * 2).min(255) as u8);
            assert!(transition.wipe.is_some());
        }
        if frame.outcome.is_some() {
            outcome = frame.outcome;
            break;
        }
    }
    let outcome = outcome.expect("defeat must complete through the lifecycle");
    assert_eq!(outcome.result, BattleResult::Defeat);
    assert!(fixture.candidate.pending_results().is_none());
    let completed = fixture.candidate.finish(&fixture.battle, &outcome)?;
    assert_eq!(completed.party.gald, 0);
    assert_eq!(completed.party.members[0].hp, 0);
    Ok(())
}

#[test]
fn victory_fades_and_confirmation_keep_the_result_opening_readable() -> Result<()> {
    check_victory(true)?;
    check_victory(false)
}

fn check_victory(perform: bool) -> Result<()> {
    let mut fixture = fixture_with_performance(Some(Side::Enemy), perform)?;
    let mut solo_voice = resonance_battle::ActorSet::default();
    solo_voice.insert(fixture.battle.actor_ids().next().unwrap());
    let mut display = Display {
        pages_remaining: 2,
        ..Default::default()
    };
    // Holding confirm must not skip the combat wash or the opening result performance.
    for visit in 0..=233 {
        let frame = fixture.lifecycle.step(
            &mut fixture.battle,
            Input {
                battle: BattleInput {
                    voice_busy: Some(solo_voice),
                    ..Default::default()
                },
                confirm: true,
                ..Default::default()
            },
            &mut fixture.candidate,
            &mut display,
        )?;
        assert_eq!(frame.outcome.is_some(), visit == 233);
        assert_eq!(fixture.candidate.pending_results().is_some(), visit >= 45);
        assert_eq!(
            frame.cues.iter().any(|cue| matches!(
                cue,
                resonance_battle::Cue::Voice {
                    timing: resonance_battle::VoiceTiming::Victory,
                    ..
                }
            )),
            perform && visit == 86,
            "victory voice at visit {visit}",
        );
        assert_eq!(
            frame.cues.contains(&resonance_battle::Cue::CombatRetired),
            visit == 44,
        );
        if let Some(alpha) = match visit {
            0 => Some(0),
            1 => Some(6),
            42 => Some(252),
            43..=56 => Some(255),
            57 => Some(250),
            107..=166 => Some(0),
            168 => Some(4),
            199 => Some(128),
            231..=233 => Some(255),
            _ => None,
        } {
            assert_eq!(
                fixture.battle.transition().unwrap().alpha,
                alpha,
                "visit {visit}"
            );
        }
        if visit == 199 {
            let wipe = fixture.battle.transition().unwrap().wipe.as_ref().unwrap();
            assert_eq!(wipe.progress, 512);
            assert!(wipe.offsets.iter().all(|&offset| offset < 640));
            assert!(wipe.offsets.windows(2).any(|rows| rows[0] != rows[1]));
        }
        if let Some(pending) = fixture.candidate.pending_results() {
            assert_eq!(pending.party.gald, 50);
            assert_eq!(pending.party.members[0].tp, 19);
            assert_eq!(fixture.battle.actors()[0].tp, 19);
            assert!(
                pending.results.notices.contains(
                    &crate::battle::results::ResultNotice::TpRecovery {
                        character: fixture.candidate.persistent_party().members[0]
                            .character
                            .clone(),
                        amount: 10
                    }
                )
            );
            assert_eq!(pending.accepted, visit >= 167);
        }
        if let Some(outcome) = frame.outcome {
            assert!(fixture.candidate.pending_results().unwrap().accepted);
            for (request, count) in [
                (Request::VictoryBanner, 1),
                (Request::SynchronizeResults, 1),
                (Request::NextResultPage, 2),
            ] {
                assert_eq!(
                    display
                        .requests
                        .iter()
                        .filter(|&&event| event == request)
                        .count(),
                    count
                );
            }
            assert!(
                fixture
                    .lifecycle
                    .step(
                        &mut fixture.battle,
                        Input::default(),
                        &mut fixture.candidate,
                        &mut display
                    )
                    .is_err()
            );
            let completed = fixture.candidate.finish(&fixture.battle, &outcome)?;
            assert_eq!(completed.result, BattleResult::Victory);
            assert_eq!(completed.party.gald, 50);
            assert_eq!(completed.party.members[0].tp, 19);
            return Ok(());
        }
    }
    anyhow::bail!("result pages or confirmation stalled")
}

#[test]
fn escape_notices_and_fades_finish_at_their_own_pace() -> Result<()> {
    for (forced, fade_visit, step, finish_visit) in [(false, 91, 8, 125), (true, 16, 4, 82)] {
        let mut fixture = fixture(None)?;
        fixture.battle.recognize_escape(forced)?;
        let mut display = Display::default();
        for visit in 0..=finish_visit {
            let frame = fixture.lifecycle.step(
                &mut fixture.battle,
                Input {
                    confirm: true,
                    ..Default::default()
                },
                &mut fixture.candidate,
                &mut display,
            )?;
            assert_eq!(frame.outcome.is_some(), visit == finish_visit);
            assert!(fixture.candidate.pending_results().is_none());
            if visit < fade_visit {
                assert!(fixture.battle.transition().is_none());
            } else if visit < finish_visit {
                assert_eq!(
                    fixture.battle.transition().unwrap().alpha,
                    ((visit - fade_visit) * step).min(255) as u8
                );
            }
        }
        assert_eq!(
            display.requests,
            if forced {
                vec![]
            } else {
                vec![Request::EscapeNotice]
            }
        );
    }
    Ok(())
}

#[test]
fn battle_events_pause_combat_and_release_the_boss_hold_on_its_own_timer() -> Result<()> {
    use crate::battle::event::{Plan, Prepared};
    use std::sync::Arc;
    let prepared = |delay: u16| -> Result<Prepared> {
        let words: [u16; 12] = [
            4, 0, 0, 0, 0, 0x3000, 0x4000, delay, 0x3000, 0x4000, 0x2064, 0x20ff,
        ];
        let bytes: Vec<_> = words.into_iter().flat_map(u16::to_be_bytes).collect();
        Ok(Prepared::new(
            Arc::new(symphonia_script::Program::decode(&bytes)?),
            Arc::new(resonance_events::ResourceLibrary::default()),
        ))
    };
    let mut f = fixture(None)?;
    let boss = f
        .battle
        .actor_ids()
        .find(|id| f.battle.actors()[id.index()].side == Side::Enemy)
        .unwrap();
    // A mod can release the boss before the rescue script interrupts the fight.
    let rescue_ticks = 48;
    let hold = resonance_content::battle_action::EventHpHold {
        hold_ticks: 40,
        hp_floor_percent: 60,
        attack_reduction_percent: 25,
    };
    f.lifecycle = Lifecycle::new(None).with_events(
        Plan::vidarr(prepared(20)?, prepared(4)?, rescue_ticks),
        f.field.clone(),
        (boss, hold),
        &f.battle,
    )?;
    f.battle.set_actor_vitals(boss, 20, 101, 0, 0)?;
    let mut display = Display::default();
    let mut initial = f.battle.snapshot();
    f.lifecycle.apply_view(&mut initial)?;
    assert_eq!(initial.event_fade.as_ref().unwrap().color, [0; 3]);
    assert_eq!(initial.event_fade.as_ref().unwrap().alpha, 255);
    for tick in 0..20 {
        let frame = f.lifecycle.step(
            &mut f.battle,
            Input::default(),
            &mut f.candidate,
            &mut display,
        )?;
        assert_eq!(f.lifecycle.event().is_some(), tick < 19);
        if tick == 0 {
            assert_eq!(frame.camera.unwrap().focus, [0., 0., -500.]);
        }
        assert_eq!(
            frame.event_fade.as_ref().map_or(0, |fade| fade.alpha),
            255_u16.saturating_sub((tick + 1) * 16) as u8
        );
        assert_eq!(frame.event_dissolve, if tick == 19 { 255 } else { 0 });
        assert_eq!(f.battle.ledger().combat_ticks, 0);
        assert_eq!(f.battle.actors()[boss.index()].hp, 60);
    }
    for tick in 1..=rescue_ticks {
        if tick == hold.hold_ticks + 1 {
            f.battle.set_actor_vitals(boss, 20, 101, 0, 0)?;
        }
        let frame = f.lifecycle.step(
            &mut f.battle,
            Input::default(),
            &mut f.candidate,
            &mut display,
        )?;
        if tick <= 32 {
            assert_eq!(frame.event_dissolve, 255_u32.saturating_sub(tick * 8) as u8);
        }
        if tick > hold.hold_ticks {
            assert_eq!(f.battle.actors()[boss.index()].hp, 20);
        }
    }
    assert!(f.lifecycle.event().is_none());
    assert_eq!(
        (
            f.battle.ledger().combat_ticks,
            f.battle.ledger().elapsed_ticks
        ),
        (rescue_ticks, rescue_ticks)
    );
    let frame = f.lifecycle.step(
        &mut f.battle,
        Input::default(),
        &mut f.candidate,
        &mut display,
    )?;
    assert!(!frame.cues.contains(&resonance_battle::Cue::ClearEffects));
    assert_eq!(
        (
            f.battle.ledger().combat_ticks,
            f.battle.ledger().elapsed_ticks
        ),
        (rescue_ticks, rescue_ticks + 1)
    );
    assert_eq!(f.battle.actors()[boss.index()].hp, 20);
    for tick in 0..6 {
        let frame = f.lifecycle.step(
            &mut f.battle,
            Input::default(),
            &mut f.candidate,
            &mut display,
        )?;
        assert_eq!(
            frame
                .cues
                .iter()
                .filter(|cue| matches!(cue, resonance_battle::Cue::ClearEffects))
                .count(),
            usize::from(tick == 1),
            "only rescue entry disposes pre-event effects"
        );
        assert_eq!(f.lifecycle.event().is_some(), (1..=4).contains(&tick));
        assert_eq!(frame.event_dissolve, [0, 0, 255, 247, 239, 255][tick]);
        assert_eq!(
            (
                f.battle.ledger().combat_ticks,
                f.battle.ledger().elapsed_ticks
            ),
            (rescue_ticks, rescue_ticks + 2)
        );
    }
    let frame = f.lifecycle.step(
        &mut f.battle,
        Input::default(),
        &mut f.candidate,
        &mut display,
    )?;
    assert_eq!(frame.event_dissolve, 247);
    assert!(f.lifecycle.event().is_none());
    let frame = f.lifecycle.step(
        &mut f.battle,
        Input {
            battle: resonance_battle::BattleInput {
                paused: true,
                ..Default::default()
            },
            ..Default::default()
        },
        &mut f.candidate,
        &mut display,
    )?;
    assert_eq!(frame.event_dissolve, 247);
    assert_eq!(
        (
            f.battle.ledger().combat_ticks,
            f.battle.ledger().elapsed_ticks
        ),
        (rescue_ticks + 1, rescue_ticks + 3)
    );
    Ok(())
}

#[test]
fn speculative_lifecycle_matches_real_visits_without_publishing_state() -> Result<()> {
    for defeated in [None, Some(Side::Party), Some(Side::Enemy)] {
        let mut live = fixture(defeated)?;
        assert!(
            live.lifecycle.prediction_available(),
            "{defeated:?}: the fixture must exercise prediction"
        );
        let mut display = Display::default();
        for tick in 0..180 {
            if !live.lifecycle.prediction_available() {
                break;
            }
            let before = live.battle.snapshot();
            let party = serde_json::to_value(live.candidate.persistent_party())?;
            let random = live.battle.random_state();
            let mut fork = resonance_events::OperationFork::default();
            let mut lifecycle = live.lifecycle.fork_for_prediction(&mut fork);
            let mut battle = live.battle.clone();
            let mut candidate = live.candidate.clone();
            let input = || Input {
                battle: BattleInput {
                    paused: tick % 7 == 0,
                    ..Default::default()
                },
                ..Default::default()
            };
            let predicted = lifecycle.step(
                &mut battle,
                input(),
                &mut candidate,
                &mut Display::default(),
            )?;
            assert_eq!(live.battle.snapshot(), before);
            assert_eq!(live.battle.random_state(), random);
            assert_eq!(
                serde_json::to_value(live.candidate.persistent_party())?,
                party
            );
            assert!(fork.sources_unchanged());
            let committed = live.lifecycle.step(
                &mut live.battle,
                input(),
                &mut live.candidate,
                &mut display,
            )?;
            assert_eq!(predicted, committed);
            assert_eq!(battle.ledger(), live.battle.ledger());
            assert_eq!(
                serde_json::to_value(candidate.persistent_party())?,
                serde_json::to_value(live.candidate.persistent_party())?
            );
        }
    }
    Ok(())
}
