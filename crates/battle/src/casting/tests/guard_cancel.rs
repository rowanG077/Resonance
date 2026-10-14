use super::*;

use super::spell_charge::charged as controlled;

#[test]
fn guard_cancels_unfinished_casts_without_payment_or_release() {
    for mode in [Manual, SemiAuto] {
        for (wait_updates, expect_circle) in [(0, true), (1, false)] {
            let mut battle = controlled(mode, 20);
            battle.play(BEGIN).unwrap();
            step_idle(&mut battle, wait_updates).unwrap();
            let tp = battle.actors[0].tp;
            assert!(cast_remaining(&battle) > 0);
            battle.request_voice(CASTER, Sound::Stream(7), crate::VoicePriority::Announcement);
            let frame = battle.step(held(CASTER, true, false)).unwrap();
            assert!(frame.cues.contains(&Cue::StopVoice {
                actor: CASTER,
                max_priority: crate::VoicePriority::Action
            }));
            assert_cue!(
                frame.cues,
                Cue::Voice {
                    actor: CASTER,
                    priority: crate::VoicePriority::Announcement,
                    ..
                }
            );
            assert_eq!(frame.announced(CASTER, CastPhase::Chanting), expect_circle);
            assert_eq!(frame.actors[0].activity, Recovering);
            assert_eq!(frame.actors[0].tp, tp);
            assert_eq!(battle.actors[0].casting_state.interrupted, None);
            let facts = &battle.ledger.achievements[0];
            assert!(facts.used_arte && !facts.attacked_or_hit);
            assert_eq!(facts.released_elements, 0);
            assert_eq!(battle.technique_uses(CASTER, BASE_TECHNIQUE), Some(49));
            assert_eq!(frame.release_count(), 0);
        }
    }
}

#[test]
fn guard_uses_current_control_mode_and_the_casters_input_channel() -> Result<()> {
    let mut battle = controlled(Auto, 20);
    battle.play(BEGIN)?;
    let casting = Activity::Casting { held: false };
    let cases = [
        ((Auto, CASTER), casting),
        ((SemiAuto, ActorId(2)), casting),
        ((SemiAuto, CASTER), Recovering),
    ];
    battle.check_steps(cases, |b, &(mode, issuer)| {
        if b.actors[0].control != mode {
            b.set_control_mode(CASTER, mode)?;
        }
        b.step(held(issuer, true, false))?;
        Ok(b.activity(CASTER))
    })
}

#[test]
fn global_pause_holds_guard_but_local_hit_stop_allows_cancellation() {
    let mut battle = controlled(SemiAuto, 20);
    battle.play(BEGIN).unwrap();
    let remaining = cast_remaining(&battle);
    let mut input = held(CASTER, true, true);
    input.paused = true;
    battle.step(input).unwrap();
    assert_eq!(cast_remaining(&battle), remaining);
    battle.actors[0].hit_stop = 3;
    battle.step(held(CASTER, true, true)).unwrap();
    assert_eq!(battle.activity(CASTER), Recovering);
}

#[test]
fn ready_delayed_cast_survives_guard_and_releases_once_when_unheld() -> Result<()> {
    let mut battle = controlled(Manual, 1);
    battle.play(BEGIN)?;
    battle.play(Hold(held(CASTER, false, true), 4))?;
    assert_eq!(battle.activity(CASTER), Activity::Casting { held: true });
    let tp = battle.actors[0].tp;
    let guarded = Input(held(CASTER, true, true));
    battle.trace(repeat_n((guarded, (tp, 0)), 3), |_, f| {
        (f.actors[0].tp, f.release_count())
    })?;
    let mut releases = 0;
    for _ in 0..180 {
        releases += battle.idle()?.release_count();
    }
    assert_eq!(releases, 1);
    assert_cast_use(&battle, tp - 7, 50);
    Ok(())
}

#[test]
fn one_and_two_update_guard_taps_cancel_without_entering_guard() -> Result<()> {
    for mode in [Manual, SemiAuto] {
        for guard_updates in [1, 2, 3] {
            let mut battle = controlled(mode, 20);
            battle.play(BEGIN)?;
            battle.idle()?;
            let tp = battle.actors[0].tp;
            let mut after_cancel = battle.random;
            // Ordinary control initializes once, after cancellation.
            after_cancel.next_u16();
            let guard = || Input(held(CASTER, true, false));
            let second = Input(held(CASTER, guard_updates >= 2, false));
            let rows = [
                (guard(), (Recovering, tp, false, battle.random)),
                (second, (Idle, tp, false, after_cancel)),
            ];
            battle.trace(rows, |b, f| {
                let actor = &f.actors[0];
                (actor.activity, actor.tp, actor.guard.active, b.random)
            })?;
            if guard_updates == 3 {
                battle.trace_actor(CASTER, [(guard(), (Guarding, tp, false))], |a| {
                    (a.activity, a.tp, a.guard.active)
                })?;
            }
            let mut input = ControlInput::neutral(CASTER);
            input.attack.pressed = true;
            input.attack.held = true;
            battle.trace_actor(CASTER, [(Input(input.into()), Approaching)], |a| a.activity)?;
            let frame = battle.idle()?;
            assert!(frame.started_actions(CASTER).next().is_some());
        }
    }
    Ok(())
}
