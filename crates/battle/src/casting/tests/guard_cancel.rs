use super::*;

fn chanting(mode: Control, duration: u16) -> Battle {
    let mut battle = spell_charge::charged(mode, duration);
    battle.play(BEGIN).unwrap();
    battle
}

#[test]
fn guard_cancels_unfinished_casts_without_payment_or_release() {
    for mode in [Manual, SemiAuto] {
        for (wait_updates, expect_circle) in [(0, true), (1, false)] {
            let mut battle = chanting(mode, 20);
            for _ in 0..wait_updates {
                battle.idle().unwrap();
            }
            let tp = battle.actors[0].tp;
            assert!(cast_remaining(&battle) > 0);
            use crate::VoicePriority::{Action, Announcement};
            battle.request_voice(CASTER, Sound::Stream(7), Announcement);
            let frame = battle.play(Guard).unwrap();
            assert_cue!(
                frame.cues,
                Cue::StopVoice {
                    actor: CASTER,
                    max_priority: Action
                }
            );
            assert_cue!(
                frame.cues,
                Cue::Voice {
                    actor: CASTER,
                    priority: Announcement,
                    ..
                }
            );
            let actor = &frame.actors[CASTER];
            let facts = &battle.ledger.achievements[CASTER];
            observe!(
                frame.announced(CASTER, CastPhase::Chanting) => expect_circle,
                actor.activity => Recovering, actor.tp => tp, frame.release_count() => 0,
                battle.actors[CASTER].casting_state.interrupted => None,
                battle.technique_uses(CASTER, BASE_TECHNIQUE) => Some(49),
                facts.used_arte, !facts.attacked_or_hit, facts.released_elements => 0,
            );
        }
    }
}

#[test]
fn guard_uses_current_control_mode_and_the_casters_input_channel() -> Result<()> {
    let mut battle = chanting(Auto, 20);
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
        b.step(Guard.for_actor(issuer))?;
        Ok(b.activity(CASTER))
    })
}

commands! {
    global_pause_holds_guard_but_local_hit_stop_allows_cancellation(b = chanting(SemiAuto, 20)) {
        {
            let remaining = cast_remaining(b);
            let mut input = GuardTech.for_actor(CASTER);
            input.paused = true;
        } input => [cast_remaining(b) => remaining];
        { b.actors[CASTER].hit_stop = 3; } GuardTech => [b.activity(CASTER) => Recovering];
    }

    ready_delayed_cast_survives_guard_and_releases_once_when_unheld(b = chanting(Manual, 1)) {
        Hold(Tech.into(), 4) => [b.activity(CASTER) => Activity::Casting { held: true }];
        {
            let tp = b.actors[CASTER].tp;
            b.trace(repeat_n((GuardTech, (tp, 0)), 3), |_, frame| {
                (frame.actors[CASTER].tp, frame.release_count())
            })?;
            let cues = b.record([Wait(180)])?;
        } => [count_cues!(cues, Cue::Released { .. }) => 1, b.spell_account() => (tp - 7, 50)];
    }
}

#[test]
fn one_and_two_update_guard_taps_cancel_without_entering_guard() -> Result<()> {
    for mode in [Manual, SemiAuto] {
        for guard_updates in [1, 2, 3] {
            let mut battle = chanting(mode, 20);
            battle.idle()?;
            let tp = battle.actors[0].tp;
            let mut after_cancel = battle.random;
            // Ordinary control initializes once, after cancellation.
            after_cancel.next_u16();
            let second = if guard_updates >= 2 { Guard } else { Neutral };
            let rows = [
                (Guard, (Recovering, tp, false, battle.random)),
                (second, (Idle, tp, false, after_cancel)),
            ];
            battle.trace(rows, |b, f| {
                let actor = &f.actors[0];
                (actor.activity, actor.tp, actor.guard.active, b.random)
            })?;
            if guard_updates == 3 {
                battle.trace_actor(CASTER, [(Guard, (Guarding, tp, false))], |a| {
                    (a.activity, a.tp, a.guard.active)
                })?;
            }
            battle.trace_actor(CASTER, [(Attack(true), Approaching)], |a| a.activity)?;
            let frame = battle.idle()?;
            assert!(frame.started_actions(CASTER).next().is_some());
        }
    }
    Ok(())
}
