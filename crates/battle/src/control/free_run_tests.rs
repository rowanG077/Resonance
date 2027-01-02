use super::*;
use crate::{CameraDefinition, Locomotion::FreeRun, tests::fixed_hit};

#[test]
fn free_run_uses_the_camera_plane_and_caps_diagonal_speed() -> Result<()> {
    // The camera is on +X, so screen right is -Z and screen up is -X.
    let camera = CameraDefinition {
        yaw_limits: Some([0., 0.]),
        ..CameraDefinition::fixture(true)
    };
    for mode in [Manual, SemiAuto] {
        let mut b = prepared(mode).with_camera(camera.clone())?.finish()?;
        b.step(free_run([20, 20]))?;
        assert_eq!(b.actors[PLAYER].position, [0.; 3]);
        for (stick, expected) in [
            ([0, 70], [-1., 0., 0.]),
            ([0, -70], [1., 0., 0.]),
            ([70, 0], [0., 0., -1.]),
            ([-70, 0], [0., 0., 1.]),
            ([30, 40], [-0.8, 0., -0.6]),
        ] {
            let mut moving = b.clone();
            moving.play(Hold(free_run(stick), 8))?;
            let owner = &moving.actors[PLAYER];
            assert_vector_close(owner.movement.direction, expected, 0.001);
            assert_close(distance::length(owner.position), 55., 0.001);
            observe!(
                moving.activity(PLAYER) => Activity::Idle,
                owner.position[1] => 0.,
                owner.movement.forward => 7.5,
                owner.movement.locomotion => FreeRun,
                owner.target => Some(FIRST),
                moving.ledger.achievements[PLAYER].ran,
            );
        }
    }
    Ok(())
}

commands! {
    free_run_uses_its_radial_threshold_to_release_guard(
        b[PLAYER] = battle(mode); mode in [Manual, SemiAuto]
    ) {
        guard_input(), input([25, 25], false), free_run([20, 20]) [p] => [p.guard.active];
        free_run([25, 25]) [p] => [!p.guard.active];
        free_run([25, 25]) [p] => [p.movement.locomotion => FreeRun, p.position[2] < 0.];
    }

    free_run_releases_onto_the_new_target_line_and_clears_jump_charge(b[PLAYER] = battle(Manual)) {
        { let up = input([0, 70], false); }
        Hold(up.clone(), 5), Hold(free_run([0, 70]), 20) [p] => [p.position[2] < -100.];
        {
            let position = p.position;
            let toward = b.direction_to(PLAYER, FIRST);
            let line = b.clone().step(run(70))?.actors[PLAYER].movement;
            assert_vector_close(line.direction, toward, 0.001);
        } => [line.locomotion => Run];
        Hold(up.clone(), 5) [p] => [p.position => position, p.facing_direction => toward];
        up -> frame[p] => [p.activity => Activity::Jumping];
    }

    free_run_time_does_not_count_toward_dash_braking(b[PLAYER] = arena(Manual, None)?) {
        Hold(free_run([70, 0]), 20), run(70) [p] => [p.movement.forward => 8.];
        Tick [p] => [p.movement.locomotion => Walk];
        Tick [p] => [p.movement.locomotion => Locomotion::Idle, p.movement.forward => 0.];
    }

    free_run_keeps_steering_when_cycling_targets(b[PLAYER] = battle(Manual)) {
        {
            b.actors[SECOND].position[0] = -200.;
            let mut tap = free_run([0, 70]);
            tap.controllers[0].target.released = true;
        } Hold(free_run([0, 70]), 6), tap [p] => [
            p.target => Some(SECOND), p.movement.direction => [0., 0., -1.],
            p.facing_direction => p.movement.direction,
        ];
        { let toward = b.direction_to(PLAYER, SECOND); } Tick [p] => [p.facing_direction => toward];
    }

    free_run_cannot_steer_a_jump_or_spend_double_jump(b[PLAYER] = battle(Manual)) {
        {
            b.actors[PLAYER].equip_ex([Ex::DoubleJump]);
            let mut up = free_run([0, 70]).controllers[0];
            up.vertical_pressed = 1;
        } Hold(input([0, 70], false), 6), Wait(4), up [p] => [
            p.position[1] > 0., p.position[2] => 0., !p.control_ex_state.double_jump_used,
        ];
        { up.free_run = false; } up [p] => [p.control_ex_state.double_jump_used];
    }

    free_run_keeps_the_stride_and_obeys_speed_modifiers(b[PLAYER] = running()?) {
        { let running = b.motion(PLAYER); } free_run([0, 70]) => [
            b.motion(PLAYER).clip => running.clip, b.motion(PLAYER).frame > running.frame,
            b.motion(PLAYER).rate => running.rate * 0.75,
        ];
        { let steering = b.motion(PLAYER); } run(70) => [
            b.motion(PLAYER).frame > steering.frame, b.motion(PLAYER).rate => running.rate,
        ];
        { b.actors[PLAYER].conditions = crate::tests::base_condition(Condition::Heavy); }
        free_run([0, -70]) [p] => [p.movement.forward => 3.75];
    }

    free_run_slides_along_the_arena_edge_without_leaving_it(b[PLAYER] = battle(Manual)) {
        { b.settings.arena_boundary = true; }
        Hold(free_run([0, 70]), 160) [p] => [(p.position[2] + 850.).abs() < 0.001];
        Hold(free_run([70, 70]), 10) [p] => [
            p.position[0] > 45., (distance::length(p.position) - 850.).abs() < 0.001,
        ];
    }

    event_return_aims_manual_attacks_at_the_restored_opponent(b[PLAYER] = battle(Manual)) {
        {
            let formation: Vec<_> = b.actors.iter().map(|a| a.position).collect();
            b.actors[FIRST].position[0] = -100.;
        } Hold(free_run([0, 70]), 6), Pause [p] => [p.movement.locomotion => FreeRun];
        {
            b.resume_event_combat(&formation)?;
            b.idle()?;
            b.press_attack([0; 2], ActionKey(0))?;
        } [p] => [p.facing_direction => b.direction_to(PLAYER, FIRST)];
    }

    hit_interrupting_free_run_returns_manual_attacks_to_the_target_line(b[PLAYER] = battle(Manual)) {
        {
            b.play(Hold(free_run([0, 70]), 10))?;
            let mut hit = fixed_hit(10);
            hit.recoil.impulse = [4., 0.];
            b.resolve_test_melee(FIRST, OPENER, hit, 200.)?;
        } [p] => [b.activity(PLAYER) => Activity::Hurt, p.movement.forward => 4.];
        {
            b.until_activity(PLAYER, Activity::Idle, 60)?;
            let toward = b.direction_to(PLAYER, FIRST);
            b.press_attack([0; 2], ActionKey(0))?;
        } [p] => [p.facing_direction => toward];
    }
}

#[test]
fn free_run_yields_to_guard_normals_and_artes_without_sideways_momentum() -> Result<()> {
    for mode in [Manual, SemiAuto] {
        let mut b = shortcuts_battle(mode);
        b.play(Hold(free_run([0, -70]), 6))?;
        let position = b.actors[PLAYER].position;
        let toward = b.direction_to(PLAYER, FIRST);
        let mut block = free_run([0, 70]);
        block.controllers[0].guard = button(true);
        for (delay, command) in [(0, block), (1, guard_input())] {
            let mut guard = b.clone();
            for _ in 0..delay {
                guard.idle()?;
            }
            guard.play(Hold(command, 8))?;
            assert_vector_close(guard.actors[PLAYER].facing_direction, toward, 0.001);
            observe!(
                guard.activity(PLAYER) => Activity::Guarding,
                guard.actors[PLAYER].position => position,
                guard.actors[PLAYER].guard.active,
            );
        }
        for (mut command, action) in [(input([0, 70], true), ActionKey(1)), (arte_input(1), ARTE)] {
            let mut attack = b.clone();
            command.controllers[0].free_run = true;
            attack.step(command)?;
            let id = wait_for_action(&mut attack, action)?;
            let owner = &attack.actors[PLAYER];
            assert_vector_close(owner.facing_direction, toward, 0.001);
            assert_eq!(owner.position, position);
            attack.step(free_run([0, 70]))?;
            assert!(attack.sequence(&id).is_some());
            assert_eq!(attack.actors[PLAYER].position, position);
        }
    }
    Ok(())
}

#[test]
fn free_run_evades_by_position_only_and_forgoes_semi_auto_guard() -> Result<()> {
    let mut b = battle(SemiAuto);
    b.actors[PLAYER].guard.auto_chance = 100;
    b.actors[PLAYER].guard.reduction = 50;
    b.actors[PLAYER].guard.break_pressure = 10;
    // Five strides leave the player within the attack's reach. Ten clear
    // its edge, but the wider attack still connects at the same position.
    b.play(Hold(free_run([0, 70]), 5))?;
    let mut late = b.clone();
    b.play(Hold(free_run([0, 70]), 5))?;
    let mut clear = b.clone();
    let mut stopped = b.clone();
    stopped.idle()?;
    for (battle, radius, damage) in [
        (&mut late, 100., 10),
        (&mut clear, 100., 0),
        (&mut b, 200., 10),
        (&mut stopped, 200., 5),
    ] {
        let hp = battle.actors[PLAYER].hp;
        battle.resolve_test_melee(FIRST, OPENER, fixed_hit(10), radius)?;
        assert_eq!(battle.actors[PLAYER].hp, hp - damage);
    }
    Ok(())
}

#[test]
fn free_run_can_turn_sideways_after_a_dash_but_cannot_skip_a_stop() -> Result<()> {
    let mut setup = prepared(Manual);
    setup.actors[FIRST].position[0] = 600.;
    setup.actors[SECOND].position[0] = 700.;
    let mut b = setup
        .with_camera(CameraDefinition::fixture(true))?
        .finish()?;
    b.play(Hold(run(70), 24))?;
    let mut reverse = b.clone();
    let mut straight = b.clone();
    straight.step(free_run([70, 0]))?;
    for (input, speed) in [(run(70), 8.), (run(-70), 5.5), (free_run([-70, 0]), 5.5)] {
        let mut turn = straight.clone();
        turn.step(input)?;
        assert_eq!(turn.actors[PLAYER].movement.forward, speed);
    }

    b.step(free_run([0, 70]))?;
    let owner = &b.actors[PLAYER];
    observe!(owner.position[2] < -7., owner.movement.locomotion => FreeRun);

    reverse.step(free_run([-70, 0]))?;
    reverse.step(free_run([0, 70]))?;
    assert_eq!(reverse.actors[PLAYER].movement.locomotion, Stop);
    reverse.actors[PLAYER].equip_ex([Ex::QuickTurn]);
    reverse.step(free_run([0, 70]))?;
    assert_eq!(reverse.actors[PLAYER].movement.locomotion, FreeRun);
    Ok(())
}
