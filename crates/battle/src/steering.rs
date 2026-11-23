//! Automatic obstacle detours and circular arena boundaries.
use crate::{
    Actor, ActorId, Battle, BattleResult,
    Control::{self, Auto, Enemy, Manual, SemiAuto},
    PreparedBattle, Side,
    distance::{self, planar_delta, planar_direction, planar_gap},
};
use anyhow::{Result, ensure};

mod recovery_position;
mod recovery_return;
pub(crate) mod return_position;
pub use recovery_return::RecoveryReturnDefinition;
pub(crate) use recovery_return::ReturnState;

const ARRIVAL_DISTANCE: f32 = 8.;
const ARENA_RADIUS: f32 = 850.;
const ENEMY_ARENA_MARGIN: f32 = 35.;
const ARENA_TARGET_LINE_LIMIT: f32 = 552.5;
const DETOUR_DISTANCE: f32 = 300.;
const DETOUR_CORRIDOR: f32 = 400.;
const DETOUR_MARGIN: f32 = 50.;
const DETOUR_EDGE_RADIUS: f32 = ARENA_RADIUS * 0.75;
const MAX_DETOUR_VISITS: usize = 11;

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum ArenaContact {
    #[default]
    None,
    /// Moved radially toward the arena center.
    Slid,
    /// Rejected the planar step and kept the previous position.
    Blocked,
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub(crate) enum DetourSide {
    #[default]
    Automatic,
    Left,
    Right,
}

#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct Steering {
    /// Radius of this body in the automatic positioning grid.
    pub positioning_radius: u8,
    /// Ignore allied obstacles which also allow this passage.
    pub passes_allied_obstacles: bool,
    pub passable_for_allies: bool,
    pub unrestricted_arena: bool,
    /// Other actors do not push against this body.
    pub push_obstacle_disabled: bool,
    pub push_immovable: bool,
    /// Set by an actor's explicit escape controller.
    pub leaving_arena: bool,
    pub(crate) home: [f32; 3],
    pub(crate) home_offset: [f32; 3],
    pub(crate) side: DetourSide,
    pub(crate) contact: ArenaContact,
}

impl Steering {
    pub fn arena_contact(&self) -> ArenaContact {
        self.contact
    }
}

impl PreparedBattle {
    pub fn with_arena_boundary(mut self) -> Self {
        self.resources.arena_boundary = true;
        self
    }
}

impl Battle {
    /// Admission chooses a stable side around obstacles near the arena edge.
    pub(crate) fn begin_approach_steering(
        &mut self,
        owner: ActorId,
        target: ActorId,
    ) -> Result<()> {
        let side = approach_side(self.actor(owner)?, self.actor(target)?.position);
        let actor = &mut self.actors[owner.index()];
        if actor.control != Enemy {
            actor.movement.steering.home = actor.position;
        }
        actor.movement.steering.side = side;
        Ok(())
    }

    pub(crate) fn steer_approach(
        &self,
        owner: ActorId,
        target: ActorId,
        destination: [f32; 3],
    ) -> Result<[f32; 3]> {
        self.actor(target)?;
        self.steer_to(owner, destination, Some(target))
    }

    fn steer_to(
        &self,
        owner: ActorId,
        destination: [f32; 3],
        target: Option<ActorId>,
    ) -> Result<[f32; 3]> {
        let actor = self.actor(owner)?;
        ensure!(
            destination.iter().all(|v| v.is_finite()),
            "invalid steering destination"
        );
        Ok(if actor.control == Manual {
            destination
        } else {
            self.route(owner, destination, target, false)
        })
    }

    /// Revisit the first obstruction at every waypoint. Attacks visit the party
    /// first, while recovery uses roster order and retains the movement direction
    /// near home. Each controller has its own bound on cyclic detours.
    fn route(
        &self,
        owner: ActorId,
        mut goal: [f32; 3],
        target: Option<ActorId>,
        returning: bool,
    ) -> [f32; 3] {
        let actor = &self.actors[owner.index()];
        let visits = if returning {
            self.actors.len()
        } else {
            MAX_DETOUR_VISITS
        };
        for _ in 0..visits {
            let direction = if returning {
                planar_direction(goal, actor.position, actor.movement.direction)
            } else {
                let delta = planar_delta(goal, actor.position);
                let length = planar_length(delta);
                if length <= f32::EPSILON {
                    break;
                }
                delta.map(|v| v / length)
            };
            let normal = [-direction[2], 0., direction[0]];
            let detour = |side: Option<Side>| {
                self.actor_ids().find_map(|id| {
                    let other = &self.actors[id.index()];
                    if id == owner
                        || Some(id) == target
                        || side.is_some_and(|s| {
                            other.side != s || actor.control == SemiAuto && actor.side == s
                        })
                    {
                        return None;
                    }
                    detour_destination(actor, other, goal, normal)
                })
            };
            let waypoint = if returning {
                detour(None)
            } else {
                detour(Some(Side::Party)).or_else(|| detour(Some(Side::Enemy)))
            };
            let Some(next) = waypoint else {
                break;
            };
            goal = next;
        }
        goal
    }

    /// Apply floor and arena constraints. Placements without a previous
    /// position always slide when outside the arena.
    pub(crate) fn constrain_actor(&mut self, index: usize, previous: Option<[f32; 3]>) {
        let actor = &mut self.actors[index];
        crate::movement::floor(actor);
        let steering = &mut actor.movement.steering;
        steering.contact = ArenaContact::None;
        if !self.prepared.arena_boundary
            || self.terminal.result == Some(BattleResult::Escaped)
            || steering.unrestricted_arena
            || steering.leaving_arena
        {
            return;
        }
        let radius = ARENA_RADIUS
            + if actor.side == Side::Enemy {
                ENEMY_ARENA_MARGIN
            } else {
                0.
            };
        let length = planar_length(actor.position);
        if length <= radius {
            return;
        }
        let previous = previous.filter(|_| self.blocks_arena_slide(index));
        let actor = &mut self.actors[index];
        if let Some(previous) = previous {
            actor.position[0] = previous[0];
            actor.position[2] = previous[2];
            actor.movement.steering.contact = ArenaContact::Blocked;
        } else {
            // The excess is planar, but the correction follows the full
            // direction back to the origin, including height on forced releases.
            let excess = length - radius;
            let direction = distance::normalize(actor.position);
            for (coordinate, component) in actor.position.iter_mut().zip(direction) {
                *coordinate -= excess * component;
            }
            actor.movement.steering.contact = ArenaContact::Slid;
        }
    }

    fn blocks_arena_slide(&self, index: usize) -> bool {
        let actor = &self.actors[index];
        if actor.airborne() {
            return true;
        }
        let Some(leader) = self.preferred_party_leader() else {
            return false;
        };
        let Some(target) = self.target(leader) else {
            return false;
        };
        if target.index() == index || leader.index() != index {
            return target.index() == index;
        }
        let position = self.actors[target.index()].position;
        let direction = distance::normalize(planar_delta(position, actor.position));
        let line_distance = actor.position[0] * direction[2] - actor.position[2] * direction[0];
        line_distance.abs() < ARENA_TARGET_LINE_LIMIT
    }
}

fn detour_destination(
    actor: &Actor,
    obstacle: &Actor,
    destination: [f32; 3],
    normal: [f32; 3],
) -> Option<[f32; 3]> {
    if !obstacle.available()
        || obstacle.movement.fixed_height
        || actor.side == obstacle.side
            && actor.movement.steering.passes_allied_obstacles
            && obstacle.movement.steering.passable_for_allies
    {
        return None;
    }
    let relative = planar_delta(obstacle.position, actor.position);
    let across = distance::dot(relative, normal);
    let in_bounds = [0, 2].into_iter().all(|axis| {
        (actor.position[axis].min(destination[axis]) - DETOUR_MARGIN
            ..=actor.position[axis].max(destination[axis]) + DETOUR_MARGIN)
            .contains(&obstacle.position[axis])
    });
    if !(across.abs() < DETOUR_CORRIDOR && in_bounds) {
        return None;
    }
    let side = match actor.movement.steering.side {
        DetourSide::Left => 1.,
        DetourSide::Right => -1.,
        DetourSide::Automatic if across <= 0. => 1.,
        DetourSide::Automatic => -1.,
    };
    Some(std::array::from_fn(|axis| {
        obstacle.position[axis] + normal[axis] * DETOUR_DISTANCE * side
    }))
}

fn approach_side(actor: &Actor, target: [f32; 3]) -> DetourSide {
    if actor.control == Control::SemiAuto || planar_length(actor.position) < DETOUR_EDGE_RADIUS {
        return DetourSide::Automatic;
    }
    let normal = [
        actor.position[2] - target[2],
        0.,
        target[0] - actor.position[0],
    ];
    let outward = distance::dot(actor.position, normal);
    if outward < 0. {
        DetourSide::Left
    } else {
        DetourSide::Right
    }
}

fn planar_length([x, _, z]: [f32; 3]) -> f32 {
    distance::length([x, 0., z])
}
fn clamp_arena([x, _, z]: [f32; 3], radius: f32) -> [f32; 3] {
    let point = [x, 0., z];
    let len = planar_length(point);
    if len > radius {
        point.map(|v| v * radius / len)
    } else {
        point
    }
}

#[cfg(test)]
mod tests;
