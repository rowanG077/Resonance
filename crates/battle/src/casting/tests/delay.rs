use super::*;

pub(super) fn controlled(control: Control, duration: u16) -> Battle {
    controlled_prepared(control, duration, CASTER_TP)
        .finish()
        .unwrap()
}

pub(super) fn controlled_prepared(control: Control, duration: u16, tp: u16) -> PreparedBattle {
    let mut issuer = tests::actor(Side::Party);
    issuer.control = Manual;
    issuer.control_slot = crate::ControllerPort::Four;
    issuer.movement.direction = issuer.facing_direction;
    let mut prepared = cast_party(control, duration, tp, [issuer]);
    prepared.actors[0].movement.direction = [0., 0., 1.];
    prepared.actors[0].facing_direction = [0., 0., 1.];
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
    held_spell_charges_to_a_cap_and_pays_once_on_release(b[CASTER] = controlled(Manual, 2)) {
        {
            b.play(BEGIN)?;
            let tp = b.actors[CASTER].tp;
            let pulses = [33, 65, 97, 129, 161, 193, 225, 257, 289, 321, 353];
            let rows = (1..=360).map(|tick| (Tech, (false, pulses.contains(&tick))));
            b.trace(rows, |_, f| {
                (f.actors[CASTER].cast_releasing, f.has_phase(CastPhase::Charged))
            })?;
        } [caster] => [
            b.activity(CASTER) => Activity::Casting { held: true },
            caster.casting_state.power_percent => 150, caster.tp => tp,
        ];
        Tick -> release[caster] => [
            caster.tp => tp - 7, release.release_count() => 1, caster.activity => Recovering,
        ];
        Tick -> next[caster] => [caster.tp => tp - 7, next.release_count() => 0];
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
