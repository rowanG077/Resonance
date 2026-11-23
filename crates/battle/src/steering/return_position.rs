use super::*;
use anyhow::Context;

pub(crate) fn initialize(actors: &mut [Actor]) {
    for side in [Side::Party, Side::Enemy] {
        let Some(origin) = actors
            .iter()
            .find(|actor| actor.side == side)
            .map(|actor| actor.position)
        else {
            continue;
        };
        for actor in actors.iter_mut().filter(|actor| actor.side == side) {
            actor.movement.steering.home = actor.position;
            actor.movement.steering.home_offset =
                std::array::from_fn(|i| actor.position[i] - origin[i]);
        }
    }
}

impl Battle {
    /// Mirror party formation destinations around the leader without moving live actors.
    pub fn reverse_party_formation(&mut self) {
        for actor in self
            .actors
            .iter_mut()
            .filter(|actor| actor.side == Side::Party)
        {
            let offset = &mut actor.movement.steering.home_offset;
            offset[0] = -offset[0];
            offset[2] = -offset[2];
        }
    }

    pub(crate) fn remember_idle_home(&mut self, index: usize) {
        let actor = &mut self.actors[index];
        if actor.side == Side::Party && actor.control_slot == crate::ControllerPort::One {
            actor.movement.steering.home = actor.position;
        }
    }

    /// Choose a clear formation position; the companion policy owns walk speed and animation.
    pub(crate) fn return_position(&mut self, owner: ActorId) -> Result<bool> {
        let actor = self.actor(owner)?;
        ensure!(
            actor.control == Control::Auto && actor.side == Side::Party,
            "return position requires an automatic companion"
        );
        // Idle companions keep their current spot when the formation point is
        // inside the allowed radius. Post-action return uses formation_home directly.
        let requested = self.requested_formation_home(owner)?;
        let limits = self.companion_policy(owner).map(|p| p.positioning);
        let home = self.clamped_home(owner, requested);
        if let Some(row) = limits
            && (planar_length(requested) <= row.formation_radius
                || self.actor_ids().any(|id| {
                    let other = &self.actors[id.index()];
                    let cells = other.movement.steering.positioning_radius;
                    id != owner
                        && other.available()
                        && self.activity(id) != crate::Activity::Approaching
                        && planar_gap(home, other.position)
                            < row.formation_occupancy_unit * (f32::from(cells) + 1.)
                }))
        {
            self.actors[owner.index()].movement.steering.home = actor.position;
            return Ok(false);
        }
        let destination = self.steer_to(owner, home, None)?;
        let arrival = limits.map_or(ARRIVAL_DISTANCE, |row| row.idle_arrival_distance);
        let actor = &mut self.actors[owner.index()];
        actor.movement.steering.home = home;
        if planar_gap(home, actor.position) <= arrival {
            return Ok(false);
        }
        actor.movement.direction =
            planar_direction(destination, actor.position, actor.movement.direction);
        Ok(true)
    }

    pub(crate) fn formation_home(&self, owner: ActorId) -> Result<[f32; 3]> {
        Ok(self.clamped_home(owner, self.requested_formation_home(owner)?))
    }

    fn clamped_home(&self, owner: ActorId, home: [f32; 3]) -> [f32; 3] {
        if let Some(policy) = self.companion_policy(owner) {
            clamp_arena(home, policy.positioning.formation_radius)
        } else {
            recovery_position::select(&self.actors, owner, home)
                .unwrap_or(self.actors[owner.index()].position)
        }
    }

    fn requested_formation_home(&self, owner: ActorId) -> Result<[f32; 3]> {
        let actor = self.actor(owner)?;
        let leader = self
            .actors
            .iter()
            .filter(|other| other.side == actor.side)
            .min_by_key(|other| match other.side {
                Side::Party => other.control_slot.index(),
                Side::Enemy => 0,
            })
            .context("missing formation leader")?;
        Ok(std::array::from_fn(|i| {
            leader.movement.steering.home[i] + actor.movement.steering.home_offset[i]
        }))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::tests::{actor, prepared};

    fn battle() -> Battle {
        let mut leader = actor(Side::Party);
        leader.position = [-200., 0., 200.];
        let mut owner = actor(Side::Party);
        owner.control = Control::Auto;
        owner.position = [-400., 0., 0.];
        let mut enemy = actor(Side::Enemy);
        enemy.position = [500., 0., 0.];
        let mut second_enemy = enemy.clone();
        second_enemy.position = [600., 0., 100.];
        prepared(vec![leader, owner, enemy, second_enemy], 1)
            .finish()
            .unwrap()
    }

    #[test]
    fn formation_offset_follows_the_leaders_idle_home() -> Result<()> {
        let mut battle = battle();
        battle.actors[0].position = [200., 0., 300.];
        battle.remember_idle_home(0);
        assert_eq!(battle.formation_home(ActorId(1))?, [0., 0., 100.]);
        battle.reverse_party_formation();
        assert_eq!(battle.formation_home(ActorId(1))?, [400., 0., 500.]);
        assert_eq!(
            battle.actors[3].movement.steering.home_offset,
            [100., 0., 100.]
        );
        battle.reverse_party_formation();
        assert!(battle.return_position(ActorId(1))?);
        assert!(battle.actors[1].movement.direction[0] > 0.);
        battle.actors[1].position = [0., 0., 100.];
        assert!(!battle.return_position(ActorId(1))?);
        Ok(())
    }

    #[test]
    fn formation_destination_stays_inside_arena_without_changing_the_offset() -> Result<()> {
        let mut battle = battle();
        let offset = battle.actors[1].movement.steering.home_offset;
        battle.actors[0].movement.steering.home = [-1000., 0., 500.];
        let home = battle.formation_home(ActorId(1))?;
        assert!(planar_length(home) < ARENA_RADIUS);
        assert_eq!(battle.actors[1].movement.steering.home_offset, offset);
        assert!(battle.return_position(ActorId(1))?);
        Ok(())
    }
}
