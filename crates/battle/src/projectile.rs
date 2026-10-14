//! Projectile motion, contacts, and retirement.
use crate::{ActionId, ActorId, Cue, HitShape};
use anyhow::{Result, ensure};
use std::sync::Arc;

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub struct ProjectileId(pub(crate) u64);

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
#[derive(Debug, Clone)]
pub struct ProjectileContact {
    pub hit: crate::HitRule,
    pub cooldown: u8,
    /// Maximum successful hits per target; zero allows unlimited repeats.
    pub repeat_limit: u8,
    pub radius: f32,
    pub height: f32,
    pub shape: HitShape,
    pub offset: [f32; 3],
    /// Growth happens after submission, before the shared contact resolver.
    pub radius_growth: f32,
    pub height_growth: f32,
    pub survives_contact: bool,
    /// Colliding with an opposing attack disarms this projectile.
    pub clashes: bool,
}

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

impl ProjectileDefinition {
    /// Bind a physical projectile once its owner has resolved the selected visual and hit resources.
    pub fn from_document<B>(
        source: &resonance_content::battle_projectile::Projectile<B>,
        offset: [f32; 3],
        mut hit: crate::HitRule,
        cooldown: u8,
        birth: Option<EffectAppearance>,
        mut effects: ProjectileEffects,
    ) -> Self {
        let contact = &source.contact;
        hit.overlimit_pause = false;
        hit.guard.enabled &= !contact.bypass_guard;
        hit.reaction.direction = contact.recoil_direction;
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
            contact: Some(ProjectileContact {
                hit,
                cooldown,
                repeat_limit: contact.repeat_limit,
                radius: contact.radius,
                height: contact.height,
                shape: contact.shape,
                offset: contact.offset,
                radius_growth: contact.growth[0],
                height_growth: contact.growth[1],
                survives_contact: contact.survives_contact,
                clashes: contact.clashes,
            }),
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
            ensure!(
                projectile.motion.origin != ProjectileOrigin::ContactFloor,
                "contact_floor requires a melee follow-up"
            );
            projectile.validate_one()?;
            next = projectile.effects.rebound_projectile.as_deref();
        }
        Ok(())
    }

    fn validate_one(&self) -> Result<()> {
        ensure!(
            self.lifetime.is_none_or(|duration| duration > 0)
                && self.active.is_none_or(|[start, end]| start <= end),
            "invalid projectile clock interval"
        );
        ensure!(
            self.velocity
                .iter()
                .chain(&self.acceleration)
                .chain(&self.offset)
                .all(|v| v.is_finite()),
            "invalid projectile transform"
        );
        self.motion.validate_velocity_jitter()?;
        ensure!(
            self.motion.departure.is_none_or(|departure| {
                [
                    departure.return_speed,
                    departure.jump_speed,
                    departure.ground_speed,
                ]
                .into_iter()
                .all(|value| value.is_finite() && value > 0.)
                    && departure
                        .ground_reference
                        .iter()
                        .all(|value| value.is_finite())
                    && self.contact.is_some()
                    && self.motion.response.is_none()
                    && self.motion.speed.is_none()
                    && self.motion.steering.is_none()
                    && self.clamp_ground
            }),
            "invalid projectile departure"
        );
        ensure!(
            self.motion.velocity_reset.is_none_or(|reset| reset.age > 0
                && reset.acceleration_scale.is_finite()
                && self.motion.speed.is_none()),
            "invalid projectile velocity reset"
        );
        ensure!(
            self.motion.turn.is_none_or(|turn| turn.ticks > 0
                && turn.braking.is_finite()
                && turn.acceleration.is_finite()
                && self.motion.speed.is_some()),
            "invalid projectile turn"
        );
        ensure!(
            (self.motion.contact_path.is_empty() || self.contact.is_some())
                && self.motion.contact_path.iter().all(|points| {
                    !points.is_empty() && points.iter().flatten().all(|v| v.is_finite())
                }),
            "invalid projectile contact path"
        );
        ensure!(
            self.velocity
                .iter()
                .zip(self.motion.velocity_jitter)
                .all(|(velocity, amplitude)| (velocity.abs() + amplitude.abs()).is_finite()),
            "projectile velocity jitter overflows its velocity"
        );
        ensure!(
            self.motion.response.is_none_or(|response| {
                (response.bounce
                    || response.ricochet
                    || response.ricochet_on_deflect
                    || response.ground_ricochet)
                    && response.restitution.is_finite()
                    && (!(response.ricochet || response.ricochet_on_deflect)
                        || self.contact.is_some())
            }),
            "invalid projectile response"
        );
        ensure!(
            self.motion.bone_direction.is_none_or(
                |direction| direction.from != direction.to && !self.motion.aim_at_target
            ),
            "invalid projectile bone direction"
        );
        ensure!(
            self.motion
                .speed
                .is_none_or(|speed| speed.is_finite() && speed > 0.)
                && self
                    .motion
                    .steering
                    .is_none_or(|steering| steering.blend.is_finite()
                        && steering.blend >= 0.
                        && steering.end.is_none_or(|end| steering.start < end)),
            "invalid projectile steering"
        );
        ensure!(
            self.effects.trail.is_none_or(|(_, interval)| interval > 0)
                && self
                    .effects
                    .shadow
                    .is_none_or(|shadow| shadow.radius.is_finite() && shadow.radius >= 0.),
            "invalid projectile effect parameters"
        );
        if let Some(contact) = &self.contact {
            contact.hit.reaction.validate()?;
            ensure!(
                contact.radius.is_finite()
                    && contact.radius >= 0.
                    && contact.height.is_finite()
                    && contact.height >= 0.
                    && contact.radius_growth.is_finite()
                    && contact.height_growth.is_finite()
                    && match contact.shape {
                        HitShape::Ring { width } => width.is_finite(),
                        _ => true,
                    }
                    && contact.offset.iter().all(|v| v.is_finite()),
                "invalid projectile contact"
            );
        }
        if let Some(seal) = self.effects.seal {
            seal.validate()?;
            ensure!(self.contact.is_some(), "projectile seal has no contact");
        }
        if let Some(animation) = self.effects.departure_animation {
            animation.validate()?;
            ensure!(
                self.motion.departure.is_some(),
                "projectile departure animation has no departure"
            );
        }
        if self.effects.rebound_projectile.is_some() {
            ensure!(
                self.motion
                    .response
                    .is_some_and(|response| response.ricochet),
                "follow-up projectile requires a contact ricochet"
            );
        }
        Ok(())
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct ProjectileFrame {
    pub id: ProjectileId,
    pub owner: ActorId,
    pub target: ActorId,
    pub position: [f32; 3],
    /// Current world-space flight vector for attached effect orientation.
    pub velocity: [f32; 3],
    pub heading: f32,
    /// The age just observed by this update, independent of the action's age.
    pub age: u32,
    pub contact_active: bool,
    /// A clash disarms contact without stopping the object's motion or lifetime.
    pub disarmed: bool,
    pub shadow: Option<ProjectileShadow>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Rebound {
    Contact,
    Ground,
    Bounce,
}

#[derive(Clone)]
pub(crate) struct Projectile {
    pub definition: Arc<ProjectileDefinition>,
    pub action: ActionId,
    pub frame: ProjectileFrame,
    pub velocity: [f32; 3],
    acceleration: [f32; 3],
    age: u32,
    pub retiring: bool,
    pub radius: f32,
    pub height: f32,
    contact_received: bool,
    deflected: bool,
    seal_target: Option<ActorId>,
    rebound_target: Option<ActorId>,
    bounce: bool,
    ricocheted: bool,
    pub departed: bool,
    rebound: Option<Rebound>,
    pub attack_power: u16,
    /// A spell projectile can outlive its volley and still reads live casting power.
    pub from_spell: bool,
    pub target_point: [f32; 3],
    pub pending_launch: bool,
    ground_emitted: bool,
    cooldowns: Vec<u8>,
    hits: Vec<u8>,
}

impl Projectile {
    pub fn new(
        definition: Arc<ProjectileDefinition>,
        action: ActionId,
        frame: ProjectileFrame,
        actor_count: usize,
    ) -> Self {
        Self {
            // Launch applies the heading after sampling local jitter.
            velocity: definition.velocity,
            acceleration: if definition.motion.world_direction {
                definition.acceleration
            } else {
                rotate(definition.acceleration, frame.heading)
            },
            radius: definition.contact.as_ref().map_or(0., |c| c.radius),
            height: definition.contact.as_ref().map_or(0., |c| c.height),
            bounce: definition
                .motion
                .response
                .is_some_and(|response| response.bounce),
            ricocheted: false,
            departed: false,
            rebound: None,
            definition,
            action,
            frame,
            age: 0,
            retiring: false,
            contact_received: false,
            deflected: false,
            seal_target: None,
            rebound_target: None,
            attack_power: 100,
            from_spell: false,
            target_point: [0.; 3],
            pending_launch: false,
            ground_emitted: false,
            cooldowns: vec![0; actor_count],
            hits: vec![0; actor_count],
        }
    }

    /// Resolve launch motion and birth feedback once, at emission.
    pub fn initialize(
        &mut self,
        cues: &mut Vec<Cue>,
        draw: impl FnMut(usize, f32) -> Result<u16>,
        direction: Option<[f32; 3]>,
    ) -> Result<Option<crate::EffectRequest>> {
        // Consume jitter in emission order even when cone aim overrides the result.
        self.prepare_velocity(draw)?;
        Ok(self.finish_launch(cues, direction))
    }

    /// Consume authored jitter in emission order, before any deferred bone sampling.
    pub(crate) fn prepare_velocity(
        &mut self,
        mut draw: impl FnMut(usize, f32) -> Result<u16>,
    ) -> Result<()> {
        let motion = &self.definition.motion;
        if motion.bone_direction.is_none() && !motion.aim_at_target {
            let mut local_velocity = self.definition.velocity;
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
    ) -> Option<crate::EffectRequest> {
        self.pending_launch = false;
        if let Some(direction) = direction {
            self.velocity = direction;
        } else if self.definition.motion.aim_at_target {
            self.velocity = crate::distance::normalize(std::array::from_fn(|axis| {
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
        self.definition
            .birth
            .map(|appearance| crate::EffectRequest {
                owner: self.frame.owner,
                target: self.frame.owner,
                appearance,
                origin: self.frame.position,
                heading: self.frame.heading,
                follow: Some(crate::EffectFollow::Projectile(self.frame.id)),
                scale: 1.,

                tint: Default::default(),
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

    pub fn pending_rebound_target(&self) -> Option<ActorId> {
        self.rebound_target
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
        let fresh = self.age == 0;
        let turn = self.definition.motion.turn;
        if let Some(mut speed) = self.definition.motion.speed {
            if let Some(turn) = turn {
                // The first step in the new direction retains the final braking speed.
                speed -= turn.braking * self.age.min(turn.ticks - 1) as f32;
                speed += turn.acceleration * self.age.saturating_sub(turn.ticks) as f32;
            }
            for axis in 0..3 {
                self.frame.position[axis] += self.velocity[axis] * speed;
            }
        } else {
            for axis in 0..3 {
                self.frame.position[axis] += self.velocity[axis];
                self.velocity[axis] += self.acceleration[axis];
            }
        }
        if turn.is_some_and(|turn| self.age + 1 == turn.ticks) {
            let direction = [
                self.target_point[0] - self.frame.position[0],
                0.,
                self.target_point[2] - self.frame.position[2],
            ];
            if crate::distance::length(direction) >= 0.5 {
                self.velocity = crate::distance::normalize(direction);
            }
        }
        if let Some(steering) = self.definition.motion.steering
            && self.age >= steering.start
            && steering.end.is_none_or(|end| self.age < end)
        {
            self.velocity = steer_velocity(
                self.velocity,
                std::array::from_fn(|i| self.target_point[i] - self.frame.position[i]),
                steering.blend,
                steering.planar,
            );
        }

        if self.definition.motion.face_velocity && (self.velocity[0] > 0. || self.velocity[2] > 0.)
        {
            self.frame.heading = self.velocity[0].atan2(self.velocity[2]).to_degrees();
        }
        if let Some(departure) = self.definition.motion.departure
            && !self.departed
            && self.frame.position[1] < 0.1
        {
            let [x, _, z] = self.frame.position;
            let direction = crate::distance::normalize([
                z - departure.ground_reference[1],
                0.,
                departure.ground_reference[0] - x,
            ]);
            self.velocity = direction.map(|value| value * departure.ground_speed);
            self.departed = true;
        }
        if self.bounce && self.frame.position[1] < 0.1 {
            self.frame.position[1] = 0.;
            self.velocity[1] *= -self.definition.motion.response.unwrap().restitution;
            if self.ricocheted && self.definition.effects.spin_on_rebound {
                self.rebound = Some(Rebound::Bounce);
            }
        }
        if (self.definition.clamp_ground || self.definition.motion.stop_on_ground)
            && self.frame.position[1] < 0.1
        {
            self.frame.position[1] = 0.;
            if self.definition.motion.stop_on_ground {
                self.velocity = [0.; 3];
            }
        }
        ensure!(
            self.frame
                .position
                .iter()
                .chain(&self.velocity)
                .all(|v| v.is_finite()),
            "projectile motion overflow"
        );
        self.frame.age = self.age;
        if let Some(reset) = self.definition.motion.velocity_reset
            && self.age == reset.age
        {
            self.velocity = self
                .acceleration
                .map(|value| value * reset.acceleration_scale);
        }
        let active = self
            .definition
            .active
            .is_none_or(|[start, end]| (start..=end).contains(&self.age));
        if let Some(departure) = self.definition.motion.departure
            && active
            && self.contact_received
            && !self.ricocheted
            && !self.departed
        {
            let direction = crate::distance::normalize([
                self.target_point[0] - self.frame.position[0],
                0.,
                self.target_point[2] - self.frame.position[2],
            ]);
            self.velocity = direction.map(|value| value * departure.return_speed);
            self.velocity[1] = departure.jump_speed;
            self.ricocheted = true;
            self.frame.disarmed = true;
        }
        if active
            && let Some(response) = self.definition.motion.response
            && ((((response.ricochet && self.contact_received)
                || (response.ricochet_on_deflect && self.deflected))
                && !self.ricocheted)
                || (response.ground_ricochet && self.frame.position[1] < 0.1))
        {
            let contact = ((response.ricochet && self.contact_received)
                || (response.ricochet_on_deflect && self.deflected))
                && !self.ricocheted;
            let mut planar = [self.velocity[0], 0., self.velocity[2]];
            if crate::distance::length(planar) >= 0.1 {
                planar = crate::distance::normalize(planar);
            }
            self.velocity = planar.map(|value| value * if contact { -2. } else { 2. });
            self.velocity[1] = 9.;
            ensure!(
                self.velocity.iter().all(|value| value.is_finite()),
                "projectile response overflow"
            );
            self.acceleration = [0., -0.3, 0.];
            self.ricocheted = true;
            if contact {
                self.bounce = true;
            }
            if self.definition.effects.spin_on_rebound {
                self.rebound = Some(if contact {
                    Rebound::Contact
                } else {
                    Rebound::Ground
                });
            }
            self.frame.disarmed = true;
        }
        self.frame.velocity = self.velocity;
        self.frame.contact_active = active && self.age != 0 && !self.frame.disarmed;
        let contact_retirement =
            active
                && self.contact_received
                && (self.ricocheted
                    || self.definition.motion.response.is_none_or(|response| {
                        !response.ricochet && !response.ricochet_on_deflect
                    }))
                && self
                    .definition
                    .contact
                    .as_ref()
                    .is_some_and(|c| !c.survives_contact);
        if let Some(contact) = &self.definition.contact {
            self.radius += contact.radius_growth;
            self.height += contact.height_growth;
            ensure!(
                self.radius.is_finite() && self.height.is_finite(),
                "projectile contact growth overflow"
            );
            for cooldown in &mut self.cooldowns {
                *cooldown = cooldown.saturating_sub(1);
            }
        }

        // Publish contacts and the final pose before retirement on the next update.
        self.retiring = !fresh
            && (contact_retirement
                || self
                    .definition
                    .lifetime
                    .is_some_and(|duration| self.age >= duration)
                || (!self.definition.motion.unlimited_range
                    && self.frame.position[0].hypot(self.frame.position[2]) > 1350.)
                || self.frame.position[1] < -49.9);
        self.age = self.age.saturating_add(1);
        Ok(())
    }

    pub fn effects(&mut self) -> Vec<crate::EffectRequest> {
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

    fn effect(&self, appearance: EffectAppearance, origin: [f32; 3]) -> crate::EffectRequest {
        crate::EffectRequest {
            owner: self.frame.owner,
            target: self.frame.owner,
            appearance,
            origin,
            heading: self.frame.heading,
            follow: None,
            scale: 1.,

            tint: Default::default(),
        }
    }

    pub fn clash(&mut self) {
        self.frame.disarmed = true;
        self.frame.contact_active = false;
        self.contact_received = true;
        self.deflected = true;
    }

    pub fn can_hit(&self, actor: ActorId) -> bool {
        self.cooldowns[actor.index()] == 0 && self.has_hits_left(actor)
    }

    /// A repeating projectile can still be part of a combo during its cooldown.
    pub(crate) fn has_pending_hit(&self, actor: ActorId) -> bool {
        // The next contact visit decrements cooldown before testing collision.
        let wait = self.cooldowns[actor.index()].saturating_sub(1);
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
                contact.repeat_limit == 0 || self.hits[actor.index()] < contact.repeat_limit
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
        self.cooldowns[actor.index()] = self.definition.contact.as_ref().unwrap().cooldown;
        self.hits[actor.index()] = self.hits[actor.index()].saturating_add(1);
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
    let distance = crate::distance::length(offset);
    if distance < minimum_distance {
        return direction;
    }
    let desired = offset.map(|value| value / distance);
    let next = std::array::from_fn(|axis| direction[axis] * (1. - blend) + desired[axis] * blend);
    let length = crate::distance::length(next);
    if length < 0.1 {
        direction
    } else {
        next.map(|value| value / length)
    }
}

fn rotate([x, y, z]: [f32; 3], heading: f32) -> [f32; 3] {
    crate::geometry::rotate([x, y, z], heading)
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
