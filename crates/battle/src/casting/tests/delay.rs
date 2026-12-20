use super::*;

pub(super) fn controlled(control: Control, duration: u16) -> Battle {
    controlled_prepared(control, duration, CASTER_TP)
        .finish()
        .unwrap()
}

pub(super) fn controlled_prepared(control: Control, duration: u16, tp: u16) -> PreparedBattle {
    let mut issuer = tests::actor(Side::Party).controlled(Manual);
    issuer.control_slot = crate::ControllerPort::Four;
    issuer.movement.direction = issuer.facing_direction;
    let mut prepared = cast_party(control, duration, tp, [issuer]);
    prepared.actors[0].move_and_face([0., 0., 1.]);
    prepared.spell_variant(ALTERNATE, 65, 7);
    let normals = tests::normal_controls(
        &mut prepared.resources.actions,
        tests::attack(20),
        [0., 100.],
    );
    let controls = Arc::new(crate::ControlDefinition {
        normals,
        walk_speed: 1.,
        run_speed: 2.,
        turn_ticks: 1,
        motions: None,
    });
    for index in [0, 2] {
        prepared.resources.actor_setup[index].control = Some(controls.clone());
    }
    prepared
}

commands! {
    held_cast_charges_to_a_cap_ignores_guard_and_releases_only_once(
        b[CASTER] = spell_charge::charged(Manual, 2)
    ) {
        {
            b.play(BEGIN)?;
            let pulses = [33, 65, 97, 129, 161, 193, 225, 257, 289, 321, 353];
            let rows = (1..=360).map(|tick| {
                let input = if (5..=7).contains(&tick) { GuardTech } else { Tech };
                (input, ((CASTER_TP, 49), false, 0, pulses.contains(&tick)))
            });
            b.trace(rows, |b, f| {
                (b.spell_account(), f.actors[CASTER].cast_releasing, f.release_count(), f.has_phase(CastPhase::Charged))
            })?;
        } [caster] => [
            b.activity(CASTER) => Activity::Casting { held: true },
            caster.casting_state.power_percent => 150,
        ];
        Tick -> release[caster] => [
            b.spell_account() => (PAID_TP, 50), release.release_count() => 1,
            caster.activity => Recovering,
        ];
        { b.expect_no_release(179)?; } => [b.spell_account() => (PAID_TP, 50)];
    }

    auto_command_uses_issuing_slot_and_clears_only_at_admitted_release(
        b = controlled(Auto, 2)
    ) {
        { let queued = b.queue_technique_target_from(CASTER, CAST, TARGET, ActorId(2))?; } => [
            queued, b.pending_technique_issuer(CASTER) => Some(crate::ControllerPort::Four),
        ];
        {
            b.play(BEGIN)?;
            let tp = b.actors[CASTER].tp;
            // The input snapshot includes the issuer even though they act after the caster.
            let delay = Delay.for_actor(ActorId(2));
            b.trace(repeat_n((delay, (tp, Some(CAST))), 5), |b, _| {
                (b.actors[CASTER].tp, b.pending_technique(CASTER))
            })?;
        } => [b.activity(CASTER) => Activity::Casting { held: true }];
        {
            let frame = b.play(Delay)?;
            assert_eq!(frame.actors[CASTER].tp, tp - 7, "recipient's button cannot hold issuer3");
        } => [b.pending_technique(CASTER) => None, b.pending_technique_issuer(CASTER) => None];
    }
}

commands! {
    guard_cancels_an_unfinished_chant_before_returning_to_normal_control(
        b[CASTER] = spell_charge::charged(mode, 20);
        (mode, immediate, held) in [Manual, SemiAuto].into_iter().flat_map(|mode| [
            (mode, true, 1), (mode, false, 1), (mode, false, 2), (mode, false, 3)
        ])
    ) {
        {
            b.play(BEGIN)?;
            if !immediate { b.idle()?; }
        } => [cast_remaining(b) > 0];
        {
            use crate::VoicePriority::{Action, Announcement};
            b.request_voice(CASTER, Sound::Stream(7), Announcement);
            let mut random = b.random;
            let f = b.play(Guard)?;
            let a = &f.actors[CASTER];
            let facts = &b.ledger.achievements[CASTER];
            assert_cue!(f.cues, Cue::StopVoice { actor: CASTER, max_priority: Action });
            assert_cue!(f.cues, Cue::Voice { actor: CASTER, priority: Announcement, .. });
        } [live] => [
            f.announced(CASTER, CastPhase::Chanting) => immediate,
            a.activity => Recovering, !a.guard.active, f.release_count() => 0,
            b.spell_account() => (CASTER_TP, 49), live.casting_state.interrupted => None,
            facts.used_arte, !facts.attacked_or_hit, facts.released_elements => 0,
            b.random => random,
        ];
        {
            // Ordinary control initializes once, after cancellation.
            random.next_u16();
            let next = if held >= 2 { Guard } else { Neutral };
        } next -> _idle[a] => [
            (a.activity, a.tp, a.guard.active) => (Idle, CASTER_TP, false), b.random => random,
        ];
        {
            if held == 3 {
                b.trace_actor(CASTER, [(Guard, (Guarding, CASTER_TP, false))], |a| {
                    (a.activity, a.tp, a.guard.active)
                })?;
            }
        } Attack(true) -> _attack[a] => [a.activity => Approaching];
        Tick -> start => [start.started_actions(CASTER).next().is_some()];
    }

    guard_cancel_requires_the_current_players_channel_and_a_running_clock(
        b[CASTER] = spell_charge::charged(Auto, 20)
    ) {
        { let casting = Activity::Casting { held: false }; }
        BEGIN, Guard -> _auto[a] => [a.activity => casting];
        {
            b.set_control_mode(CASTER, SemiAuto)?;
            let other = Guard.for_actor(ActorId(2));
        } other -> _other[a] => [a.activity => casting];
        {
            let remaining = cast_remaining(b);
            let mut menu = GuardTech.for_actor(CASTER);
            menu.paused = true;
        } menu => [cast_remaining(b) => remaining];
        { b.actors[CASTER].hit_stop = 3; }
        GuardTech -> _hit[a] => [a.activity => Recovering];
    }
}
