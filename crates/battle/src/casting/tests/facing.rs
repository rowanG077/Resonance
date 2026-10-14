use super::*;

fn controlled(mode: Control, duration: u16) -> Battle {
    let mut prepared = super::spell_charge::charged_prepared(mode, duration);
    prepared.resources.actor_setup[0].spell_charge = None;
    prepared.resources.control_mut(0).turn_ticks = 8;
    prepared.actors[0].movement.direction = [0., 0., 1.];
    prepared.actors[0].facing_direction = [0., 0., 1.];
    prepared.actors[1].position = [0., 0., 1000.];

    // Keep autonomous decisions inactive while testing cast controls.
    crate::companion::tests::inert_decision(&mut prepared, CASTER);
    prepared.resources.actor_setup[0].companion = Some(crate::CompanionDefinition {
        tactics: Default::default(),
        target_strategies: crate::TargetPolicy::PARTY,
        positioning: crate::tests::companion_positioning(),
        normal_selection: crate::tests::companion_normal_selection(),
        initial_policy: [1, 1, 1],
        defaults: [1, 1, 1],
        limits: [crate::PolicyLimits::default(); 8],
    });
    prepared.finish().unwrap()
}

fn cast_id(battle: &Battle) -> ActionId {
    battle
        .sequences()
        .find_map(|(&id, row)| (row.actor == CASTER && row.action == CAST).then_some(id))
        .expect("actual casting sequence")
}

fn turn_right(battle: &mut Battle) {
    battle.actors[0].heading = 0.;
    battle.actors[0].facing_direction = [0., 0., 1.];
    battle.actors[0].movement.direction = [1., 0., 0.];
}

fn assert_stride(battle: &Battle, axis: usize, position: [f32; 3]) {
    let owner = &battle.actors[0];
    assert_eq!(owner.position[axis], position[axis] + 3.);
    assert!(owner.movement.forward > 0. && owner.movement.forward < 3.);
}

#[test]
fn unfinished_cast_turn_holds_task_and_motion() {
    let mut battle = controlled(Manual, 8);
    battle.play(BEGIN).unwrap();
    battle.step(held(CASTER, false, false)).unwrap();
    assert_eq!(cast_remaining(&battle), 7);
    let id = cast_id(&battle);
    let age = battle.action_age(id);
    let position = battle.actors[0].position;
    let tp = battle.actors[0].tp;
    battle.actors[0].movement.forward = 3.;
    turn_right(&mut battle);
    let mut held_updates = 0;
    for _ in 0..8 {
        let frame = battle.step(held(CASTER, false, false)).unwrap();
        if battle.actors[0].heading == 90. {
            break;
        }
        held_updates += 1;
        assert_eq!(battle.action_age(id), age);
        assert_eq!(cast_remaining(&battle), 7);
        assert_eq!(battle.actors[0].position, position);
        assert_eq!(battle.actors[0].movement.forward, 3.);
        assert_cast_use(&battle, tp, 49);
        assert_eq!(frame.release_count(), 0);
    }
    assert!(
        held_updates > 0,
        "turning must hold the cast before resuming"
    );
    assert_eq!(battle.actors[0].heading, 90., "turn must complete");
    assert_eq!(battle.action_age(id), age.map(|age| age + 1));
    assert_eq!(cast_remaining(&battle), 6);
    assert_stride(&battle, 0, position);
}

#[test]
fn released_guard_input_is_not_retained_while_turning() -> Result<()> {
    let mut battle = controlled(Manual, 20);
    battle.play(BEGIN)?;
    turn_right(&mut battle);
    battle.step(held(CASTER, true, false))?;
    battle.play(Hold(held(CASTER, false, false), 12))?;
    assert_eq!(battle.activity(CASTER), Activity::Casting { held: false });
    assert!(!battle.cast_guard_requested(CASTER));
    Ok(())
}

#[test]
fn local_hit_stop_holds_cast_integration_but_not_its_callback() -> Result<()> {
    let mut battle = controlled(Manual, 8);
    battle.play(BEGIN)?;
    let position = battle.actors[0].position;
    battle.actors[0].movement.forward = 3.;
    battle.actors[0].hit_stop = 2;
    let rows = [7, 6].map(|ticks| (Input(held(CASTER, false, false)), (ticks, position, 3.)));
    battle.trace(rows, |b, _| {
        let actor = &b.actors[0];
        (cast_remaining(b), actor.position, actor.movement.forward)
    })?;
    assert_eq!(battle.actors[0].hit_stop, 0);
    battle.step(held(CASTER, false, false))?;
    assert_eq!(cast_remaining(&battle), 5);
    assert_stride(&battle, 2, position);
    Ok(())
}

#[test]
fn zero_direction_does_not_stall_casting_and_floor_is_constrained() {
    let mut battle = controlled(Manual, 8);
    battle.actors[0].movement.direction = [0.; 3];
    battle.actors[0].position[1] = -1.;
    let frame = battle.play(BEGIN).unwrap();

    let position = frame.actors[0].position;
    assert_eq!(position[1], 0.);
    assert!(position.into_iter().all(f32::is_finite));
    let remaining = cast_remaining(&battle);
    battle.step(held(CASTER, false, false)).unwrap();
    assert!(cast_remaining(&battle) < remaining);
}

#[test]
fn airborne_actors_cannot_start_casts_but_existing_casts_can_continue_without_turning() {
    let mut fresh = controlled(Manual, 8);
    fresh.actors[0].position[1] = 1.;
    let rejected = fresh.step(request()).unwrap();
    assert_cue!(rejected.cues, Cue::Rejected { actor: CASTER, .. });
    assert!(!fresh.sequences().any(|(_, row)| row.actor == CASTER
        && matches!(row.definition.execution, ActionExecution::Casting(_))));
    assert_eq!(fresh.technique_uses(CASTER, BASE_TECHNIQUE), Some(49));

    for airborne in [false, true] {
        let mut battle = controlled(Manual, 8);
        battle.play(BEGIN).unwrap();

        turn_right(&mut battle);
        battle.actors[0].movement.turning_disabled = !airborne;
        battle.actors[0].position[1] = if airborne { 1. } else { 0. };
        let remaining = cast_remaining(&battle);
        battle.step(held(CASTER, false, false)).unwrap();
        assert!(cast_remaining(&battle) < remaining);
        assert_eq!(battle.actors[0].heading, 0.);
        assert_eq!(battle.actors[0].movement.direction, [1., 0., 0.]);
    }
}

#[test]
fn ready_release_waits_for_facing_before_queue_retirement_and_use() {
    let mut battle = controlled(Manual, 1);
    battle.queue_technique_target(CASTER, CAST, TARGET).unwrap();
    battle.play(BEGIN).unwrap();
    battle.step(held(CASTER, false, true)).unwrap();
    assert_eq!(cast_remaining(&battle), 0);
    let tp = battle.actors[0].tp;
    turn_right(&mut battle);
    for _ in 0..8 {
        battle.step(held(CASTER, true, true)).unwrap();
        if battle.actors[0].heading == 90. {
            break;
        }
        assert_eq!(battle.pending_technique(CASTER), Some(CAST));
        assert_cast_use(&battle, tp, 49);
    }
    assert_eq!(battle.actors[0].heading, 90., "turn must complete");
    assert_eq!(
        battle.pending_technique(CASTER),
        Some(CAST),
        "holding Techs still delays the ready cast after turning"
    );
    battle.step(held(CASTER, false, false)).unwrap();
    assert_eq!(battle.pending_technique(CASTER), None);
    assert_eq!(battle.technique_uses(CASTER, BASE_TECHNIQUE), Some(50));
    assert!(battle.actors[0].tp < tp);
}

#[test]
fn released_cast_recovery_uses_normal_movement_without_the_cast_turn_or_hit_stop_gate() {
    let mut battle = controlled(Manual, 1);
    battle.play(BEGIN).unwrap();
    for _ in 0..80 {
        if battle.activity(CASTER) == Recovering {
            break;
        }
        battle.step(held(CASTER, false, false)).unwrap();
    }
    assert_eq!(battle.activity(CASTER), Recovering);
    let id = cast_id(&battle);
    let remaining = battle.action_recovery_remaining(id).unwrap();
    assert!(remaining > 1);
    let position = battle.actors[0].position;
    turn_right(&mut battle);
    battle.actors[0].movement.forward = 3.;
    battle.actors[0].hit_stop = 2;
    battle.step(held(CASTER, false, false)).unwrap();
    assert_eq!(battle.action_recovery_remaining(id), Some(remaining - 1));
    assert_stride(&battle, 0, position);
    assert_eq!(battle.actors[0].heading, 0.);
}
