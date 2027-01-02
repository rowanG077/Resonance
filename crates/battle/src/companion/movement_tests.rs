use super::*;
use resonance_content::observe;

#[test]
fn auto_ends_player_movement_before_walking_back_to_formation() -> Result<()> {
    use crate::Locomotion::*;
    for (stick, motion) in [([30, 0], Walk), ([70, 0], Run), ([0, 70], FreeRun)] {
        let mut b = prepared()?.finish()?;
        b.set_strategy([1, 5, 3])?;
        // Put the formation point beyond its radius so Auto must walk.
        b.actors[LEADER].position = [300., 0., -600.];
        b.set_control_mode(AI, Control::Manual)?;
        let mut input = crate::ControlInput::neutral(AI);
        input.stick = [20, 0]; // A small tilt to 30 walks, a flick to 70 runs.
        b.play(input)?;
        input.free_run = motion == FreeRun;
        input.stick = stick;
        b.play(input)?;
        b.set_control_mode(AI, Control::Auto)?;
        b.play(Pause)?;
        assert_eq!(b.actors[AI].movement.locomotion, motion);
        b.idle()?;
        observe!(
            b.actors[AI].movement.forward => b.controls_for(AI).walk_speed,
            b.actors[AI].movement.locomotion => Idle,
            b.controller(AI).unwrap().run_ticks => 0,
        );
    }
    Ok(())
}

#[test]
fn manual_attack_after_free_run_and_auto_idle_hits_the_target() -> Result<()> {
    use crate::tests::{button, fixed_hit, fixed_melee, free_run};
    let mut setup = prepared()?;
    setup.actors[OPPONENT].position[0] = 80.;
    let mut strike = fixed_melee(fixed_hit(10), 5., 5.);
    Arc::make_mut(&mut strike).attachments = crate::MeleeVolume::Fixed([0., 0., 80.]);
    setup.attack_mut(0).events = vec![(1, crate::AttackEvent::strike(strike, 1))];
    let mut b = setup.finish()?;
    b.set_strategy([1, 5, 3])?;
    b.set_control_mode(AI, Control::Manual)?;
    b.play(Hold(free_run(AI, [0, 70]), 6))?;
    b.set_control_mode(AI, Control::Auto)?;
    b.play(Wait(8))?;
    assert_vector_close(
        b.actors[AI].facing_direction,
        b.direction_to(AI, OPPONENT),
        0.001,
    );
    b.set_control_mode(AI, Control::Manual)?;
    let mut attack = crate::ControlInput::neutral(AI);
    attack.attack = button(true);
    let hp = b.actors[OPPONENT].hp;
    b.play(attack)?;
    b.until_activity(AI, Activity::Action, 15)?;
    b.play(Wait(3))?;
    assert!(b.actors[OPPONENT].hp < hp);
    Ok(())
}

#[test]
fn cornered_healer_casts_after_retreat_times_out() -> Result<()> {
    let mut prepared = prepared_with_spell(spell_capabilities(true))?;
    prepared.settings.arena_boundary = true;
    let setup = &mut prepared.resources.actor_setup[2];
    setup.techniques[0].ai_range = [500., 800.];
    let policy = setup.companion.as_mut().unwrap();
    policy.initial_policy = [1, 7, 5];
    policy.positioning.approach_timeout_ticks = 30;
    prepared.actors[2].hp = 10;
    prepared.actors[2].position = [800., 0., 0.];
    prepared.actors[3].position = [500., 0., 0.];
    prepared.actors[4].availability = ActorAvailability::Absent;
    let mut battle = prepared.finish()?;
    battle.play(Wait(30))?;
    observe!(battle.activity(AI) => Activity::Approaching, battle.actors[2].position[0] => 850.);
    battle.play(Wait(60))?;
    assert_eq!(battle.actors[2].hp, 40);
    Ok(())
}

#[test]
fn idle_formation_occupancy_uses_size_and_a_strict_editable_boundary() -> Result<()> {
    for (enemy_x, unit, available, moved) in [
        (607.5, 100., true, true),
        (608.5, 100., true, false),
        (657.5, 100., true, false),
        (657.5, 50., true, true),
        (807.5, 100., false, true),
    ] {
        let mut prepared = prepared()?;
        for i in [1, 4] {
            prepared.actors[i].availability = ActorAvailability::Absent;
        }
        let companion = prepared.resources.companion_mut(2);
        companion.initial_policy = [1, 5, 3];
        companion.positioning.formation_occupancy_unit = unit;
        prepared.actors[3].position = [enemy_x, 0., 0.];
        prepared.actors[3].movement.steering.positioning_radius = 1;
        if !available {
            prepared.actors[3].mark_dead();
        }
        let mut battle = prepared.finish()?;
        battle.actors[0].movement.steering.home = [300., 0., -300.];
        battle.actors[2].movement.steering.home_offset = [600., 0., 300.];
        assert_eq!(
            battle.return_position(AI)?,
            moved,
            "enemy {enemy_x}, unit {unit}, available {available}"
        );
    }
    Ok(())
}

#[test]
fn post_action_formation_destination_remains_anchored_when_an_actor_occupies_it() -> Result<()> {
    let mut prepared = prepared()?;
    for i in [1, 4] {
        prepared.actors[i].availability = ActorAvailability::Absent;
    }
    prepared.resources.companion_mut(2).initial_policy = [1, 5, 2];
    prepared.resources.actor_setup[2].recovery_return = Some(crate::RecoveryReturnDefinition {
        speed: 9.5,
        run_speed: 9.5,
        turn_ticks: 8,
        disabled: false,
    });
    prepared.actors[3].position = [0.; 3];
    let mut battle = prepared.finish()?;
    battle.actors[0].movement.steering.home = [-600., 0., -300.];
    battle.actors[2].movement.steering.home_offset = [600., 0., 300.];
    battle.actors[2].position = [250., 0., 0.];
    observe!(
        battle.begin_recovery_return(AI)?,
        battle.actors[2].movement.steering.home => [0.; 3],
        matches!(battle.runtime[2].task(), crate::state::ActorTask::Returning(_)),
    );
    Ok(())
}
