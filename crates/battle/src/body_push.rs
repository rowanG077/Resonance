//! Bounded planar separation of overlapping actor bodies.
use crate::{ActorId, Battle};

/// Extra clearance after a moving body remains deeply overlapped.
const MOVING_BODY_CLEARANCE: f32 = 6.;

struct CollisionBody {
    actor: ActorId,
    points: Vec<([f32; 3], f32)>,
    half_height: f32,
    center: [f32; 3],
    step: f32,
}

impl Battle {
    pub(crate) fn bypasses_body_collision(&self, actor: ActorId) -> bool {
        self.is_captured(actor) || self.runtime[actor].body_bypass
    }

    pub(crate) fn push_bodies(
        &mut self,
        previous_positions: &[[f32; 3]],
        steps: &[f32],
        placements: &[Option<resonance_content::animation::Matrix>],
    ) {
        let mut bodies: Vec<_> = self
            .actor_ids()
            .filter_map(|id| {
                let i = id.index();
                let actor = &self.actors[i];
                if !actor.available()
                    || !self.unison.includes_body(id)
                    || self.bypasses_body_collision(id)
                {
                    return None;
                }
                let entry = self.unison.entry_body(id);
                let prepared = self.models.as_ref().and_then(|models| {
                    let placement = match entry {
                        Some(body) => crate::model::world_at(actor, body.position),
                        None => (*placements.get(i)?)?,
                    };
                    models.body_collision_points(id, placement)
                });
                let (points, half_height) = match prepared {
                    Some(points) => (points, 0.),
                    None => {
                        let collider = actor.body.collider?;
                        let root = entry.map_or(previous_positions[i], |body| body.position);
                        let point = (actor.body.center(root), actor.body_radius());
                        (vec![point], collider.half_height * actor.body.scale)
                    }
                };
                Some(CollisionBody {
                    actor: id,
                    points,
                    half_height,
                    center: entry.map_or(self.actor_start_centers[i], |body| body.previous_center),
                    step: steps[i],
                })
            })
            .collect();
        // Each body marker resolves against the first opposing marker it touches.
        // Corrections affect the remaining marker visits in this same update.
        for moving in 0..bodies.len() {
            self.push_body(moving, true, &mut bodies, previous_positions);
        }
    }

    fn push_body(
        &mut self,
        moving: usize,
        retry: bool,
        bodies: &mut [CollisionBody],
        previous: &[[f32; 3]],
    ) {
        let id = bodies[moving].actor;
        let step = bodies[moving].step;
        if step.abs() <= f32::EPSILON {
            return;
        }
        let leader = self.preferred_party_leader();
        let a = &self.actors[id];
        let priority = leader == Some(id) && a.control != crate::Control::Auto
            || leader.and_then(|actor| self.target(actor)) == Some(id);
        for other in 0..bodies.len() {
            if moving == other {
                continue;
            }
            let a = &self.actors[id];
            let b = &self.actors[bodies[other].actor.index()];
            let sa = &a.movement.steering;
            let sb = &b.movement.steering;
            let allied = a.side == b.side;
            if sb.push_obstacle_disabled
                || allied
                    && ((sa.passes_allied_obstacles && sb.passable_for_allies)
                        || (sb.passes_allied_obstacles && sa.passable_for_allies))
            {
                continue;
            }
            let (recipient, opposite) = if allied && priority {
                (other, moving)
            } else {
                (moving, other)
            };
            let i = bodies[recipient].actor.index();
            if self.actors[i].movement.steering.push_immovable {
                continue;
            }
            let direction = planar_direction(bodies[moving].center, bodies[other].center);
            for marker in 0..bodies[moving].points.len() {
                let body = &bodies[moving];
                let Some(depth) = overlap(body.points[marker], body.half_height, &bodies[other])
                else {
                    continue;
                };
                let mut correction = if step < 0.5 {
                    step
                } else if depth > f64::from(step) {
                    step + MOVING_BODY_CLEARANCE
                } else {
                    depth as f32
                };
                if (self.actors[id].movement.forward < 0.) != (recipient == moving) {
                    correction = -correction;
                }
                // Keep separation geometry independent of arena-constrained roots.
                let translate = |point: &mut [f32; 3]| {
                    point[0] += direction[0] * correction;
                    point[2] += direction[1] * correction;
                };
                translate(&mut self.actors[i].position);
                for (point, _) in &mut bodies[recipient].points {
                    translate(point);
                }
                self.constrain_actor(i, Some(previous[i]));
                if retry
                    && self.actors[i].movement.steering.arena_contact() != crate::ArenaContact::None
                {
                    // Give the other body one chance to resolve a blocked separation.
                    self.push_body(opposite, false, bodies, previous);
                }
            }
        }
    }
}

fn overlap(
    (point, radius): ([f32; 3], f32),
    half_height: f32,
    other: &CollisionBody,
) -> Option<f64> {
    other.points.iter().find_map(|&(center, other_radius)| {
        let reach = f64::from(radius) + f64::from(other_radius);
        let vertical = ((point[1] - center[1]).abs() - half_height - other.half_height).max(0.);
        // Preserve depth until the movement-clearance branch has been selected.
        let distance = crate::distance::planar_gap64(center, point);
        (f64::from(vertical) <= reach && distance <= reach).then_some(reach - distance)
    })
}

fn planar_direction(a: [f32; 3], b: [f32; 3]) -> [f32; 2] {
    let delta = [b[0] - a[0], b[2] - a[2]];
    let distance = delta[0].hypot(delta[1]);
    if distance > f32::EPSILON {
        delta.map(|v| v / distance)
    } else {
        [1., 0.]
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::tests::scenario::commands;
    use crate::{
        Activity::{Idle, Recovering},
        Actor, ActorAvailability, Body,
        Side::{self, Enemy, Party},
        model::tests::{linear_track, secondary_chain},
        tests::{
            model_definition, models, prepare_actors, prepared,
            scenario::Step::{Pause, Start, Tick, Wait},
        },
    };
    use resonance_content::scenarios;

    fn body_actor(side: Side, position: [f32; 3]) -> Actor {
        let mut a = crate::tests::actor(side).at(position);
        a.body = Body {
            collider: Some(crate::Collider::sphere(60.)),
            ..Default::default()
        };
        a
    }

    fn pair(a: f32, b: f32) -> [Actor; 2] {
        [
            body_actor(Party, [a, 0., 0.]),
            body_actor(Enemy, [b, 0., 0.]),
        ]
    }

    fn arena<const N: usize>(actors: [Actor; N]) -> Battle {
        prepare_actors(actors, 1)
            .with_arena_boundary()
            .finish()
            .unwrap()
    }

    fn markers(other: [f32; 3], mut moving: crate::ModelDefinition, radii: &[f32]) -> Battle {
        let mut battle = arena([body_actor(Party, [0.; 3]), body_actor(Enemy, other)]);
        let mut fixed = model_definition(2, [(0, 10.)]);
        let sphere = |radius| crate::BodySphere { bone: 0, radius };
        moving
            .body_spheres
            .extend(radii.iter().copied().map(sphere));
        fixed.body_spheres.push(sphere(70.));
        let defs = [moving, fixed].map(|m| Some(m.into()));
        battle.set_models(models(battle.actors(), defs).unwrap());
        battle
    }

    const OWNER: ActorId = ActorId(0);
    const OTHER: ActorId = ActorId(1);

    fn gap(b: &Battle) -> f32 {
        crate::distance::planar_gap(b.actors[OWNER].position, b.actors[OTHER].position)
    }

    fn push<const N: usize>(
        b: &mut Battle,
        from: [[f32; 3]; N],
        speeds: [f32; N],
    ) -> [[f32; 3]; N] {
        assert_eq!(b.actors.len(), N);
        b.push_bodies(&from, &speeds, &[]);
        std::array::from_fn(|i| b.actors[i].position)
    }

    #[test]
    fn completed_body_markers_correct_only_the_moving_actor() -> anyhow::Result<()> {
        use resonance_content::animation::transform_point;
        for (step, root_lateral, marker_gap, marker_lateral, correction) in [
            (0_f32, 0_f32, 50., 0., 0.),
            (5., 0., 50., 0., 22.),
            (5., 4., 50., 0., 22.),
            (5., 0., -50., 0., 22.),
            (5., 0., 50., 30., 22.),
            (15., 0., 50., 0., 42.),
            (5., 0., 119., 0., 11.),
            (5., 0., 129., 0., 1.),
            (-5., 0., 50., 0., 10.),
        ] {
            let other = [250. + marker_gap, 0., 0.];
            let mut moving = model_definition(1, [(0, 10.)]);
            moving.skeleton.bones[0].bind.translation = [250., marker_lateral, 90.];
            let mut battle = markers(other, moving, &[60., 50.]);
            let placements = battle.models.as_ref().unwrap().body_placements();
            let root_x = -(step * step - root_lateral * root_lateral).sqrt();
            battle.actors[0].position = [root_x, 0., root_lateral];
            battle.actors[0].movement.forward = step;
            battle.push_bodies(&[[0.; 3], other], &[step, 0.], &placements);
            resonance_content::observe!(
                battle.actors[0].position => [root_x - correction, 0., root_lateral],
                battle.actors[1].position => other,
            );
        }
        // An animated marker reaches a shallow overlap this update. Its owner
        // also moves, so using either the old pose or the new root gives a
        // different correction.
        let mut moving = model_definition(1, [(0, 10.)]);
        moving.initial.rate = 0.;
        for parent in [0, 1] {
            moving.add_bone(&format!("chain-{parent}"), parent, [0., 0., 10.]);
        }
        let mut chain = secondary_chain([1, 2], 0., 0.);
        chain.attraction = 1.;
        chain.preserve_rotation = true;
        moving.secondary_motion.push(chain);
        let track = linear_track(0, 10., [[0.; 3], [140., 0., 0.]]);
        moving.clip_mut(0).tracks.push(track);
        let mut battle = markers([140., 0., 0.], moving, &[60.]);
        battle.actors[0].movement.forward = 5.;
        battle.actors[0].movement.direction = [1., 0., 0.];
        battle
            .model_requests
            .push(crate::ModelRequest::AnimationRate {
                actor: ActorId(0),
                rate: 1.,
            });
        let mut frame = battle.idle()?;
        assert_eq!(battle.actors[0].position, [1., 0., 0.]);
        battle.advance_models(&mut frame, crate::BattleClock::Running, true)?;
        // Contacts use the corrected root. Display uses the pre-movement root.
        let model = &frame.models[0];
        let chain_root = transform_point(model.world, transform_point(model.bones[1], [0.; 3]));
        resonance_content::observe!(
            model.frame => 1., model.world[3][0] => 0., (chain_root[0] - 14.).abs() < 0.0001
        );
        Ok(())
    }

    const LEFT: [f32; 3] = [0.; 3];
    const RIGHT: [f32; 3] = [50., 0., 0.];
    const INWARD: [[f32; 3]; 2] = [[5., 0., 0.], [45., 0., 0.]];

    #[derive(Debug)]
    enum Obstacle {
        Passable,
        Petrified,
        Defeated,
        Immovable,
    }
    use Obstacle::*;

    scenarios! {
        separated_or_vertically_clear_bodies_stay_put(
            b = arena([body_actor(Party, LEFT), body_actor(Enemy, other)]);
            other in [[150., 0., 0.], [0., 150., 0.]]
        ) {
            {} => [push(b, [INWARD[0], other], [5., 0.]) => [LEFT, other]];
        }
        immovable_and_non_obstacle_traits_assign_the_correction(
            @owned mut fixed = body_actor(Party, LEFT); immovable in [true, false]
        ) {
            {
                fixed.movement.steering.push_immovable = immovable;
                fixed.movement.steering.push_obstacle_disabled = !immovable;
                let mut b = arena([fixed, body_actor(Enemy, RIGHT)]);
                let [left, right] = push(&mut b, INWARD, [5.; 2]);
            } => [if immovable { left == LEFT } else { right == RIGHT }];
            {
                // Controlled fighters and their targets keep their line through allies.
                let positions = [[-1000., 0., 0.], LEFT, RIGHT];
                let cases = [(Party, 1, 0, 2), (Enemy, 0, 1, 2), (Party, 0, 0, 1)];
                for (side, player, selected, displaced) in cases {
                    let mut b = arena([
                        body_actor(Party, positions[0]), body_actor(side, LEFT), body_actor(side, RIGHT),
                    ]);
                    for actor in &mut b.actors {
                        actor.control = crate::Control::Auto;
                    }
                    b.actors[player].control = crate::Control::Manual;
                    b.runtime[player].target = ActorId(selected);
                    b.actors[1].movement.forward = 5.;
                    b.actors[displaced].movement.steering.push_immovable = immovable;
                    let mut expected = positions;
                    if !immovable {
                        expected[displaced][0] += if displaced == 2 { 11. } else { -11. };
                    }
                    assert_eq!(push(&mut b, positions, [0., 5., 0.]), expected, "{side:?} {player}");
                }
            } => [gap(&b) => 61.];
        }
        passable_allies_and_unavailable_bodies_do_not_separate(
            @owned (mut a, mut b) = (body_actor(Party, LEFT), body_actor(Party, RIGHT));
            case in [Passable, Petrified, Defeated, Immovable]
        ) {
            {
                match case {
                    Passable => {
                        a.movement.steering.passes_allied_obstacles = true;
                        b.movement.steering.passable_for_allies = true;
                    }
                    Petrified => b.availability = ActorAvailability::Petrified,
                    Defeated => b.availability = ActorAvailability::Dead,
                    Immovable => {
                        a.movement.steering.push_immovable = true;
                        b.movement.steering.push_immovable = true;
                    }
                }
            } => [push(&mut arena([a,b]), INWARD, [5.; 2]) => [LEFT, RIGHT]];
        }
        moving_overlap_correction_respects_arena_boundary(b = arena(pair(840., 880.))) {
            {
                b.runtime[OWNER].target = OTHER;
                let [left, right] = push(b, [[845., 0., 0.], [875., 0., 0.]], [5.; 2]);
            } => [
                left[0] < 840., right => [875., 0., 0.],
                b.actors[OTHER].movement.steering.arena_contact() => crate::ArenaContact::Blocked,
                left[0].hypot(left[2]) <= 850., right[0].hypot(right[2]) <= 885.,
            ];
            {
                // A deep blocked overlap gives the other body one follow-up visit.
                let blocked = |x| {
                    let mut b = arena(pair(-860., x));
                    b.runtime[OWNER].target = OTHER;
                    b.actors[OWNER].movement.forward = 8.;
                    b.actors[OTHER].movement.forward = 4.;
                    push(&mut b, [[-860., 0., 0.], [x, 0., 0.]], [8., 4.])
                };
            } => [
                blocked(-742.) => [[-860., 0., 0.], [-742., 0., 0.]],
                blocked(-810.) => [[-860., 0., 0.], [-790., 0., 0.]],
            ];
        }
        body_pass_through_survives_recovery_until_expiry_or_interruption(
            @owned mut setup = prepared(pair(0., 50.), 1);
            (duration, interrupt) in [(0, false), (4, false), (4, true)]
        ) {
            {
                let event = resonance_content::battle_action::Command::PassThrough {
                    enabled: true, duration,
                };
                setup.attack_mut(0).events = vec![(0, event.into())];
                let mut b = setup.finish()?;
                b.play(Start(0, 0, 1))?;
            } => [gap(&b) => 50., b.bypasses_body_collision(OWNER)];
            {
                if !interrupt {
                    // Admission uses the first timer tick.
                    b.trace(
                        [(Wait(2), (Recovering, true)), (Tick, (Idle, duration == 0))],
                        |b, _| (b.activity(OWNER), b.bypasses_body_collision(OWNER)),
                    )?;
                    if duration == 0 {
                        b.idle()?;
                        assert!(b.bypasses_body_collision(OWNER));
                    }
                }
                if interrupt || duration == 0 {
                    b.interrupt_actor(OWNER, &mut Vec::new());
                }
            } => [!b.bypasses_body_collision(OWNER)];
            {
                if interrupt { continue; }
                let previous = [OWNER, OTHER].map(|id| b.actors[id].position);
                b.actors[OWNER].position[0] -= 5.;
                push(&mut b, previous, [5., 0.]);
            } => [gap(&b) => 66.];
        }
    }

    commands! {
        entry_and_stationary_combat_preserve_formation(
            b[OWNER] = prepare_actors(pair(0., 50.), 1).with_entry().finish()?
        ) {
            {} => [b.camera.is_none()];
            {
                use crate::BattlePhase::{Entry, Combat};
                b.trace(std::iter::repeat_n((Pause, (Entry, 50.)), 60), |b, _| (b.phase(), gap(b)))?;
                b.idle_until(60, |b, _| {
                    assert_eq!(gap(b), 50.);
                    b.phase() == Combat
                })?;
            } => [b.phase() => Combat, b.clock => crate::BattleClock::Running];
            {
                b.begin_hurt(OWNER, 100, &mut Vec::new());
                b.actors[OWNER].reaction.direction = [-1., 0., 0.];
                b.actors[OWNER].movement.forward = 2.;
            } Tick [owner] => [gap(b) => 60., owner.movement.forward_step => 2.];
            {
                // A new recoil delays integration while separation retains the previous step.
                let owner = &mut b.actors[OWNER];
                let mut hit = crate::HitRule::default();
                hit.recoil.impulse = [4., 0.];
                hit.recoil_delay = 3;
                owner.reaction.recoil.start(&mut owner.movement, hit, Default::default(), false, false);
            } Pause [owner] => [
                gap(b) => 60., owner.reaction.recoil.delay => 3, owner.movement.forward_step => 2.,
            ];
            {
                for (delay, distance) in [(2, 68.), (1, 76.)] {
                    b.idle()?;
                    let owner = &b.actors[OWNER];
                    resonance_content::observe!(
                        b.activity(OWNER) => crate::Activity::Hurt, owner.reaction.recoil.delay => delay,
                        owner.movement.forward => 0., owner.movement.forward_step => 2., gap(b) => distance
                    );
                }
            } Tick [owner] => [
                owner.reaction.recoil.delay => 0, owner.movement.forward_step => 4.,
                gap(b) => 90., b.actors[OTHER].position => RIGHT,
            ];
            { b.enter_idle(OWNER); }
            Tick [owner] => [b.activity(OWNER) => Idle, owner.movement.forward_step => 0., gap(b) => 90.];
        }
    }
}
