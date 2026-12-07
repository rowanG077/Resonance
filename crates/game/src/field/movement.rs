use super::{
    FieldInput, SLIDING_SURFACE,
    navigation::{PlayerFall, WalkMesh},
};
use resonance_content::field::CollisionQuery;
use resonance_events::{
    ACTOR_CONTACT_HEIGHT, Actor, ActorContact, ActorMotion, EventRuntime, GameWorld,
};
use std::collections::BTreeMap;

type Point = [f32; 3];
/// One input sample controls both motion and the attempted touch dispatched afterwards.
pub(super) struct Destination {
    pub player: i32,
    pub target: Point,
    pub heading: Option<f32>,
    pub contact: Option<i32>,
}

const SLIDING_SPEED: f32 = 8.;

pub(super) fn camera_forward(world: &GameWorld) -> [f32; 2] {
    world.field_camera.as_ref().map_or([0., 1.], |c| {
        [c.target[0] - c.position[0], c.target[1] - c.position[1]]
    })
}

pub(super) fn rotate_stick([x, y]: [f32; 2], [right, forward]: [f32; 2]) -> [f32; 2] {
    [y * right + x * forward, -x * right + y * forward]
}

fn cylinder(actor: &Actor) -> bool {
    actor.visible && actor.collidable && actor.contact == ActorContact::Cylinder
}

// Ordinary steps see each cylinder at its frame-start position until its
// owner moves. Scripts see live bodies, including new and removed actors.
#[derive(Default)]
pub(super) struct Body {
    pub position: Point,
    radius: Option<f32>,
    pub resolved: bool,
}

pub(super) fn snapshot(world: &GameWorld) -> BTreeMap<i32, Body> {
    world
        .actors
        .iter()
        .filter(|(_, actor)| cylinder(actor))
        .map(|(&id, a)| {
            (
                id,
                Body {
                    position: a.position,
                    radius: Some(a.radius),
                    resolved: false,
                },
            )
        })
        .collect()
}

pub(super) fn grounded_step(actor: &Actor) -> bool {
    actor.grounded
        && actor.attachment.is_none()
        && !actor.interaction_anchor
        && !actor.anchored_to_player()
}

pub(super) fn resolve_motion(
    base: &WalkMesh,
    player_fall: &mut PlayerFall,
    world: &mut GameWorld,
    id: i32,
    previous: Point,
    bodies: Option<&BTreeMap<i32, Body>>,
) {
    let actor = &world.actors[&id];
    let grounded = grounded_step(actor);
    let carries = bodies.is_none()
        && actor
            .model_collision
            .as_ref()
            .is_some_and(|m| !m.floors.is_empty());
    if !grounded && !carries {
        return;
    }
    // Scripted steps construct their mesh from the live actors. Sample the
    // support at the platform's previous transform before carrying its riders.
    let live;
    let walkmesh = if bodies.is_some() {
        base
    } else {
        let moving = world.actors.get_mut(&id).unwrap();
        let target = std::mem::replace(&mut moving.position, previous);
        live = base.with_world_actors(world);
        world.actors.get_mut(&id).unwrap().position = target;
        &live
    };
    if !grounded {
        walkmesh.carry_riders(world);
        return;
    }
    let actor = &world.actors[&id];
    let controlled = id == world.controlled_actor;
    let scripted_control = !world.input_enabled;
    let event_paused = world.mapped_input_disabled;
    let grabbing = world.grabbed_block.is_some();
    let mut target = actor.position;
    // Enemy symbols follow navigable surfaces and model barriers. Only
    // ordinary actors clip their steps against character cylinders.
    if !controlled
        && actor.enemy.is_none()
        && !event_paused
        && actor.collidable
        && actor.contact == ActorContact::Cylinder
    {
        let mut clip = |other, position: Point, radius| {
            if other == id || (target[2] - position[2]).abs() > ACTOR_CONTACT_HEIGHT {
                return;
            }
            let mut candidate = previous;
            for axis in 0..2 {
                let start = candidate;
                candidate[axis] = target[axis];
                if body_blocks_step(start, candidate, position, actor.radius + radius) {
                    target[axis] = previous[axis];
                    candidate[axis] = previous[axis];
                }
            }
        };
        if let Some(bodies) = bodies {
            for (&other, body) in bodies {
                if let Some(radius) = body.radius {
                    clip(other, body.position, radius);
                }
            }
        } else {
            for (&other, a) in &world.actors {
                if cylinder(a) {
                    clip(other, a.position, a.radius);
                }
            }
        }
    }
    let actor = world.actors.get_mut(&id).unwrap();
    actor.position = target;
    let position =
        if (controlled && grabbing) || (actor.enemy.is_none() && actor.has_authored_motion()) {
            // Grip and authored steps specify horizontal displacement. Projecting
            // along the ramp normal can make their XY target unreachable.
            walkmesh.resolve_motion(actor.position)
        } else if controlled && (!scripted_control || actor.motion.is_none()) {
            walkmesh
                .resolve_player(previous, actor.position, player_fall, event_paused)
                .or_else(|| {
                    (!scripted_control && !event_paused)
                        .then(|| walkmesh.landing_near(actor.position, actor.radius))
                        .flatten()
                })
        } else if actor.enemy.is_some() {
            walkmesh.resolve_enemy(actor.position, actor.instance)
        } else {
            walkmesh.resolve_actor_motion(actor.position)
        };
    if let Some(autonomy) = &mut actor.autonomy {
        autonomy.resolve_floor(position.is_some());
    }
    actor.position = position.unwrap_or_else(|| {
        if controlled && (scripted_control || event_paused) {
            // Authored approaches can leave the floor at a doorway.
            // Keep their horizontal motion and hold the last height.
            [actor.position[0], actor.position[1], previous[2]]
        } else {
            actor.interrupt_motion();
            previous
        }
    });
    if carries {
        walkmesh.carry_riders(world);
    }
}

/// Allow a scripted NPC to separate from an overlapping body.
pub(super) fn body_blocks_step(start: Point, end: Point, obstacle: Point, radius: f32) -> bool {
    let offset = [start[0] - obstacle[0], start[1] - obstacle[1]];
    let distance_squared = |p: Point| (p[0] - obstacle[0]).powi(2) + (p[1] - obstacle[1]).powi(2);
    distance_squared(end) < radius * radius
        && (distance_squared(start) >= radius * radius
            || (end[0] - start[0]) * offset[0] + (end[1] - start[1]) * offset[1] < 0.)
}

/// Motion retained between player-controlled field updates.
#[derive(Clone, Default)]
pub(super) struct PlayerMovement {
    instance: Option<u64>,
    position: [f32; 2],
    velocity: [f32; 2],
    blocked_updates: u8,
    pub(super) conversation_facing: Option<(i32, f32, f32)>,
}

impl PlayerMovement {
    fn velocity(&self, actor: &Actor) -> [f32; 2] {
        if self.instance == Some(actor.instance) && self.position == actor.position[..2] {
            self.velocity
        } else {
            // Actor replacement and authored repositioning discard old momentum.
            [0.; 2]
        }
    }

    pub(super) fn sliding(&self, actor: &Actor) -> bool {
        actor.ground_attributes & SLIDING_SURFACE != 0 && self.velocity(actor) != [0.; 2]
    }

    /// Advance the input pose before actors move. The resolver applies the
    /// accepted destination when the controlled actor gets its turn.
    pub(super) fn prepare(
        &mut self,
        events: &mut EventRuntime,
        walkmesh: &WalkMesh,
        input: Option<FieldInput>,
        falling: bool,
        interaction_target: Option<i32>,
    ) -> anyhow::Result<Option<Destination>> {
        let world = &events.world;
        let id = world.controlled_actor;
        let Some(actor) = super::player(world) else {
            return Ok(None);
        };
        // Any live, non-walking update interrupts pressure on a body.
        if (input.is_none() || falling) && actor.collidable && !world.mapped_input_disabled {
            self.blocked_updates = 0;
        }
        let Some(input) = input else { return Ok(None) };
        let start = actor.position;
        let sliding = !falling
            && walkmesh
                .ground_surface(start)
                .is_some_and(|surface| surface.attributes & SLIDING_SURFACE != 0);
        let (delta, pace) = self.requested_step(world, actor, input, sliding);
        let (target, contact) = if falling {
            (start, None)
        } else {
            self.step(walkmesh, world, actor, delta)
        };
        self.instance = Some(actor.instance);
        self.position = [target[0], target[1]];
        self.velocity = [target[0] - start[0], target[1] - start[1]];
        let heading = (delta != [0.; 2]).then(|| super::movement_heading(delta));
        let actor = events.world.actors.get_mut(&id).unwrap();
        actor.set_movement_speed(pace);
        // Facing and locomotion follow input, even when a wall blocks
        // part of the step. Apply collision after advancing that intent;
        // a short wall slide is not a completed scripted move.
        let walking = !sliding && heading.is_some();
        actor.set_input_motion(walking.then(|| ActorMotion {
            target: [start[0] + delta[0], start[1] + delta[1], start[2]],
            speed: pace,
        }));
        if walking {
            events.step_field_movement()?;
        }
        if let Some(target) = interaction_target
            && events.interact(target)?
        {
            // Ordinary field conversations turn the selected person
            // toward Lloyd while leaving the player's facing alone.
            let other = events.world.actors.get_mut(&target).unwrap();
            if let Some(autonomy) = &mut other.autonomy {
                autonomy.begin_conversation();
            }
            let previous_heading = other.target_heading;
            other.target_heading = (start[0] - other.position[0])
                .atan2(other.position[1] - start[1])
                .to_degrees()
                .rem_euclid(360.)
                .trunc();
            self.conversation_facing = Some((target, previous_heading, other.target_heading));
        }
        Ok(Some(Destination {
            player: id,
            target,
            heading,
            contact,
        }))
    }
    pub(super) fn restore_conversation(&mut self, world: &mut GameWorld) {
        if world.input_enabled
            && let Some((id, heading, automatic_heading)) = self.conversation_facing.take()
            && let Some(actor) = world.actors.get_mut(&id)
            && actor.target_heading == automatic_heading
        {
            // A script may select its own return heading.
            // Restore the previous target only if the script left ours alone.
            actor.target_heading = heading;
        }
    }

    /// Camera-relative movement before collision, together with the walking pace.
    fn requested_step(
        &self,
        world: &GameWorld,
        actor: &Actor,
        input: FieldInput,
        sliding: bool,
    ) -> ([f32; 2], f32) {
        let mut stick = input
            .direction
            .map(|v| if v.is_finite() { v.clamp(-1., 1.) } else { 0. });
        let length = stick[0].hypot(stick[1]);
        if length > 1. {
            stick = stick.map(|v| v / length);
        }
        // The original field input rotates by a whole-degree camera yaw.
        // Converting the normalized yaw to radians preserves its facing at 359°.
        let [x, y] = camera_forward(world);
        let yaw = -x.atan2(y).to_degrees();
        let angle = ((yaw as i32).rem_euclid(360) as f32).to_radians();
        let forward = [-angle.sin(), angle.cos()];
        if !sliding {
            let scale = world.player_size.movement_scale();
            let mobility = world
                .party
                .as_ref()
                .map_or(1., |party| party.field_movement_multiplier());
            let tilt = length.min(1.);
            let mut pace = 12. * scale * mobility * tilt;
            if !input.run {
                pace = pace.min(resonance_events::stride::MAXIMUM_WALK_SPEED * scale);
            }
            let speed = if tilt > 0. { pace / tilt } else { 0. };
            return (rotate_stick(forward, stick).map(|v| v * speed), pace);
        }
        let previous = self.velocity(actor);
        let velocity = if previous == [0.; 2] {
            // Select pressed stick directions before rotating into the ice grid.
            let pressed = stick.map(|v| f32::from(super::stick_axis(v)));
            rotate_stick(forward, pressed).map(|v| v * SLIDING_SPEED)
        } else {
            previous
        };
        let axis = usize::from(velocity[0].abs() <= velocity[1].abs());
        let mut delta = [0.; 2];
        if velocity[axis] != 0. {
            delta[axis] = velocity[axis].signum() * velocity[axis].abs().max(SLIDING_SPEED);
        }
        (delta, 0.)
    }

    fn step(
        &mut self,
        mesh: &WalkMesh,
        world: &GameWorld,
        player: &Actor,
        requested: [f32; 2],
    ) -> (Point, Option<i32>) {
        const SQUEEZE_DELAY: u8 = 60;
        const MODEL_PROBE_HEIGHT: f32 = 45.;
        let start = player.position;
        let terrain_step = |motion| {
            mesh.move_by(start, motion, world.player_size.floor_clearance(), |p| {
                mesh.blocked(
                    [p[0], p[1], p[2] + MODEL_PROBE_HEIGHT],
                    CollisionQuery::Player,
                    player.instance,
                )
            })
        };
        let mut motion = requested;
        let mut eased = false;
        let mut contact = None;
        if !player.collidable {
            return (terrain_step(requested), None);
        }
        if motion != [0.; 2] && player.contact == ActorContact::Cylinder {
            let mut nearby: Vec<_> = world
                .actors
                .iter()
                .filter(|&(&id, other)| {
                    let radius = player.radius + other.radius;
                    id != world.controlled_actor
                        && cylinder(other)
                        && (start[2] - other.position[2]).abs() <= ACTOR_CONTACT_HEIGHT
                        && (start[0] - other.position[0]).abs() <= radius + requested[0].abs()
                        && (start[1] - other.position[1]).abs() <= radius + requested[1].abs()
                })
                .collect();
            nearby.sort_by_key(|(_, other)| other.update_order());
            for (&id, other) in nearby {
                if motion == [0.; 2] {
                    break;
                }
                let radius = player.radius + other.radius;
                let incoming = motion;
                let (clipped, hit) = clip_cylinder(start, incoming, other.position, radius);
                if !hit {
                    continue;
                }
                if contact.is_none() && other.contact_event {
                    // An attempted touch still needs a supported approach to the actor.
                    let reachable = terrain_step(incoming);
                    let step = [reachable[0] - start[0], reachable[1] - start[1]];
                    if clip_cylinder(start, step, other.position, radius).1 {
                        contact = Some(id);
                    }
                }
                let approach = (start[0] - other.position[0])
                    .mul_add(incoming[0], (start[1] - other.position[1]) * incoming[1]);
                motion = if self.blocked_updates >= SQUEEZE_DELAY && approach > -600. {
                    eased = true;
                    clip_cylinder(
                        start,
                        incoming,
                        other.position,
                        other.radius + player.radius * 0.5,
                    )
                    .0
                } else {
                    clipped
                };
            }
        }
        // Only a stop caused by bodies counts toward the delay. The floor and
        // model probes below may still remove an otherwise permitted component.
        if requested != [0.; 2] && motion == [0.; 2] {
            self.blocked_updates = self.blocked_updates.saturating_add(1);
        } else if !eased {
            self.blocked_updates = 0;
        }
        (terrain_step(motion), contact)
    }
}

/// Clip X first, then test Y from the accepted X position.
fn clip_cylinder(start: Point, mut delta: [f32; 2], other: Point, radius: f32) -> ([f32; 2], bool) {
    let inside = |x: f32, y: f32| (x - other[0]).hypot(y - other[1]) < radius;
    let hit_x = inside(start[0] + delta[0], start[1]);
    if hit_x {
        delta[0] = 0.;
    }
    let hit_y = inside(start[0] + delta[0], start[1] + delta[1]);
    if hit_y {
        delta[1] = 0.;
    }
    (delta, hit_x || hit_y)
}

#[cfg(test)]
mod tests {
    use crate::common::scene::Scene;
    use crate::field::{
        FieldSession,
        tests::{run, walking},
    };
    use resonance_content::field::CollisionGroup;
    use resonance_events::Actor;

    fn walking_from(start: [f32; 3], obstacles: &[[f32; 3]]) -> FieldSession {
        let mut field = walking(
            1,
            start,
            &[CollisionGroup {
                surface: 0,
                vertices: vec![
                    [-150., -300., 0.],
                    [300., -300., 0.],
                    [300., 120., 0.],
                    [-70., 120., 0.],
                    [-150., -60., 0.],
                ],
                triangles: vec![[0, 1, 2], [0, 2, 3], [0, 3, 4]],
            }],
        );
        let world = &mut field.events.world;
        for (index, &position) in obstacles.iter().enumerate() {
            let mut obstacle = Actor::new(2, position);
            obstacle.radius = 50.;
            world.insert_actor(100 - index as i32, obstacle);
        }
        field
    }

    fn step(field: &mut FieldSession, motion: [f32; 2]) -> [f32; 3] {
        field.send(run(motion.map(|v| v / 12.)));
        field.actor(1).position
    }

    fn move_relative(
        field: &mut FieldSession,
        id: i32,
        distance: i32,
        pace: &str,
    ) -> anyhow::Result<i32> {
        start_move(
            field,
            id,
            &format!(
                r#"
            actors::move_relative(actor, 0, {distance}, Pace::{pace}, actors::Facing::KeepHeading);
            while actors::is_moving(actor) {{ await field::next_update(); }}
        "#
            ),
        )
    }

    fn start_move(field: &mut FieldSession, id: i32, body: &str) -> anyhow::Result<i32> {
        let mut sources = resonance_script_content::modules();
        sources.insert(
            "walk".into(),
            format!(
                r#"
            script field;
            use game::actors;
            use game::actors::Pace;
            use game::field;
            pub task run(actor: actors::Actor) {{ {body} }}
        "#
            ),
        );
        let actor = field
            .events
            .world
            .authored_actor(id)
            .map_err(anyhow::Error::msg)?;
        field.events.start_authored(
            crate::authored::compile_field("walk", &sources)?,
            "walk::run",
            &[actor.into()],
        )
    }

    #[test]
    fn negative_distance_steps_backwards_for_both_paces() -> anyhow::Result<()> {
        for pace in ["Speed(5)", "Duration(2ticks)"] {
            let mut field = walking_from([0.; 3], &[]);
            let task = move_relative(&mut field, 1, -10, pace)?;
            for y in [0., 5., 10.] {
                assert_eq!(step(&mut field, [0.; 2]), [0., y, 0.], "{pace}");
            }
            assert!(!field.events.is_active(task));
        }
        Ok(())
    }

    #[test]
    fn slope_steps_reach_the_target_and_release_facing_on_input() -> anyhow::Result<()> {
        let mut field = walking_from([0., 0., 100.], &[]);
        field.walkmesh = super::WalkMesh::new(&[CollisionGroup {
            surface: 0,
            vertices: vec![[-100., -100., 0.], [100., -100., 200.], [0., 100., 100.]],
            triangles: vec![[0, 1, 2]],
        }])?;
        let task = start_move(
            &mut field,
            1,
            r#"
            actors::move_relative(actor, 0, -20, Pace::Speed(1), actors::Facing::KeepHeading);
            actors::move_to(actor, 1, 0, 0, Pace::Speed(1));
            while actors::is_moving(actor) { await field::next_update(); }
            actors::move_relative(actor, 0, -20, Pace::Speed(1), actors::Facing::KeepHeading);
        "#,
        )?;
        step(&mut field, [0.; 2]);
        let held = |field: &FieldSession| field.actor(1).appearance.fixed_heading;
        assert!(held(&field).is_none());
        assert_eq!(step(&mut field, [0.; 2]), [1., 0., 101.]);
        assert!(!field.events.is_active(task));
        assert!(held(&field).is_some());
        step(&mut field, [0., -12.]);
        assert!(held(&field).is_none());
        Ok(())
    }

    #[test]
    fn a_blocked_npc_releases_its_facing_and_waiting_script() -> anyhow::Result<()> {
        // The first step hits the floor edge or the stationary player's cylinder.
        for start in [[0., 120., 0.], [0., -92., 0.]] {
            let mut field = walking_from([0.; 3], &[start]);
            let task = move_relative(&mut field, 100, -20, "Speed(5)")?;
            step(&mut field, [0.; 2]);
            let actor = field.actor(100);
            assert!(actor.appearance.fixed_heading.is_some());
            step(&mut field, [0.; 2]);
            let actor = field.actor(100);
            assert_eq!(actor.position, start);
            assert!(actor.appearance.fixed_heading.is_none());
            assert!(!field.events.is_active(task));
        }
        Ok(())
    }

    #[test]
    fn sustained_glancing_contact_releases_the_player_at_a_floor_edge() {
        let mut field = walking_from([-70., 60., 0.], &[[0.; 3]]);
        // Terrain stops the outward X step. The chest permits the Y component.
        let wedged = step(&mut field, [-8.5, -8.]);
        resonance_content::observe!(wedged[0] => -70., (wedged[1] - 52.).abs() < 0.001);
        for _ in 0..30 {
            assert_eq!(step(&mut field, [-8.5, -8.]), wedged);
        }
        for _ in 0..60 {
            assert_eq!(step(&mut field, [-1., -10.]), wedged);
        }
        assert!((step(&mut field, [-1., -10.])[1] - 42.).abs() < 0.001);
        for _ in 0..16 {
            let [x, y, _] = step(&mut field, [-1., -10.]);
            assert!(x.hypot(y) >= 71.);
        }
        assert!(step(&mut field, [-1., -10.])[1] < -92.);
    }

    #[test]
    fn open_floor_contact_eases_for_a_slow_head_on_approach() {
        let start = [93., 0., 0.];
        let mut field = walking_from(start, &[[0.; 3], [186., 0., 0.]]);
        for _ in 0..70 {
            assert_eq!(step(&mut field, [-12., 0.]), start);
        }
        step(&mut field, [0.; 2]);
        // Switching cylinders preserves the delay, as does pausing collision.
        for dx in [3., -3.] {
            for _ in 0..30 {
                assert_eq!(step(&mut field, [dx, 0.]), start);
            }
        }
        field.events.world.mapped_input_disabled = true;
        field.actor_mut(1).motion = None;
        assert_eq!(step(&mut field, [0.; 2]), start);
        field.events.world.mapped_input_disabled = false;
        assert_eq!(step(&mut field, [-3., 0.]), [90., 0., 0.]);
        for _ in 0..20 {
            assert!(step(&mut field, [-3., 0.])[0] >= 71.);
        }
        let inside = step(&mut field, [-3., 0.]);
        assert!(inside[0] < 74.);

        // A field update with player input locked interrupts the push.
        field.events.world.input_enabled = false;
        field.actor_mut(1).motion = None;
        assert_eq!(step(&mut field, [3., 0.]), inside);
        field.events.world.input_enabled = true;
        for _ in 0..60 {
            assert_eq!(step(&mut field, [3., 0.]), inside);
        }
        assert!(step(&mut field, [3., 0.])[0] > inside[0]);
    }

    #[test]
    fn cylinders_clip_both_axes_in_actor_slot_order_before_floor_clearance() {
        let start = [0., -150., 0.];
        let a = [-74., -94., 0.];
        let b = [96., -150., 0.];
        // B clips X. A only clips Y if it sees that change first.
        resonance_content::observe!(
            step(&mut walking_from(start, &[a, b]), [8., 8.]) => [0., -142., 0.],
            step(&mut walking_from(start, &[b, a]), [8., 8.]) => start,
        );

        // The cylinder clips X and the cliff clips Y. Holding this diagonal
        // cannot move the player or build up the delay for a later push.
        let start = [-70., 90., 0.];
        let mut field = walking_from(start, &[[0., 30., 0.]]);
        for _ in 0..70 {
            assert_eq!(step(&mut field, [0.6, 10.]), start);
        }
        assert_eq!(step(&mut field, [2., -2.]), start);
    }
}
