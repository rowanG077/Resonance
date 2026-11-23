//! Each thrown weapon travels out, returns to its owner, and hits each target once.
use crate::{ActionId, ActorId, HitRule};
use crate::{
    WeaponSlot,
    action::{finite, positive},
};
use anyhow::{Result, ensure};
use glam::Vec3;
use std::sync::Arc;

#[derive(Debug, Clone)]
pub struct WeaponFlightDefinition {
    pub slot: WeaponSlot,
    /// Actor-local fallback for encounters without a weapon attachment.
    pub origin: [f32; 3],
    pub outbound_ticks: u32,
    pub speed: f32,
    pub return_speed: f32,
    pub direction_y: f32,
    pub hit: HitRule,
    /// Half-extent of the weapon's contact box along each world axis.
    pub radius: f32,
}

impl WeaponFlightDefinition {
    pub(crate) fn validate(&self) -> Result<()> {
        self.hit.reaction.validate()?;
        ensure!(
            self.slot.is_primary()
                && finite(self.origin)
                && positive(self.speed)
                && positive(self.return_speed)
                && self.direction_y.is_finite()
                && positive(self.radius),
            "invalid detached weapon flight"
        );
        Ok(())
    }
}

state_record! {
    #[derive(Clone)]
    pub(crate) struct Flight {
        fn new(
            definition: Arc<WeaponFlightDefinition>,
            action: ActionId,
            actor: &crate::Actor,
        ) -> Self {
            let [x, _, z] = actor.facing_direction;
            let fallback_hand = actor.local_point(definition.origin);
        }

        pub action: ActionId = action,
        pub position: [f32; 3] = fallback_hand,
        pub attack_power: u16 = actor.attack_power,
        pub direction: [f32; 3] = crate::distance::normalize([x, definition.direction_y, z]),
        pub(crate) shown: Option<WeaponFlightFrame>,
        fallback_hand: [f32; 3] = fallback_hand,
        age: u32,
        speed: f32 = definition.speed,
        unspent_return_distance: f64,
        pub caught: bool,
        struck: crate::ActorSet,
        pub definition: Arc<WeaponFlightDefinition> = definition,
    }
}

impl Flight {
    fn step(&mut self, anchor: [f32; 3]) -> Result<()> {
        ensure!(finite(anchor), "invalid weapon return point");
        // A small horizontal offset keeps the return turn defined even when the
        // hand lies directly behind the outbound flight.
        let mut reachable_hand = Vec3::from_array(anchor);
        reachable_hand.y = reachable_hand.y.max(5.1);
        let turn_offset = 0.1 * self.definition.return_speed.min(1.);
        let target = reachable_hand + Vec3::new(turn_offset, 0., turn_offset);
        // The release row is visited before the actor's current pose is sampled.
        if self.age == 0 {
            self.position = anchor;
            if self.definition.outbound_ticks == 0 {
                self.caught = true;
                return Ok(());
            }
        }
        let returning = self.age >= self.definition.outbound_ticks;
        self.age = self.age.saturating_add(1);
        if returning {
            self.speed =
                (self.speed + self.definition.return_speed * 0.1).min(self.definition.return_speed);
            let position = Vec3::from_array(self.position);
            let magnitude = position.abs().max(reachable_hand.abs()).max_element();
            if self.speed <= magnitude * f32::EPSILON {
                self.return_at_world_precision(position, reachable_hand);
                return Ok(());
            }
            self.unspent_return_distance = 0.;
            let mut offset = target - position;
            let heading = Vec3::from_array(self.direction);
            // A level diagonal throw can line up exactly with the horizontal
            // hand offset. Give that reversal a side on which to turn.
            if heading.dot(offset) < 0. && heading.cross(offset).length_squared() < f32::EPSILON {
                offset += Vec3::new(heading.z, 0., -heading.x) * turn_offset;
            }
            // Measure the turn in return updates so faster authored weapons
            // also tighten their turn before they can settle into an orbit.
            let updates_to_hand = offset.length() / self.definition.return_speed;
            let blend = if updates_to_hand <= 8. {
                0.35 + (8. - updates_to_hand) * 0.025
            } else {
                0.25
            };
            self.direction = crate::projectile::steer_toward(
                self.direction,
                offset.to_array(),
                blend,
                self.definition.return_speed.min(0.1),
            );
        }
        let position = Vec3::from_array(self.position);
        let mut next = position + Vec3::from_array(self.direction) * self.speed;
        next.y = next.y.max(5.1);
        self.position = next.to_array();
        self.caught = returning && next.distance(target) <= self.speed;
        ensure!(finite(self.position), "detached weapon transform overflow");
        Ok(())
    }

    // At this scale a curved step can round away on one world axis indefinitely.
    // Aim at the actual hand and retain the distance until a step changes the position.
    fn return_at_world_precision(&mut self, position: Vec3, hand: Vec3) {
        let coordinates = position.to_array().map(f64::from);
        let delta: [f64; 3] = std::array::from_fn(|i| f64::from(hand[i]) - coordinates[i]);
        let distance = delta[0].hypot(delta[1]).hypot(delta[2]);
        let step = self.unspent_return_distance + f64::from(self.speed);
        if distance <= step {
            self.position = hand.to_array();
            self.caught = true;
            return;
        }
        let direction = delta.map(|d| d / distance);
        self.direction = direction.map(|d| d as f32);
        let next = std::array::from_fn(|i| (coordinates[i] + direction[i] * step) as f32);
        self.unspent_return_distance = if next == self.position { step } else { 0. };
        self.position = next;
    }

    pub fn can_hit(&self, target: ActorId) -> bool {
        !self.struck.contains(target)
    }
    pub fn hit(&mut self, target: ActorId) {
        self.struck.insert(target);
    }
}

impl crate::Battle {
    pub(crate) fn sample_weapon_return_hands(&mut self) {
        for (&(owner, _), flight) in &mut self.weapon_flights {
            // Release already sampled its origin. Returning without an attachment
            // uses the same pre-movement placement as a modeled hand.
            if flight.age > 0 && flight.age >= flight.definition.outbound_ticks {
                flight.fallback_hand =
                    self.actors[owner.index()].local_point(flight.definition.origin);
            }
        }
    }

    pub(crate) fn retire_weapon_flight(&mut self, owner: ActorId, slot: WeaponSlot) {
        self.weapon_flights.remove(&(owner, slot));
    }

    pub(crate) fn retire_weapon_flights(&mut self) {
        self.weapon_flights.clear();
    }

    pub(crate) fn throw_weapon(
        &mut self,
        owner: ActorId,
        action: ActionId,
        definition: Arc<WeaponFlightDefinition>,
    ) {
        let key = (owner, definition.slot);
        // A consumed launch row never replaces an already detached slot.
        if self
            .weapon_flights
            .get(&key)
            .is_some_and(|flight| !flight.caught)
        {
            return;
        }
        let actor = &self.actors[owner.index()];
        let flight = Flight::new(definition, action, actor);
        self.weapon_flights.insert(key, flight);
    }

    pub(crate) fn advance_weapon_flights(
        &mut self,
        owner: ActorId,
        placement: Option<resonance_content::animation::Matrix>,
        contacts: &mut crate::contact::Contacts,
        cues: &mut Vec<crate::Cue>,
    ) -> Result<()> {
        for slot in WeaponSlot::PRIMARY {
            let key = (owner, slot);
            let Some(flight) = self.weapon_flights.get_mut(&key) else {
                continue;
            };
            if flight.caught {
                self.weapon_flights.remove(&key);
                continue;
            }
            // Drawing can still consume the outstanding step on the first frozen update.
            flight.shown = (flight.age > 0).then_some(WeaponFlightFrame {
                owner,
                slot,
                position: flight.position,
                direction: flight.direction,
            });
            if self.hourglass_actors.contains(owner) {
                continue;
            }
            let hand = self
                .models
                .as_ref()
                .and_then(|models| models.weapon_hand(owner, slot, placement))
                .unwrap_or(flight.fallback_hand);
            let result = flight.step(hand).and_then(|()| {
                // Keep sampling through the catch and the following hand motion.
                cues.push(crate::Cue::WeaponTrail {
                    actor: owner,
                    slot,
                    duration: crate::WeaponTrailDuration::RefreshAfterCountdown(30),
                });
                contacts.weapon(owner, flight)
            });
            if let Err(error) = result {
                self.simulation_fault(
                    &format!("battle actor {} weapon {slot:?}", owner.index()),
                    error,
                )?;
                self.retire_weapon_flight(owner, slot);
            }
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests;

/// Native flight placement; the scene supplies any available weapon artwork.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct WeaponFlightFrame {
    pub owner: ActorId,
    pub slot: WeaponSlot,
    pub position: [f32; 3],
    pub direction: [f32; 3],
}
