//! Projectile motion, contacts, and retirement.
use crate::HitShape;
use crate::prelude::*;

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub struct ProjectileId(pub(crate) u64);

/// Per-shot overrides are consumed at launch. Rings and scatter can vary
/// velocity without copying the prepared projectile and its hit resources.
#[derive(Default)]
pub(crate) struct Launch {
    pub heading: f32,
    pub element: Option<crate::Element>,
    pub velocity: Option<[f32; 3]>,
    pub aim: Option<[f32; 3]>,
    pub world_direction: Option<[f32; 3]>,
}

impl From<f32> for Launch {
    fn from(heading: f32) -> Self {
        Self {
            heading,
            ..Self::default()
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub struct EffectAppearance {
    pub resource: crate::ResourceId,
    pub member: u16,
}

pub use resonance_content::battle_projectile::{
    ProjectileBoneDirection, ProjectileDeparture, ProjectileMotion, ProjectileOrigin,
    ProjectileResponse, ProjectileShadow, ProjectileSteering, ProjectileVelocityReset,
};

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct ProjectileShadowFrame {
    pub projectile: ProjectileId,
    pub position: [f32; 3],
    pub appearance: ProjectileShadow,
}

#[derive(Debug, Clone, Copy)]
pub struct ProjectileContactFeedback {
    pub appearance: EffectAppearance,
    pub on_guard: bool,
    pub sound: Option<crate::Sound>,
}

#[derive(Debug, Clone, Default)]
pub struct ProjectileEffects {
    pub trail: Option<(EffectAppearance, u32)>,
    pub ground: Option<EffectAppearance>,
    pub shadow: Option<ProjectileShadow>,
    pub clash: Option<EffectAppearance>,
    pub contact: Option<ProjectileContactFeedback>,
    pub seal: Option<crate::SealDefinition>,
    /// Emit once at the first struck actor when this projectile ricochets.
    pub rebound_projectile: Option<Arc<ProjectileDefinition>>,
    pub spin_on_rebound: bool,
    pub departure_animation: Option<resonance_content::battle_effect::ModelAnimation>,
}

/// Prepared contact parameters for the standard projectile group.
pub type ProjectileContact = resonance_content::battle_projectile::Contact<crate::HitRule>;

/// Defaults to a stationary, persistent projectile with no contact or effects.
#[derive(Debug, Clone, Default)]
pub struct ProjectileDefinition {
    pub lifetime: Option<u32>,
    pub velocity: [f32; 3],
    pub acceleration: [f32; 3],
    pub offset: [f32; 3],
    pub clamp_ground: bool,
    pub active: Option<[u32; 2]>,
    pub birth: Option<EffectAppearance>,
    pub motion: ProjectileMotion,
    pub effects: ProjectileEffects,
    pub contact: Option<ProjectileContact>,
}

use crate::action::{finite, nonnegative, positive};
use crate::{
    EffectFollow, EffectRequest,
    distance::{length, normalize},
    geometry::rotate,
};
impl ProjectileDefinition {
    /// Bind a physical projectile once its owner has resolved the selected visual and hit resources.
    pub fn from_document<B>(
        source: &resonance_content::battle_projectile::Projectile<B>,
        offset: [f32; 3],
        mut hit: crate::HitRule,
        birth: Option<EffectAppearance>,
        mut effects: ProjectileEffects,
    ) -> Self {
        let Ok(contact) = source.contact.try_map(|recoil_direction| {
            hit.overlimit_pause = false;
            hit.bypass_guard |= source.contact.bypass_guard;
            hit.recoil_direction = recoil_direction;
            Ok::<_, std::convert::Infallible>(hit)
        });
        effects.spin_on_rebound = source
            .motion
            .response
            .is_some_and(|r| r.ricochet || r.ricochet_on_deflect);
        effects.shadow = source.shadow;
        Self {
            lifetime: source.lifetime,
            velocity: source.velocity,
            acceleration: source.acceleration,
            clamp_ground: source.clamp_ground,
            active: source.active,
            offset,
            birth,
            motion: source.motion.clone(),
            effects,
            contact: Some(contact),
        }
    }

    pub fn validate(&self) -> Result<()> {
        self.validate_one()?;
        if let Some(rebound) = &self.effects.rebound_projectile {
            rebound.validate_independent_launch()?;
        }
        Ok(())
    }

    /// Only a contact burst can supply a melee victim. Rebounds and other
    /// independent releases have their own launch positions.
    pub(crate) fn validate_independent_launch(&self) -> Result<()> {
        let mut next = Some(self);
        while let Some(projectile) = next {
            (projectile.motion.origin != ProjectileOrigin::ContactFloor)
                .require("contact_floor requires a melee follow-up")?;
            projectile.validate_one()?;
            next = projectile.effects.rebound_projectile.as_deref();
        }
        Ok(())
    }

    fn validate_one(&self) -> Result<()> {
        (self.lifetime.is_none_or(|duration| duration > 0)
            && self.active.is_none_or(|[start, end]| start <= end))
        .require("invalid projectile clock interval")?;
        (finite(self.velocity) && finite(self.acceleration) && finite(self.offset))
            .require("invalid projectile transform")?;
        let motion = &self.motion;
        let collides = self.contact.is_some();
        motion.validate_velocity_jitter()?;
        if let Some(jump) = motion.departure {
            let speeds = [jump.return_speed, jump.jump_speed, jump.ground_speed];
            (speeds.into_iter().all(positive)
                && finite(jump.ground_reference)
                && collides
                && motion.response.is_none()
                && motion.speed.is_none()
                && motion.steering.is_none()
                && self.clamp_ground)
                .require("invalid projectile departure")?;
        }
        if let Some(reset) = motion.velocity_reset {
            (reset.age > 0 && reset.acceleration_scale.is_finite() && motion.speed.is_none())
                .require("invalid projectile velocity reset")?;
        }
        if let Some(turn) = motion.turn {
            (turn.ticks > 0 && finite([turn.braking, turn.acceleration]) && motion.speed.is_some())
                .require("invalid projectile turn")?;
        }
        let path = &motion.contact_path;
        ((path.is_empty() || collides)
            && path
                .iter()
                .all(|points| !points.is_empty() && points.iter().copied().all(finite)))
        .require("invalid projectile contact path")?;
        let jitter = self.velocity.into_iter().zip(motion.velocity_jitter);
        jitter
            .into_iter()
            .all(|(v, a)| (v.abs() + a.abs()).is_finite())
            .require("projectile velocity jitter overflows its velocity")?;
        if let Some(response) = motion.response {
            let ricochet = response.ricochet || response.ricochet_on_deflect;
            ((response.bounce || ricochet || response.ground_ricochet)
                && response.restitution.is_finite()
                && (!ricochet || collides))
                .require("invalid projectile response")?;
        }
        if let Some(bones) = motion.bone_direction {
            (bones.from != bones.to && !motion.aim_at_target)
                .require("invalid projectile bone direction")?;
        }
        let valid_steering = motion
            .steering
            .is_none_or(|s| nonnegative(s.blend) && s.end.is_none_or(|end| s.start < end));
        (motion.speed.is_none_or(positive) && valid_steering)
            .require("invalid projectile steering")?;
        let effects = &self.effects;
        (effects.trail.is_none_or(|(_, interval)| interval > 0)
            && effects
                .shadow
                .is_none_or(|shadow| nonnegative(shadow.radius)))
        .require("invalid projectile effect parameters")?;
        if let Some(contact) = &self.contact {
            contact.hit.recoil.validate()?;
            (nonnegative(contact.radius)
                && nonnegative(contact.height)
                && finite(contact.growth)
                && !matches!(contact.shape, HitShape::Ring { width } if !width.is_finite())
                && finite(contact.offset))
            .require("invalid projectile contact")?;
        }
        if let Some(seal) = self.effects.seal {
            seal.validate()?;
            self.contact
                .is_some()
                .require("projectile seal has no contact")?;
        }
        if let Some(animation) = self.effects.departure_animation {
            animation.validate()?;
            self.motion
                .departure
                .is_some()
                .require("projectile departure animation has no departure")?;
        }
        if self.effects.rebound_projectile.is_some() {
            motion
                .response
                .is_some_and(|response| response.ricochet)
                .require("follow-up projectile requires a contact ricochet")?;
        }
        Ok(())
    }
}

state_record! {
    #[derive(Debug, Clone, PartialEq)]
    pub struct ProjectileFrame {
        pub(crate) fn new(
            id: ProjectileId,
            owner: ActorId,
            target: ActorId,
            position: [f32; 3],
            heading: f32,
        ) -> Self {}

        pub id: ProjectileId = id,
        pub owner: ActorId = owner,
        pub target: ActorId = target,
        pub position: [f32; 3] = position,
        /// Current world-space flight vector for attached effect orientation.
        pub velocity: [f32; 3],
        pub heading: f32 = heading,
        /// The age just observed by this update, independent of the action's age.
        pub age: u32,
        pub contact_active: bool,
        /// A clash disarms contact without stopping the object's motion or lifetime.
        pub disarmed: bool,
        pub shadow: Option<ProjectileShadow>,
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Rebound {
    Contact,
    Ground,
    Bounce,
}

state_record! {
    #[derive(Clone)]
    pub(crate) struct Projectile {
        pub fn new(
            definition: Arc<ProjectileDefinition>,
            action: ActionId,
            frame: ProjectileFrame,
            actor_count: usize,
        ) -> Self {
            let contact = definition.contact.as_ref();
            let acceleration = if definition.motion.world_direction {
                definition.acceleration
            } else {
                rotate(definition.acceleration, frame.heading)
            };
        }

        pub action: ActionId = action,
        // Launch applies the heading after sampling local jitter.
        pub velocity: [f32; 3] = definition.velocity,
        acceleration: [f32; 3] = acceleration,
        age: u32,
        pub retiring: bool,
        pub radius: f32 = contact.map_or(0., |c| c.radius),
        pub height: f32 = contact.map_or(0., |c| c.height),
        contact_received: bool,
        deflected: bool,
        seal_target: Option<ActorId>,
        rebound_target: Option<ActorId>,
        bounce: bool = definition.motion.response.is_some_and(|response| response.bounce),
        ricocheted: bool,
        pub departed: bool,
        rebound: Option<Rebound>,
        pub attack_power: u16 = 100,
        /// A spell projectile can outlive its volley and still reads live casting power.
        pub from_spell: bool,
        /// Preserve the source of the artwork even after the volley has retired.
        pub element: Option<crate::Element>,
        pub target_point: [f32; 3],
        pub pending_launch: bool,
        ground_emitted: bool,
        victims: Vec<Victim> = vec![Victim::default(); actor_count],
        pub definition: Arc<ProjectileDefinition> = definition,
        pub frame: ProjectileFrame = frame,
    }
}

#[derive(Clone, Copy, Default)]
struct Victim {
    cooldown: u8,
    hits: u8,
}

impl Projectile {
    /// Resolve launch motion and birth feedback once, at emission.
    pub fn initialize(
        &mut self,
        cues: &mut Vec<Cue>,
        draw: impl FnMut(usize, f32) -> Result<u16>,
        direction: Option<[f32; 3]>,
    ) -> Result<Option<EffectRequest>> {
        // Consume jitter in emission order even when cone aim overrides the result.
        self.prepare_velocity(draw)?;
        if self.pending_launch {
            // Only spell volleys supply a world direction, after deferred launches finish.
            debug_assert!(direction.is_none());
            return Ok(None);
        }
        Ok(self.finish_launch(cues, direction))
    }

    /// Consume authored jitter in emission order, before any deferred bone sampling.
    fn prepare_velocity(&mut self, mut draw: impl FnMut(usize, f32) -> Result<u16>) -> Result<()> {
        let motion = &self.definition.motion;
        if motion.bone_direction.is_none() && !motion.aim_at_target {
            let mut local_velocity = self.velocity;
            for (axis, (velocity, amplitude)) in local_velocity
                .iter_mut()
                .zip(motion.velocity_jitter)
                .enumerate()
            {
                if amplitude.abs() >= 1. {
                    let steps = (amplitude * 10.) as i32;
                    let sample = i32::from(draw(axis, amplitude)? as i16) % steps;
                    *velocity = (sample as f32).mul_add(0.1, *velocity);
                }
            }
            if !motion.world_direction {
                local_velocity = rotate(local_velocity, self.frame.heading);
                if motion.turn.is_some_and(|turn| turn.rotate_spread) {
                    local_velocity = rotate(local_velocity, self.frame.heading);
                }
            }
            self.velocity = local_velocity;
        }
        Ok(())
    }

    pub(crate) fn finish_launch(
        &mut self,
        cues: &mut Vec<Cue>,
        direction: Option<[f32; 3]>,
    ) -> Option<EffectRequest> {
        self.pending_launch = false;
        if let Some(direction) = direction {
            self.velocity = direction;
        } else if self.definition.motion.aim_at_target {
            self.velocity = normalize(std::array::from_fn(|axis| {
                self.target_point[axis] - self.frame.position[axis]
            }));
        }
        let offset = rotate(self.definition.offset, self.frame.heading);
        for (value, delta) in self.frame.position.iter_mut().zip(offset) {
            *value += delta;
        }
        self.frame.shadow = self.definition.effects.shadow;
        self.frame.velocity = self.velocity;
        cues.push(Cue::ProjectileStarted {
            projectile: self.frame.id,
            action: self.action,
            velocity: self.velocity,
        });
        self.definition.birth.map(|appearance| EffectRequest {
            follow: Some(EffectFollow::Projectile(self.frame.id)),
            ..self.effect(appearance, self.frame.position)
        })
    }

    pub(crate) fn contact_origins(&self, offset: [f32; 3]) -> impl Iterator<Item = [f32; 3]> {
        const ORIGIN: [[f32; 3]; 1] = [[0.; 3]];
        let path = &self.definition.motion.contact_path;
        let points = path.get(self.frame.age as usize).or_else(|| path.last());
        points
            .map_or(ORIGIN.as_slice(), Vec::as_slice)
            .iter()
            .map(move |&point| {
                let point = rotate(point, self.frame.heading);
                std::array::from_fn(|i| self.frame.position[i] + point[i] + offset[i])
            })
    }

    pub(crate) fn shadow_frame(&self) -> Option<ProjectileShadowFrame> {
        let appearance = self.frame.shadow?;
        (self.frame.position[1] >= 0.).then_some(ProjectileShadowFrame {
            projectile: self.frame.id,
            position: [self.frame.position[0], 1.1, self.frame.position[2]],
            appearance,
        })
    }

    pub fn take_rebound(&mut self) -> Option<Rebound> {
        self.rebound.take()
    }

    /// Resolve steering before motion and emit the transitions caused by this step.
    pub(crate) fn advance_motion(
        &mut self,
        actors: &[crate::Actor],
        random: &mut crate::Random,
        cues: &mut Vec<Cue>,
    ) -> Result<()> {
        let motion = &self.definition.motion;
        let target = self
            .rebound_target
            .or(motion.turn.is_some().then_some(self.frame.target))
            .or(motion.departure.is_some().then_some(self.frame.owner));
        if let Some(target) = target {
            self.target_point = actors[target].position;
        }
        let projectile = self.frame.id;
        let departed = self.departed;
        let moving = self.velocity != [0.; 3];
        self.step()?;
        if moving
            && self.definition.motion.stop_on_ground
            && self.velocity == [0.; 3]
            && self.frame.position[1] == 0.
        {
            cues.push(Cue::ProjectileStopped { projectile });
        }
        if !departed
            && self.departed
            && let Some(animation) = self.definition.effects.departure_animation
        {
            cues.push(Cue::ProjectileDeparture {
                projectile,
                animation,
            });
        }
        if let Some(rebound) = self.take_rebound() {
            // Contact consumes the same roll as a ground rebound but uses no pitch.
            let first = rebound != Rebound::Bounce;
            let pitch = first
                .then(|| f32::from(random.next_u16() % 360))
                .filter(|_| rebound == Rebound::Ground);
            cues.push(Cue::ProjectileRebound {
                projectile,
                first,
                pitch,
            });
        }
        Ok(())
    }

    pub fn take_rebound_projectile(&mut self) -> Option<(ActorId, Arc<ProjectileDefinition>)> {
        if !self.ricocheted {
            return None;
        }
        self.rebound_target
            .take()
            .zip(self.definition.effects.rebound_projectile.clone())
    }

    pub fn step(&mut self) -> Result<()> {
        let definition = &self.definition;
        let motion = &definition.motion;
        let age = self.age;
        let point = &mut self.frame.position;
        let velocity = &mut self.velocity;
        if let Some(mut speed) = motion.speed {
            if let Some(turn) = motion.turn {
                // The first step in the new direction retains the final braking speed.
                speed -= turn.braking * age.min(turn.ticks - 1) as f32;
                speed += turn.acceleration * age.saturating_sub(turn.ticks) as f32;
            }
            for i in 0..3 {
                point[i] += velocity[i] * speed;
            }
        } else {
            for i in 0..3 {
                point[i] += velocity[i];
                velocity[i] += self.acceleration[i];
            }
        }
        let [x, _, z] = *point;
        let planar = || [self.target_point[0] - x, 0., self.target_point[2] - z];
        if motion.turn.is_some_and(|turn| age + 1 == turn.ticks) && length(planar()) >= 0.5 {
            *velocity = normalize(planar());
        }
        if let Some(steering) = motion.steering
            && age >= steering.start
            && steering.end.is_none_or(|end| age < end)
        {
            let delta = std::array::from_fn(|i| self.target_point[i] - point[i]);
            *velocity = steer_velocity(*velocity, delta, steering.blend, steering.planar);
        }
        if motion.face_velocity && (velocity[0] > 0. || velocity[2] > 0.) {
            self.frame.heading = velocity[0].atan2(velocity[2]).to_degrees();
        }

        let grounded = point[1] < 0.1;
        if grounded {
            if let Some(departure) = motion.departure
                && !self.departed
            {
                let [x, z] = departure.ground_reference;
                let tangent = normalize([point[2] - z, 0., x - point[0]]);
                *velocity = tangent.map(|v| v * departure.ground_speed);
                self.departed = true;
            }
            if self.bounce {
                velocity[1] *= -motion.response.unwrap().restitution;
                if self.ricocheted && definition.effects.spin_on_rebound {
                    self.rebound = Some(Rebound::Bounce);
                }
            }
            if self.bounce || definition.clamp_ground || motion.stop_on_ground {
                point[1] = 0.;
            }
            if motion.stop_on_ground {
                *velocity = [0.; 3];
            }
        }
        (finite(*point) && finite(*velocity)).require("projectile motion overflow")?;
        self.frame.age = age;
        if let Some(reset) = motion.velocity_reset
            && age == reset.age
        {
            *velocity = self.acceleration.map(|v| v * reset.acceleration_scale);
        }

        let active = definition
            .active
            .is_none_or(|[start, end]| (start..=end).contains(&age));
        if active {
            if let Some(departure) = motion.departure
                && self.contact_received
                && !self.ricocheted
                && !self.departed
            {
                *velocity = normalize(planar()).map(|v| v * departure.return_speed);
                velocity[1] = departure.jump_speed;
                self.ricocheted = true;
                self.frame.disarmed = true;
            }
            if let Some(response) = motion.response {
                let contact = !self.ricocheted
                    && ((response.ricochet && self.contact_received)
                        || (response.ricochet_on_deflect && self.deflected));
                if contact || response.ground_ricochet && grounded {
                    let mut horizontal = [velocity[0], 0., velocity[2]];
                    if length(horizontal) >= 0.1 {
                        horizontal = normalize(horizontal);
                    }
                    *velocity = horizontal.map(|v| v * if contact { -2. } else { 2. });
                    velocity[1] = 9.;
                    finite(*velocity).require("projectile response overflow")?;
                    self.acceleration = [0., -0.3, 0.];
                    self.ricocheted = true;
                    self.bounce |= contact;
                    if definition.effects.spin_on_rebound {
                        self.rebound = Some(if contact {
                            Rebound::Contact
                        } else {
                            Rebound::Ground
                        });
                    }
                    self.frame.disarmed = true;
                }
            }
        }
        self.frame.velocity = *velocity;
        self.frame.contact_active = active && age != 0 && !self.frame.disarmed;
        let mut retire = false;
        if let Some(contact) = &definition.contact {
            let can_rebound = motion
                .response
                .is_some_and(|r| r.ricochet || r.ricochet_on_deflect);
            retire = active
                && self.contact_received
                && (self.ricocheted || !can_rebound)
                && !contact.survives_contact;
            self.radius += contact.growth[0];
            self.height += contact.growth[1];
            finite([self.radius, self.height]).require("projectile contact growth overflow")?;
            for victim in &mut self.victims {
                victim.cooldown = victim.cooldown.saturating_sub(1);
            }
        }
        // Publish contacts and the final pose before retirement on the next update.
        self.retiring = age != 0
            && (retire
                || definition.lifetime.is_some_and(|end| age >= end)
                || (!motion.unlimited_range && point[0].hypot(point[2]) > 1350.)
                || point[1] < -49.9);
        self.age = self.age.saturating_add(1);
        Ok(())
    }

    pub fn effects(&mut self) -> Vec<EffectRequest> {
        let mut effects = Vec::with_capacity(2);
        if self.frame.position[1] < 0.1 && !self.ground_emitted {
            self.ground_emitted = true;
            if let Some(appearance) = self.definition.effects.ground {
                let mut origin = self.frame.position;
                origin[1] = 0.;
                effects.push(self.effect(appearance, origin));
            }
        }
        if let Some((appearance, interval)) = self.definition.effects.trail
            && self.frame.age.is_multiple_of(interval)
        {
            effects.push(self.effect(appearance, self.frame.position));
        }
        effects
    }

    fn effect(&self, appearance: EffectAppearance, origin: [f32; 3]) -> EffectRequest {
        let owner = self.frame.owner;
        appearance
            .at(owner, owner, origin, self.frame.heading)
            .with_element(self.element)
    }

    pub fn clash(&mut self) {
        self.frame.disarmed = true;
        self.frame.contact_active = false;
        self.contact_received = true;
        self.deflected = true;
    }

    pub fn can_hit(&self, actor: ActorId) -> bool {
        self.victims[actor.index()].cooldown == 0 && self.has_hits_left(actor)
    }

    /// A repeating projectile can still be part of a combo during its cooldown.
    pub(crate) fn has_pending_hit(&self, actor: ActorId) -> bool {
        // The next contact visit decrements cooldown before testing collision.
        let wait = self.victims[actor.index()].cooldown.saturating_sub(1);
        let earliest = self.age.saturating_add(u32::from(wait));
        !self.retiring
            && self.has_hits_left(actor)
            && self
                .definition
                .active
                .is_none_or(|[_, end]| earliest <= end)
            && self.definition.lifetime.is_none_or(|end| earliest <= end)
    }

    fn has_hits_left(&self, actor: ActorId) -> bool {
        !self.frame.disarmed
            && self.definition.contact.as_ref().is_some_and(|contact| {
                contact.repeat_limit == 0 || self.victims[actor.index()].hits < contact.repeat_limit
            })
    }

    pub fn hit(&mut self, actor: ActorId, guarded: bool) {
        if !self.contact_received {
            if self.definition.effects.rebound_projectile.is_some() {
                self.rebound_target = Some(actor);
            }
            // Pinion checks the guard bit on first contact, then rolls against
            // the launch target even if a different actor intercepted the shot.
            if !guarded && self.definition.effects.seal.is_some() {
                self.seal_target = Some(self.frame.target);
            }
        }
        let victim = &mut self.victims[actor.index()];
        victim.cooldown = self.definition.contact.as_ref().unwrap().hit.cooldown;
        victim.hits = victim.hits.saturating_add(1);
        self.contact_received = true;
        self.deflected |= guarded;
    }

    pub fn take_seal(&mut self) -> Option<(ActorId, crate::SealDefinition)> {
        self.seal_target.take().zip(self.definition.effects.seal)
    }
}

/// Blend toward the retained target, then restore a unit flight direction.
fn steer_velocity(direction: [f32; 3], mut offset: [f32; 3], blend: f32, planar: bool) -> [f32; 3] {
    if planar {
        offset[1] = 0.;
    }
    steer_toward(direction, offset, blend, 0.1)
}

pub(crate) fn steer_toward(
    direction: [f32; 3],
    offset: [f32; 3],
    blend: f32,
    minimum_distance: f32,
) -> [f32; 3] {
    let distance = length(offset);
    if distance < minimum_distance {
        return direction;
    }
    let desired = offset.map(|value| value / distance);
    let next = std::array::from_fn(|axis| direction[axis] * (1. - blend) + desired[axis] * blend);
    let length = length(next);
    if length < 0.1 {
        direction
    } else {
        next.map(|value| value / length)
    }
}

#[cfg(test)]
mod tests;

#[cfg(test)]
#[path = "projectile_shadow_tests.rs"]
mod shadow_tests;

#[cfg(test)]
#[path = "projectile/jitter_tests.rs"]
mod jitter_tests;

#[cfg(test)]
mod response_tests;

#[cfg(test)]
mod clock_tests;
