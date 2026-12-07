use super::*;

fn controlled(duration: u16) -> Battle {
    let mut prepared = spell_charge::charged_prepared(Manual, duration);
    prepared.resources.actor_setup[0].spell_charge = None;
    prepared.resources.control_mut(0).turn_ticks = 8;
    prepared.actors[1].position = [0., 0., 1000.];

    // Keep autonomous decisions inactive while testing cast controls.
    crate::companion::tests::inert_decision(&mut prepared, CASTER);
    prepared.resources.actor_setup[0].companion = Some(crate::CompanionDefinition {
        initial_policy: [1; 3],
        ..tests::companion_profile([1; 3], [crate::PolicyLimits::default(); 8])
    });
    prepared.finish().unwrap()
}

fn cast_id(battle: &Battle) -> ActionId {
    let (&id, sequence) = battle.runtime[CASTER].task().action().expect("active cast");
    assert_eq!((sequence.actor, sequence.action), (CASTER, CAST));
    id
}

fn started(duration: u16) -> Battle {
    let mut battle = controlled(duration);
    battle.play(BEGIN).unwrap();
    battle
}

fn turn_right(battle: &mut Battle) {
    battle.actors[0].heading = 0.;
    battle.actors[0].facing_direction = [0., 0., 1.];
    battle.actors[0].movement.direction = [1., 0., 0.];
}

/// The update that reaches the target heading also advances the cast.
/// Verify the untouched state only on preceding turns.
fn while_turning(
    battle: &mut Battle,
    buttons: Buttons,
    mut held: impl FnMut(&Battle, &BattleFrame),
) -> Result<usize> {
    turn_right(battle);
    for turn in 0..8 {
        let frame = battle.play(buttons)?;
        if battle.actors[0].heading == 90. {
            return Ok(turn);
        }
        held(battle, &frame);
    }
    anyhow::bail!("turn must complete")
}

fn assert_stride(battle: &Battle, axis: usize, position: [f32; 3]) {
    let owner = &battle.actors[0];
    assert_eq!(owner.position[axis], position[axis] + 3.);
    assert!(owner.movement.forward > 0. && owner.movement.forward < 3.);
}

resonance_content::scenarios! {
    setup { let mut battle = started(8); }

    unfinished_cast_turn_holds_task_and_motion {
        battle.play(Neutral)?;
        assert_eq!(cast_remaining(&battle), 7);
        let id = cast_id(&battle);
        let age = battle.action_age(id);
        let position = battle.actors[0].position;
        let tp = battle.actors[0].tp;
        battle.actors[0].movement.forward = 3.;
        let held_updates = while_turning(&mut battle, Neutral, |battle, frame| {
            let actor = &battle.actors[0];
            observe!(battle.action_age(id) => age, cast_remaining(battle) => 7);
            observe!(
                actor.position => position, actor.movement.forward => 3., frame.release_count() => 0,
            );
            assert_eq!(battle.spell_account(), (tp, 49));
        })?;
        assert!(
            held_updates > 0,
            "turning must hold the cast before resuming"
        );
        assert_eq!(battle.action_age(id), age.map(|age| age + 1));
        assert_eq!(cast_remaining(&battle), 6);
        assert_stride(&battle, 0, position);
    }

    local_hit_stop_holds_cast_integration_but_not_its_callback {
        let position = battle.actors[0].position;
        battle.actors[0].movement.forward = 3.;
        battle.actors[0].hit_stop = 2;
        let rows = [7, 6].map(|ticks| (Neutral, (ticks, position, 3.)));
        battle.trace(rows, |b, _| {
            let actor = &b.actors[0];
            (cast_remaining(b), actor.position, actor.movement.forward)
        })?;
        assert_eq!(battle.actors[0].hit_stop, 0);
        battle.play(Neutral)?;
        assert_eq!(cast_remaining(&battle), 5);
        assert_stride(&battle, 2, position);
    }
}

commands! {
    released_guard_input_is_not_retained_while_turning(b = started(20)) {
        { turn_right(b); } Guard, Hold(Neutral.into(), 12) => [
            b.activity(CASTER) => Activity::Casting { held: false }, !b.cast_guard_requested(CASTER),
        ];
    }

    zero_direction_does_not_stall_casting_and_floor_is_constrained(b[CASTER] = controlled(8)) {
        {
            b.actors[CASTER].movement.direction = [0.; 3];
            b.actors[CASTER].position[1] = -1.;
        } BEGIN -> _frame[caster] => [
            caster.position[1] => 0., caster.position.into_iter().all(f32::is_finite),
        ];
        { let remaining = cast_remaining(b); } Neutral => [cast_remaining(b) < remaining];
    }
}

#[test]
fn airborne_actors_cannot_start_casts_but_existing_casts_can_continue_without_turning() {
    let mut fresh = controlled(8);
    fresh.actors[0].position[1] = 1.;
    let rejected = fresh.play(BEGIN).unwrap();
    assert_cue!(rejected.cues, Cue::Rejected { actor: CASTER, .. });
    assert!(!fresh.sequences().any(|(_, row)| row.actor == CASTER
        && matches!(row.definition.execution, ActionExecution::Casting(_))));
    assert_eq!(fresh.technique_uses(CASTER, BASE_TECHNIQUE), Some(49));

    for airborne in [false, true] {
        let mut battle = started(8);

        turn_right(&mut battle);
        battle.actors[0].movement.turning_disabled = !airborne;
        battle.actors[0].position[1] = if airborne { 1. } else { 0. };
        let remaining = cast_remaining(&battle);
        battle.play(Neutral).unwrap();
        assert!(cast_remaining(&battle) < remaining);
        assert_eq!(battle.actors[0].heading, 0.);
        assert_eq!(battle.actors[0].movement.direction, [1., 0., 0.]);
    }
}

#[test]
fn ready_release_waits_for_facing_before_queue_retirement_and_use() -> Result<()> {
    let mut battle = controlled(1);
    battle.queue_technique_target(CASTER, CAST, TARGET)?;
    battle.play(BEGIN)?;
    battle.play(Tech)?;
    assert_eq!(cast_remaining(&battle), 0);
    let tp = battle.actors[0].tp;
    while_turning(&mut battle, GuardTech, |battle, _| {
        assert_eq!(battle.pending_technique(CASTER), Some(CAST));
        assert_eq!(battle.spell_account(), (tp, 49));
    })?;
    assert_eq!(
        battle.pending_technique(CASTER),
        Some(CAST),
        "holding Techs still delays the ready cast after turning"
    );
    battle.play(Neutral)?;
    assert_eq!(battle.pending_technique(CASTER), None);
    assert_eq!(battle.technique_uses(CASTER, BASE_TECHNIQUE), Some(50));
    assert!(battle.actors[0].tp < tp);
    Ok(())
}

#[test]
fn released_cast_recovery_uses_normal_movement_without_the_cast_turn_or_hit_stop_gate() -> Result<()>
{
    let mut battle = started(1);
    if battle.activity(CASTER) != Recovering {
        let recovered = |battle: &Battle, _: &BattleFrame| battle.activity(CASTER) == Recovering;
        battle.drive_until(80, |_, _| Neutral.into(), recovered)?;
    }
    let id = cast_id(&battle);
    let remaining = battle.action_recovery_remaining(id).unwrap();
    assert!(remaining > 1);
    let position = battle.actors[0].position;
    turn_right(&mut battle);
    battle.actors[0].movement.forward = 3.;
    battle.actors[0].hit_stop = 2;
    battle.play(Neutral)?;
    assert_eq!(battle.action_recovery_remaining(id), Some(remaining - 1));
    assert_stride(&battle, 0, position);
    assert_eq!(battle.actors[0].heading, 0.);
    Ok(())
}
