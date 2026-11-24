//! Actor movement, gravity, and braking.
use crate::{
    Activity, Actor, ActorId, Battle, Cue, PreparedBattle,
    conditions::{Condition, ConditionSet},
};
use anyhow::{Context, Result, ensure};

pub(crate) const RUN_ACCELERATION: f32 = 0.5;
pub(crate) const GROUND_TOLERANCE: f32 = 0.1;
pub(crate) const GRAVITY: f32 = -1.;
const STOP_SPEED: f32 = 0.55;

/// Ordinary floating actors settle before selecting another action. Bobbing
/// uses the shared actor-common clock, independently of action and motion clocks.
#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct Hover {
    settled: bool,
    phase: u16,
    bobbing: bool,
}

#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct Floor {
    armed: bool,
    landing: Option<[f32; 3]>,
}

/// Actor-local motion, independent of action and animation clocks. Loading supplies
/// profile flags and initial coefficients; actions change speed and direction.
#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct Movement {
    pub locomotion: crate::control::Locomotion,
    pub direction: [f32; 3],
    /// Direction toward the current opponent, independent of movement and desired facing.
    pub target_direction: [f32; 3],
    pub forward: f32,
    /// Signed distance from the last integration, retained while its controller is suspended.
    /// Body separation uses this distance before acceleration and braking.
    pub(crate) forward_step: f32,
    pub vertical: f32,
    pub acceleration: f32,
    pub gravity: f32,
    pub braking: f32,
    pub flying: bool,
    pub fixed_height: bool,
    /// Preserve facing; enemies also begin selected actions without approaching their target.
    pub turning_disabled: bool,
    /// Heading at the start of an unfinished player ground turn.
    pub(crate) ground_turn_origin: Option<f32>,
    pub hover_height: f32,
    pub hover: Hover,
    pub floor: Floor,
    /// Attack classification retained through the final landing contacts.
    pub airborne_action: bool,
    pub steering: crate::Steering,
}

/// Recorded motion at an idle input boundary, independent of fixture warm-up.
#[cfg(feature = "test-support")]
#[derive(Debug, Clone, Copy, serde::Serialize, serde::Deserialize)]
pub struct FixtureMotion {
    position: [f32; 3],
    heading: f32,
    facing_direction: [f32; 3],
    movement_direction: [f32; 3],
    target_direction: [f32; 3],
    forward: f32,
    forward_step: f32,
    vertical: f32,
    acceleration: f32,
    gravity: f32,
    hover_settled: bool,
    hover_phase: u16,
    floor_armed: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    ground_turn_origin: Option<f32>,
}

#[cfg(feature = "test-support")]
impl FixtureMotion {
    pub fn observe(actor: &Actor) -> Self {
        let motion = &actor.movement;
        Self {
            position: actor.position,
            heading: actor.heading,
            facing_direction: actor.facing_direction,
            movement_direction: motion.direction,
            target_direction: motion.target_direction,
            forward: motion.forward,
            forward_step: motion.forward_step,
            vertical: motion.vertical,
            acceleration: motion.acceleration,
            gravity: motion.gravity,
            hover_settled: motion.hover.settled,
            hover_phase: motion.hover.phase,
            floor_armed: motion.floor.armed,
            ground_turn_origin: motion.ground_turn_origin,
        }
    }
}

#[cfg(feature = "test-support")]
impl Battle {
    pub fn restore_fixture_target(&mut self, actor: ActorId, target: ActorId) -> Result<()> {
        self.actor(actor)?;
        self.actor(target)?;
        ensure!(
            self.phase() == crate::BattlePhase::Combat
                && matches!(self.activity(actor), Activity::Idle | Activity::Approaching)
                && self.target_available(actor, target),
            "invalid fixture controller target"
        );
        self.runtime[actor.index()].target = target;
        Ok(())
    }

    pub fn restore_fixture_placement(
        &mut self,
        actor: ActorId,
        position: [f32; 3],
        heading: Option<f32>,
    ) -> Result<()> {
        let mut observed = FixtureMotion::observe(self.actor(actor)?);
        observed.position = position;
        if let Some(heading) = heading {
            observed.heading = heading;
        }
        self.restore_fixture_motion(actor, observed)
    }

    pub fn restore_fixture_motion(
        &mut self,
        actor: ActorId,
        observed: FixtureMotion,
    ) -> Result<()> {
        self.actor(actor)?;
        ensure!(
            self.phase() == crate::BattlePhase::Combat
                && (self.activity(actor) == Activity::Idle
                    || self.activity(actor) == Activity::Defeated
                        && self.actors[actor.index()].availability
                            == crate::ActorAvailability::Dead)
                && observed.hover_phase < 360
                && observed
                    .position
                    .iter()
                    .chain(&observed.facing_direction)
                    .chain([&observed.heading, &observed.forward_step])
                    .all(|value| value.is_finite()),
            "invalid fixture motion boundary"
        );
        let current = &mut self.actors[actor.index()];
        let mut motion = current.movement;
        motion.direction = observed.movement_direction;
        motion.target_direction = observed.target_direction;
        motion.forward = observed.forward;
        motion.forward_step = observed.forward_step;
        motion.ground_turn_origin = observed.ground_turn_origin;
        motion.vertical = observed.vertical;
        motion.acceleration = observed.acceleration;
        motion.gravity = observed.gravity;
        motion.hover.settled = observed.hover_settled;
        motion.hover.phase = observed.hover_phase;
        motion.floor = Floor {
            armed: observed.floor_armed,
            landing: None,
        };
        motion.validate()?;
        current.position = observed.position;
        if current.availability == crate::ActorAvailability::Dead {
            current.reaction.defeat_pose = crate::death::DefeatPose::at_visit(current);
        }
        current.heading = observed.heading;
        current.facing_direction = observed.facing_direction;
        current.movement = motion;
        Ok(())
    }
}

impl crate::Actor {
    /// Halve walk speed before body scale and strength.
    pub(crate) fn walk_speed(&self, profile: f32, scale: f32, conditions: ConditionSet) -> f32 {
        let profile = if conditions.contains(Condition::Heavy) {
            profile * 0.5
        } else {
            profile
        };
        let bonus = f32::from(u8::from(conditions.contains(Condition::MovementBoost)));
        (profile * scale)
            * 0.1_f32.mul_add(bonus, self.equipment.speed_multiplier)
            * self.haste.multiplier()
    }

    /// Keep acceleration at 0.5 while scaling only the live speed ceiling.
    pub(crate) fn run_limit(&self, profile: f32, conditions: ConditionSet) -> f32 {
        let bonus = f32::from(u8::from(conditions.contains(Condition::MovementBoost)));
        let speed = profile
            * 0.2_f32.mul_add(bonus, self.equipment.speed_multiplier)
            * self.haste.multiplier();
        if conditions.contains(Condition::Heavy) {
            speed * 0.5
        } else {
            speed
        }
    }

    /// Bind animation speed when entering the movement state.
    pub(crate) fn motion_rate(&self, base: f32, conditions: ConditionSet) -> f32 {
        let bonus = f32::from(u8::from(conditions.contains(Condition::MovementBoost)));
        let rate = base
            * 0.1_f32.mul_add(bonus, self.equipment.speed_multiplier)
            * self.haste.multiplier();
        if conditions.contains(Condition::Heavy) {
            rate * 0.5
        } else {
            rate
        }
    }
}

impl Movement {
    pub fn hover_ready(&self) -> bool {
        !self.flying || self.hover.settled
    }

    /// Shared ordinary recovery resets settling without changing profile flags.
    pub(crate) fn reset_hover(&mut self) {
        self.hover.settled = false;
        self.hover.phase = 0;
    }

    /// After integration, compare the new vertical speed for capture; gravity changes the next
    /// update.
    pub(crate) fn settle_hover(&mut self, height: &mut f32) {
        if !self.flying || self.hover.settled {
            return;
        }
        if (*height - self.hover_height).abs() < self.vertical.abs() {
            self.hover.settled = true;
            *height = self.hover_height;
            self.vertical = 0.;
            self.gravity = 0.;
        } else if *height > self.hover_height {
            self.vertical = -2.5;
            self.gravity = 0.;
        } else {
            self.gravity += 0.01;
            if self.vertical > 6. {
                self.vertical = 6.;
            }
        }
    }

    pub(crate) fn advance_hover_phase(&mut self) {
        if self.hover.settled {
            self.hover.phase = (self.hover.phase + 1) % 360;
        }
    }

    pub(crate) fn validate(&self) -> Result<()> {
        ensure!(
            self.direction
                .iter()
                .chain(&self.target_direction)
                .chain(&self.ground_turn_origin)
                .chain([
                    &self.forward,
                    &self.vertical,
                    &self.acceleration,
                    &self.gravity,
                    &self.hover_height,
                    &self.braking
                ])
                .all(|v| v.is_finite())
                && self.braking >= 0.,
            "invalid battle movement"
        );
        Ok(())
    }

    pub(crate) fn integrate(&mut self, position: &mut [f32; 3]) {
        self.integrate_along(position, self.direction);
    }

    /// Hurt controllers retain a recoil direction independently of action motion.
    pub(crate) fn integrate_along(&mut self, position: &mut [f32; 3], direction: [f32; 3]) {
        self.forward_step = self.forward;
        position[0] += direction[0] * self.forward;
        if !self.fixed_height {
            position[1] += self.vertical;
        }
        position[2] += direction[2] * self.forward;
        self.forward += self.acceleration;
        self.vertical += self.gravity;
    }

    pub(crate) fn brake(&mut self, height: f32, activity: Activity) -> bool {
        if self.flying && activity == Activity::Hurt && height > GROUND_TOLERANCE {
            return false;
        }
        let grounded = self.flying || height <= GROUND_TOLERANCE;
        if grounded {
            let speed = (self.forward.abs() - self.braking).max(0.);
            self.forward = self.forward.signum() * speed;
        }
        if self.forward.abs() <= STOP_SPEED {
            self.forward = 0.;
        }
        self.forward == 0.
    }
}

/// At exactly floor height, retain vertical velocity until a later update crosses below.
pub(crate) fn floor(actor: &mut Actor) {
    if actor.position[1] <= 0. {
        if actor.movement.floor.armed {
            actor.movement.floor.armed = false;
            actor.movement.floor.landing = Some(actor.position);
        }
    } else if actor.position[1] > 5. {
        actor.movement.floor.armed = true;
    }
    if actor.position[1] < 0. {
        actor.position[1] = 0.;
        actor.movement.vertical = 0.;
    }
}

impl PreparedBattle {
    /// Enable a small idle bob for floating actors.
    pub fn with_hover_bobbing(mut self, actors: Vec<ActorId>) -> Result<Self> {
        for actor in actors {
            let actor = self
                .actors
                .get_mut(actor.index())
                .context("invalid bobbing actor")?;
            actor.movement.hover.bobbing = true;
        }
        Ok(self)
    }
}

impl Battle {
    pub(crate) fn emit_movement_effect(&self, owner: ActorId, elapsed: u16, cues: &mut Vec<Cue>) {
        let Some((appearance, interval)) = self.prepared.actor_setup[owner.index()].movement_effect
        else {
            return;
        };
        if elapsed == 0 || !elapsed.is_multiple_of(interval) {
            return;
        }
        let actor = &self.actors[owner.index()];
        cues.push(Cue::InitializedEffect(crate::EffectRequest {
            owner,
            target: owner,
            appearance,
            origin: actor.position,
            heading: actor.heading,
            follow: Some(crate::EffectFollow::Actor(owner)),
            scale: actor.effect_scale,
            tint: Default::default(),
        }));
    }

    pub(crate) fn advance_hover(&mut self, index: usize, bob: bool) {
        let actor = &mut self.actors[index];
        actor.movement.settle_hover(&mut actor.position[1]);
        let hover = &actor.movement.hover;
        if bob && hover.settled && hover.bobbing {
            let phase = f32::from(hover.phase) * 4.;
            actor.position[1] += 0.5 * phase.to_radians().sin();
        }
    }

    pub(crate) fn publish_landing(&mut self, index: usize, cues: &mut Vec<Cue>) {
        if let Some(position) = self.actors[index].movement.floor.landing.take() {
            cues.push(Cue::Landed {
                actor: ActorId(index as u8),
                position,
            });
        }
    }
}

#[cfg(test)]
mod hover_tests;
#[cfg(test)]
mod tests;
