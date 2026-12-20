use super::*;
use crate::tests::{actor_with_collider, prepared};
use crate::{
    ArenaContact::{Blocked, Slid},
    Side::{Enemy, Party},
};

const LEADER: ActorId = ActorId(0);
const SECOND: ActorId = ActorId(1);

fn arena<const N: usize>(slots: [(Side, f32, f32); N]) -> Battle {
    let mut actors = slots.map(|(side, x, z)| actor_with_collider(side, 25.).at([x, 0., z]));
    actors[0].control = Control::Auto;
    let mut prepared = prepared(actors, 1);
    prepared.settings.arena_boundary = true;
    prepared.finish().unwrap()
}

fn route(battle: &Battle, target: u8) -> Result<[f32; 3]> {
    let target = ActorId(target);
    battle.steer_approach(LEADER, target, battle.actors[target].position)
}

#[test]
fn avoidance_revisits_blocking_bodies_in_roster_order_and_excludes_the_target() -> Result<()> {
    let mut battle = arena([
        (Party, -600., 0.),
        (Party, -200., 0.),
        (Party, -400., 0.),
        (Enemy, 300., 0.),
    ]);
    let destination = battle.actors[3].position;
    let waypoint = route(&battle, 3)?;
    assert!((waypoint[0] + 621.14624).abs() < 0.001);
    assert!((waypoint[2] - 202.71739).abs() < 0.001);
    battle.actors.swap(1, 2);
    let reordered = route(&battle, 3)?;
    assert!((reordered[0] + 649.6151).abs() < 0.001);
    assert!((reordered[2] - 166.41006).abs() < 0.001);
    battle.actors[1].availability = crate::ActorAvailability::Dead;
    battle.actors[2].movement.fixed_height = true;
    assert_eq!(route(&battle, 3)?, destination);
    Ok(())
}

#[test]
fn central_retreat_routes_away_from_an_obstacle_with_fixed_lateral_clearance() -> Result<()> {
    let mut battle = arena([
        (Party, 200., -150.),
        (Enemy, 300., -200.),
        (Enemy, 400., -225.),
    ]);
    let owner = SECOND;
    battle.actors[1].control = Control::Enemy;
    battle.begin_approach_steering(owner, LEADER)?;
    assert_eq!(
        battle.actors[1].movement.steering.side,
        DetourSide::Automatic
    );
    let direction = distance::planar_direction(
        battle.actors[1].position,
        battle.actors[0].position,
        [1., 0., 0.],
    );
    let destination =
        std::array::from_fn(|axis| battle.actors[1].position[axis] + direction[axis] * 200.);
    let waypoint = battle.steer_approach(owner, LEADER, destination)?;
    assert!((waypoint[0] - 265.83594).abs() < 0.001);
    assert!((waypoint[2] + 493.32816).abs() < 0.001);
    // Navigation uses its own corridor, independent of contact-sphere size.
    battle.actors[1].body.collider = Some(crate::Collider::sphere(200.));
    battle.actors[2].body.collider = Some(crate::Collider::sphere(1.));
    assert_eq!(battle.steer_approach(owner, LEADER, destination)?, waypoint);
    Ok(())
}

#[test]
fn control_modes_and_mutual_allied_passage_change_avoidance() -> Result<()> {
    let mut battle = arena([(Party, -600., 0.), (Party, -300., 0.), (Enemy, 300., 0.)]);
    let destination = battle.actors[2].position;
    assert_ne!(route(&battle, 2)?, destination);
    battle.actors[0].movement.steering.passes_allied_obstacles = true;
    battle.actors[1].movement.steering.passable_for_allies = true;
    assert_eq!(route(&battle, 2)?, destination);
    battle.actors[1].movement.steering.passable_for_allies = false;
    for control in [Control::Manual, Control::SemiAuto] {
        battle.actors[0].control = control;
        assert_eq!(route(&battle, 2)?, destination);
    }
    Ok(())
}

#[test]
fn coincident_destination_needs_no_detour_and_edge_routes_choose_inward() -> Result<()> {
    let mut battle = arena([(Party, 700., 50.), (Party, 600., 50.), (Enemy, 700., 50.)]);
    battle.begin_approach_steering(LEADER, ActorId(2))?;
    assert_eq!(route(&battle, 2)?, [700., 0., 50.]);
    battle.actors[2].position = [0., 0., 50.];
    battle.begin_approach_steering(LEADER, ActorId(2))?;
    let waypoint = route(&battle, 2)?;
    assert!(waypoint[2] < 50.);
    Ok(())
}

#[test]
fn arena_boundary_rejects_or_slides_steps_and_preserves_vertical_motion() {
    for side in [Party, Enemy] {
        for height in [0., 0.1, 50.] {
            let mut battle = arena([(Party, 0., 0.), (side, 900., 0.), (Enemy, 100., 0.)]);
            battle.actors[0].control = Control::Manual;
            battle.actors[0].target = Some(ActorId(2));
            battle.actors[1].movement.vertical = 7.;
            let boundary = if side == Party { 850. } else { 885. };
            let before = [800., 12., 0.];
            for forced in [false, true] {
                battle.actors[1].position = [900., height, 0.];
                battle.constrain_actor(crate::ActorId(1), (!forced).then_some(before));
                let actor = &battle.actors[1];
                let blocked = height == 50. && !forced;
                let expected = if blocked { Blocked } else { Slid };
                assert_eq!(actor.movement.steering.arena_contact(), expected);
                if blocked {
                    assert_eq!(actor.position, [before[0], height, before[2]]);
                } else {
                    let scale = 1. - (900. - boundary) / 900_f32.hypot(height);
                    assert!((actor.position[0] - 900. * scale).abs() < 0.001);
                    assert!((actor.position[1] - height * scale).abs() < 0.001);
                }
                assert_eq!(actor.movement.vertical, 7.);
            }
            // The selected opponent keeps its position even on the ground.
            battle.actors[0].target = Some(ActorId(1));
            battle.actors[1].position = [900., height, 0.];
            battle.constrain_actor(crate::ActorId(1), Some(before));
            assert_eq!(battle.actors[1].position, [before[0], height, before[2]]);
            assert_eq!(battle.actors[1].movement.steering.arena_contact(), Blocked);
        }
    }
    // A central target line blocks the leader; an outer line permits sliding.
    for line_z in [0., 552.5, 600.] {
        let mut battle = arena([(Party, 700., line_z), (Enemy, -100., line_z)]);
        battle.actors[0].target = Some(ActorId(1));
        let before = [500., 0., line_z];
        battle.actors[0].position[0] = 900.;
        battle.constrain_actor(crate::ActorId(0), Some(before));
        if line_z == 0. {
            assert_eq!(battle.actors[0].position, before);
            assert_eq!(battle.actors[0].movement.steering.arena_contact(), Blocked);
        } else {
            assert!((planar_length(battle.actors[0].position) - 850.).abs() < 0.001);
            assert_eq!(battle.actors[0].movement.steering.arena_contact(), Slid);
        }
    }
}

#[test]
fn escape_and_explicit_exemptions_skip_arena_clamping_but_keep_floor() {
    let mut battle = arena([(Party, 900., 0.), (Enemy, 900., 0.)]);
    battle.actors[0].movement.steering.unrestricted_arena = true;
    battle.actors[0].position[1] = -1.;
    battle.constrain_actor(crate::ActorId(0), Some([800., 0., 0.]));
    assert_eq!(battle.actors[0].position, [900., 0., 0.]);
    battle.actors[1].movement.steering.leaving_arena = true;
    battle.constrain_actor(crate::ActorId(1), Some([800., 0., 0.]));
    assert_eq!(battle.actors[1].position[0], 900.);
    battle.actors[1].movement.steering.leaving_arena = false;
    battle.terminal.result = Some(BattleResult::Escaped);
    battle.constrain_actor(crate::ActorId(1), Some([800., 0., 0.]));
    assert_eq!(battle.actors[1].position[0], 900.);
}
