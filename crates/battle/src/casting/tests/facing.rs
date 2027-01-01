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
    let cast = battle.actor_sequence(CASTER).expect("active cast");
    assert_eq!((cast.actor, cast.action), (CASTER, CAST));
    cast.id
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
    let mut turns = 0;
    battle.drive_until(
        8,
        |_, _| buttons.into(),
        |b, frame| {
            if b.actors[CASTER].heading == 90. {
                return true;
            }
            held(b, frame);
            turns += 1;
            false
        },
    )?;
    Ok(turns)
}

fn assert_stride(battle: &Battle, axis: usize, position: [f32; 3]) {
    let owner = &battle.actors[0];
    assert_eq!(owner.position[axis], position[axis] + 3.);
    assert!(owner.movement.forward > 0. && owner.movement.forward < 3.);
}

commands! {
    unfinished_cast_turn_holds_task_and_motion(b[CASTER] = started(8)) {
        Neutral [caster] => [cast_remaining(b) => 7];
        {
            let id = cast_id(b);
            let age = b.action_age(id);
            let (position, tp) = (caster.position, caster.tp);
            b.actors[CASTER].movement.forward = 3.;
            let held = while_turning(b, Neutral, |b, frame| {
                let a = &b.actors[CASTER];
                observe!("unfinished turn";
                    b.action_age(id) => age; cast_remaining(b) => 7;
                    a.position => position; a.movement.forward => 3.;
                    frame.release_count() => 0; b.spell_account() => (tp, 49);
                );
            })?;
            assert_stride(b, 0, position);
        } => [held > 0, b.action_age(id) => age.map(|age| age + 1), cast_remaining(b) => 6];
    }

    local_hit_stop_holds_cast_integration_but_not_its_callback(b[CASTER] = started(8)) {
        {
            let position = b.actors[CASTER].position;
            b.actors[CASTER].movement.forward = 3.;
            b.actors[CASTER].hit_stop = 2;
            b.trace([7, 6].map(|left| (Neutral, (left, position, 3.))), |b, _| {
                let a = &b.actors[CASTER];
                (cast_remaining(b), a.position, a.movement.forward)
            })?;
        } [caster] => [caster.hit_stop => 0];
        { b.play(Neutral)?; assert_stride(b, 2, position); } => [cast_remaining(b) => 5];
    }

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

    airborne_actors_cannot_start_casts_but_existing_casts_can_continue_without_turning(
        b[CASTER] = controlled(8); (height, disabled) in [(0., true), (1., false)]
    ) {
        { b.actors[CASTER].position[1] = 1.; }
        BEGIN -> rejected => [
            rejected.has_cue(|cue| matches!(cue, Cue::Rejected { actor: CASTER, .. })),
            !b.sequences().any(|s| s.actor == CASTER && matches!(s.definition, ActionDefinition::Casting(_))),
            b.technique_uses(CASTER, BASE_TECHNIQUE) => Some(49),
        ];
        {
            *b = started(8);
            turn_right(b);
            b.actors[CASTER].movement.turning_disabled = disabled;
            b.actors[CASTER].position[1] = height;
            let remaining = cast_remaining(b);
        } Neutral [caster] => [
            cast_remaining(b) < remaining, caster.heading => 0., caster.movement.direction => [1., 0., 0.],
        ];
    }

    ready_release_waits_for_facing_before_queue_retirement_and_use(b[CASTER] = controlled(1)) {
        { b.queue_technique_target(CASTER, CAST, TARGET)?; }
        BEGIN, Tech [owner] => [cast_remaining(b) => 0];
        {
            let tp = owner.tp;
            while_turning(b, GuardTech, |b, _| {
                assert_eq!(b.pending_technique(CASTER), Some(CAST));
                assert_eq!(b.spell_account(), (tp, 49));
            })?;
        } => [b.pending_technique(CASTER) => Some(CAST)];
        // The ready cast remains queued until the Techs button is released.
        Neutral [owner] => [
            b.pending_technique(CASTER) => None, b.technique_uses(CASTER, BASE_TECHNIQUE) => Some(50),
            owner.tp < tp,
        ];
    }

    released_cast_recovery_uses_normal_movement_without_the_cast_turn_or_hit_stop_gate(
        b[CASTER] = started(1)
    ) {
        {
            if b.activity(CASTER) != Recovering {
                b.drive_until(80, |_, _| Neutral.into(), |b, _| b.activity(CASTER) == Recovering)?;
            }
            let id = cast_id(b);
            let remaining = b.action_recovery_remaining(id).unwrap();
        } [caster] => [remaining > 1];
        {
            let position = caster.position;
            turn_right(b);
            b.actors[CASTER].movement.forward = 3.;
            b.actors[CASTER].hit_stop = 2;
            b.play(Neutral)?;
            assert_stride(b, 0, position);
        } [caster] => [b.action_recovery_remaining(id) => Some(remaining - 1), caster.heading => 0.];
    }
}
