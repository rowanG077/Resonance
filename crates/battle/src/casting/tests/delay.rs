use super::*;

pub(super) fn controlled(control: Control, duration: u16) -> Battle {
    controlled_prepared(control, duration, CASTER_TP)
        .finish()
        .unwrap()
}

pub(super) fn controlled_prepared(control: Control, duration: u16, tp: u16) -> PreparedBattle {
    let base = prepared_cast(control, duration, tp);
    let mut actors = base.actors;
    actors[0].movement.direction = [0., 0., 1.];
    actors[0].facing_direction = [0., 0., 1.];
    let mut issuer = tests::actor(Side::Party);
    issuer.control = Manual;
    issuer.control_slot = crate::ControllerPort::Four;
    issuer.movement.direction = issuer.facing_direction;
    actors.push(issuer);
    let mut actions = base.resources.actions;
    actions.insert(actions[CAST].as_ref().clone());
    let normals = crate::tests::normal_controls(&mut actions, tests::attack(20), [0., 100.]);
    let controls = Arc::new(crate::ControlDefinition {
        normals,
        walk_speed: 1.,
        run_speed: 2.,
        turn_ticks: 1,
        motions: None,
    });
    let mut prepared = tests::prepare_actors(actors, 1);
    prepared.resources.actions = actions;
    for index in [0, 2] {
        prepared.resources.actor_setup[index].control = Some(controls.clone());
    }
    prepared.resources.actor_setup[0].techniques = vec![
        casting_technique(CAST, 66),
        casting_technique(ALTERNATE, 65),
    ];
    prepared
}

fn held(actor: ActorId, technique: bool, delay_spell: bool) -> BattleInput {
    let mut control = ControlInput::neutral(actor);
    control.technique.held = technique;
    control.delay_spell.held = delay_spell;
    BattleInput::from(control)
}

#[test]
fn held_spell_charges_to_a_cap_and_pays_once_on_release() -> Result<()> {
    let mut battle = controlled(Manual, 2);
    battle.play(BEGIN)?;
    let tp = battle.actors[0].tp;
    let pulses = [33, 65, 97, 129, 161, 193, 225, 257, 289, 321, 353];
    let charge = Input(held(CASTER, true, false));
    let rows = (1..=360).map(|tick| (charge.clone(), (false, pulses.contains(&tick))));
    battle.trace(rows, |_, f| {
        (f.actors[0].cast_releasing, f.has_phase(CastPhase::Charged))
    })?;
    assert_eq!(battle.activity(CASTER), Activity::Casting { held: true });
    assert_eq!(battle.actors[0].casting_state.power_percent, 150);
    assert_eq!(battle.actors[0].tp, tp);
    let released = battle.idle()?;
    assert_eq!(released.actors[0].tp, tp - 7);
    assert_eq!(released.release_count(), 1);
    assert_eq!(released.actors[0].activity, Recovering);
    battle.trace([(Tick, (tp - 7, 0))], |_, f| {
        (f.actors[0].tp, f.release_count())
    })
}

#[test]
fn auto_command_uses_issuing_slot_and_clears_only_at_admitted_release() -> Result<()> {
    let mut battle = controlled(Auto, 2);
    assert!(battle.queue_technique_target_from(CASTER, CAST, TARGET, ActorId(2))?);
    assert_eq!(
        battle.pending_technique_issuer(CASTER),
        Some(crate::ControllerPort::Four)
    );
    battle.play(BEGIN)?;
    let tp = battle.actors[0].tp;
    // The issuer comes after the caster in actor traversal. The input snapshot
    // must already exist when the earlier caster updates.
    let delay = Input(held(ActorId(2), false, true));
    battle.trace(repeat_n((delay, (tp, Some(CAST))), 5), |b, _| {
        (b.actors[0].tp, b.pending_technique(CASTER))
    })?;
    assert_eq!(battle.activity(CASTER), Activity::Casting { held: true });
    let released = battle.step(held(CASTER, false, true))?;
    assert_eq!(
        released.actors[0].tp,
        tp - 7,
        "recipient's button cannot hold issuer3"
    );
    assert_eq!(battle.pending_technique(CASTER), None);
    assert_eq!(battle.pending_technique_issuer(CASTER), None);
    Ok(())
}
