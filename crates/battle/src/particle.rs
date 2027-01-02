//! Particle motion and lifetime.
#[cfg(feature = "test-support")]
pub mod observed;
use crate::prelude::*;
use crate::{
    BattleFrame, EffectFollow, EffectModelParent, EffectRequest, Effects, geometry::rotate,
};
use ParticleGeometry::*;
use resonance_content::animation::Matrix;
use resonance_content::battle_effect::{
    SourceBank, UvAnimation, UvChange, declaration::Declaration,
};

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub struct ParticleId(pub(crate) i32);

pub use resonance_content::battle_effect::{ParticleGeometry, ParticleState, ParticleTemplate};

/// A sampled origin follows position only, without inheriting the parent's rotation or scale.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct ParticleOriginAttachment {
    pub follow: EffectFollow,
    pub model_ground_relative: bool,
}

impl ParticleOriginAttachment {
    pub fn position(self, frame: &BattleFrame) -> Option<[f32; 3]> {
        self.follow.particle_position(frame)
    }
}

/// Keep the exact admitted template alive when a particle outlasts its emitter.
#[derive(Debug, Clone)]
pub struct ParticleDefinition {
    pub member: u16,
    pub model: Option<resonance_content::battle_effect::ModelBinding>,
    source: Arc<SourceBank>,
    slot: u8,
}

impl ParticleDefinition {
    pub fn template(&self) -> &ParticleTemplate {
        self.source.actors[usize::from(self.slot)]
            .template()
            .expect("admitted particle")
    }

    #[cfg(test)]
    pub(crate) fn template_mut(&mut self) -> &mut ParticleTemplate {
        Arc::make_mut(&mut self.source).actors[usize::from(self.slot)]
            .template_mut()
            .unwrap()
    }

    pub(crate) fn bind(source: &Arc<SourceBank>, slot: u8) -> Self {
        let model = match source.actors[usize::from(slot)] {
            Declaration::ModelParticle { binding, .. } => Some(binding),
            _ => None,
        };
        Self {
            member: slot.into(),
            model,
            source: source.clone(),
            slot,
        }
    }

    pub fn named_sprite(source: &Arc<SourceBank>, name: &str) -> Result<Self> {
        let (slot, _) = source.named_particle(name)?;
        Ok(Self {
            model: None,
            ..Self::bind(source, slot)
        })
    }

    pub(crate) fn integrates_jerk(&self) -> bool {
        let data = self.template();
        !data.origin_motion && !matches!(data.state.geometry, BillboardTrail { .. })
    }

    pub(crate) fn validate(&self) -> Result<()> {
        let data = self.template();
        data.validate()?;
        (data.periodic_effect.is_none() || self.model.is_some())
            .require("periodic effect requires a model particle")?;
        ((self.model.is_some() || data.model_elevation.is_none())
            && (!data.follow_orientation
                || self.model.is_some()
                || matches!(data.state.geometry, Quad { .. })))
        .require("particle model placement requires a model binding")
    }
}

/// The emitter's relationship to its owner at birth. A particle can
/// outlive the attack or aura that produced it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ParticleSource {
    Independent,
    Action,
    Passive,
}

#[derive(Debug, Clone, PartialEq)]
pub struct ParticleFrame {
    pub id: ParticleId,
    pub owner: ActorId,
    /// Element captured when the originating effect began.
    pub element: Option<crate::Element>,
    pub source: ParticleSource,
    pub owner_bone: Option<u8>,
    pub draw_after: Option<ActorId>,
    pub resource: crate::ResourceId,
    pub member: u16,
    pub origin: [f32; 3],
    /// Bone or weapon binding sampled this update; absent while its clock is held.
    pub origin_attachment: Option<ParticleOriginAttachment>,
    pub heading: f32,
    pub state: ParticleState,
    /// Signed UV travel distinguishes scrolling across a wrap from an atlas change.
    pub scroll: Option<ParticleScroll>,
    pub uv_offset: [f32; 2],
    pub model: Option<crate::EffectModelFrame>,
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct ParticleScroll {
    travel: [i64; 2],
    origin: Option<[i16; 2]>,
}

impl ParticleFrame {
    /// Fractional displacement from the integer UV rectangle of this visit.
    pub fn scroll_offset(&self, next: &Self, alpha: f32) -> [f32; 2] {
        let Some(to) = next.scroll else {
            return [0.; 2];
        };
        let from = self.scroll.map_or([0; 2], |scroll| scroll.travel);
        std::array::from_fn(|axis| {
            let delta = (to.travel[axis] - from[axis]) as f32;
            let start = f32::from(self.state.uv[axis]);
            if alpha >= 1. {
                return f32::from(next.state.uv[axis]) - start;
            }
            if let Some(origin) = to.origin {
                let origin = f32::from(origin[axis]);
                let extent = f32::from(self.state.uv[axis + 2]);
                // The first scroll can select a different rectangle at the tick boundary.
                if extent <= 0. || start != origin + (from[axis].rem_euclid(extent as i64)) as f32 {
                    return 0.;
                }
                return origin + (start - origin + delta * alpha).rem_euclid(extent) - start;
            }
            delta * alpha
        })
    }
}

state_record! {
    #[derive(Clone)]
    pub(crate) struct Particle {
        fn new(
            id: ParticleId,
            definition: ParticleDefinition,
            request: &EffectRequest,
            state: ParticleState,
            model: Option<crate::PreparedEffectModel>,
        ) -> Self {
            let data = definition.template();
        }

        pub frame: ParticleFrame = ParticleFrame {
            id,
            owner: request.owner,
            element: request.element,
            source: ParticleSource::Independent,
            owner_bone: data.owner_bone,
            draw_after: data.draw_after_target.then_some(request.target),
            resource: request.appearance.resource,
            member: definition.member,
            origin: request.origin,
            origin_attachment: None,
            heading: request.heading,
            scroll: None,
            uv_offset: [0.; 2],
            state,
            model: None,
        },
        pub follow: Option<EffectFollow>,
        /// Last position sampled for orientation; held while orientation following is disabled.
        pub(crate) orientation_origin: [f32; 3] = request.origin,
        target: ActorId = request.target,
        pub model: Option<crate::PreparedEffectModel> = model,
        pub model_secondary: Vec<resonance_content::secondary_motion::Simulation>,
        model_parent: Option<(ParticleId, u8)>,
        pub(crate) jerk: [f32; 3] = data.jerk,
        pub(crate) orbit_velocity: [f32; 3] = data.orbit_velocity,
        // These callbacks update the live instance without copying its template.
        pub(crate) follow_orientation: bool = data.follow_orientation,
        pub(crate) lifetime: Option<u32> = data.lifetime,
        pub(crate) fade_from: u32 = data.fade_from,
        /// Completed motion updates; zero also means the particle is not yet visible.
        pub(crate) age: u32,
        pub(crate) fade: [u8; 4] = data.fade,
        uv_frame: usize,
        uv_elapsed: u32,
        floor_effect_emitted: bool,
        pub definition: ParticleDefinition = definition,
    }
}

pub(crate) fn follow_angles(direction: [f32; 3], model: bool) -> [f32; 2] {
    let [x, y, z] = crate::distance::normalize(direction);
    let y = y.clamp(-1., 1.);
    let pitch = if model {
        y.acos().to_degrees() + 180.
    } else {
        -y.asin().to_degrees()
    };
    [pitch, x.atan2(z).to_degrees()]
}

impl Particle {
    pub(crate) fn publish(self, effects: &mut Effects) -> ParticleId {
        let id = self.frame.id;
        effects.particles.insert(id, self);
        id
    }

    pub(crate) fn attach(
        &mut self,
        effects: &Effects,
        parent: ParticleId,
        joint: u8,
    ) -> Result<()> {
        (parent < self.frame.id).require("model attachment requires an earlier birth")?;
        effects
            .particles
            .get(&parent)
            .and_then(|particle| particle.model.as_ref())
            .context("model attachment parent is unavailable")?
            .attachment_bone(joint)?;
        self.model
            .is_some()
            .require("model attachment requires a model")?;
        self.model_parent = Some((parent, joint));
        Ok(())
    }

    fn step(
        &mut self,
        followed_origin: Option<[f32; 3]>,
        model_parent: Option<(EffectModelParent, Matrix)>,
    ) -> Result<Option<EffectRequest>> {
        let fresh = self.age == 0;
        if fresh {
            let state = &mut self.frame.state;
            if self.definition.template().owner_bone.is_none() {
                for vector in [
                    &mut state.offset,
                    &mut state.velocity,
                    &mut state.acceleration,
                ] {
                    *vector = rotate(*vector, self.frame.heading);
                }
            }
            if let MotionTrail { points, .. } = &mut state.geometry
                && let Some(launch) = points.first_mut()
            {
                // Include the final birth offset before the first velocity step.
                add(launch, state.offset);
            }
            if !self.definition.template().gradient {
                state.colors[1] = state.colors[0];
            }
        }
        self.advance_uv(fresh)?;
        let data = self.definition.template();
        let state = &mut self.frame.state;
        let position = if data.origin_motion {
            &mut self.frame.origin
        } else {
            &mut state.offset
        };
        add(position, state.velocity);
        add(&mut state.velocity, state.acceleration);
        if self.definition.integrates_jerk() {
            add(&mut state.acceleration, self.jerk);
        }
        let mut child_member = None;
        self.frame.origin_attachment = followed_origin
            .and(self.follow)
            .filter(|follow| {
                self.frame.owner_bone.is_none()
                    && model_parent.is_none()
                    && matches!(
                        follow,
                        EffectFollow::Bone { .. } | EffectFollow::Weapon { .. }
                    )
            })
            .map(|follow| ParticleOriginAttachment {
                follow,
                model_ground_relative: data.model_ground_relative,
            });
        if let Some(origin) = followed_origin {
            self.frame.origin = origin;
        }
        if !data.follow_origin
            && let Some(restitution) = data.ground_restitution
        {
            let y = self.frame.origin[1] + state.offset[1];
            if y < 0. {
                state.offset[1] -= y;
                state.velocity[1] *= -restitution;
                child_member = data.bounce_effect;
            }
        }
        if data.ground_clamp {
            state.offset[1] = state.offset[1].max(-self.frame.origin[1]);
        }
        if !self.floor_effect_emitted
            && self.frame.origin[1] + state.offset[1] < 0.
            && let Some(member) = data.floor_effect
        {
            child_member = Some(member);
            self.floor_effect_emitted = true;
        }
        if let Some(effect) = data.periodic_effect
            && self.age.is_multiple_of(u32::from(effect.interval))
        {
            child_member = Some(effect.member);
        }
        if self.follow_orientation {
            let delta: [f32; 3] =
                std::array::from_fn(|i| self.frame.origin[i] - self.orientation_origin[i]);
            if crate::distance::length(delta) >= 0.1 {
                [state.angles[0], state.angles[1]] = follow_angles(delta, true);
            }
            self.orientation_origin = self.frame.origin;
        } else if !data.fixed_orientation {
            add(&mut state.angles, state.angular_velocity);
            if data.linear_orbit || matches!(state.geometry, Quad { .. }) {
                add(&mut state.orbit, self.orbit_velocity);
            } else {
                state.orbit[0] += state.orbit[1];
            }
        }
        let accelerates = data
            .geometry_acceleration_until
            .is_none_or(|until| self.age < until);
        match &mut state.geometry {
            BillboardTrail {
                radius,
                radius_velocity,
                ..
            } => {
                *radius += *radius_velocity;
            }
            Ribbon {
                phase,
                phase_period,
                ..
            } => {
                if *phase_period != 0
                    && self
                        .age
                        .is_multiple_of(u32::from(phase_period.unsigned_abs()))
                {
                    *phase = phase.wrapping_add(1);
                }
            }
            MotionTrail { points, .. } => {
                // Birth modifiers can override the number of segments.
                let last = points.first().copied().unwrap_or(self.frame.origin);
                points.resize(usize::from(state.geometry_count) + 1, last);
                points.rotate_right(1);
                points[0] = std::array::from_fn(|i| self.frame.origin[i] + state.offset[i]);
            }
            geometry @ (Size { .. } | Spiral { .. }) => {
                let [value, velocity, acceleration] = size_motion(geometry).unwrap();
                add(value, *velocity);
                if accelerates {
                    add(velocity, *acceleration);
                }
            }
            Quad { vertices, velocity } => {
                if accelerates {
                    for (value, velocity) in vertices.iter_mut().zip(velocity) {
                        add(value, *velocity);
                    }
                }
            }
        }
        let brightens = state.brighten_until.is_some_and(|until| self.age < until);
        if brightens || self.age >= self.fade_from {
            let delta = if brightens {
                state.brighten.map(i32::from)
            } else {
                self.fade.map(|v| -i32::from(v))
            };
            for (index, color) in state.colors.iter_mut().enumerate() {
                if brightens && index == 1 && data.brighten_primary_only {
                    continue;
                }
                for (component, delta) in color.iter_mut().zip(delta) {
                    *component = (i32::from(*component) + delta).clamp(0, 255) as i16;
                }
            }
        }
        self.age = self.age.saturating_add(1);
        (state.finite() && crate::action::finite(self.frame.origin))
            .require("particle motion overflow")?;
        if let Some(model) = &mut self.model {
            let binding = self.definition.model;
            let detached_animation = !data.follow_origin
                && binding.is_some_and(|b| b.animation.is_some() && !b.program_animation);
            if !fresh || detached_animation {
                model.advance()?;
            }
            if binding.and_then(|b| b.reverse_at).map(u32::from) == Some(self.age - 1) {
                // Playback changes take effect after the current displayed pose.
                model.reverse();
            }
        }
        self.sample_model(model_parent, true)?;
        Ok(child_member.map(|member| {
            let frame = &self.frame;
            let position = std::array::from_fn(|i| frame.origin[i] + frame.state.offset[i]);
            crate::EffectAppearance {
                resource: frame.resource,
                member,
            }
            .at(frame.owner, self.target, position, frame.heading)
            .with_element(frame.element)
        }))
    }

    fn sample_model(
        &mut self,
        parent: Option<(EffectModelParent, Matrix)>,
        advance: bool,
    ) -> Result<()> {
        if let Some(model) = &self.model {
            self.frame.model = Some(model.sample(
                &self.frame,
                &mut self.model_secondary,
                self.definition.template().model_elevation,
                self.definition.template().model_ground_relative,
                parent,
                advance,
            )?);
        }
        Ok(())
    }
}

impl Particle {
    fn advance_uv(&mut self, fresh: bool) -> Result<()> {
        let Some(animation) = &self.definition.template().uv_animation else {
            return Ok(());
        };
        let state = &mut self.frame.state;
        if !fresh {
            self.uv_elapsed = self.uv_elapsed.saturating_add(1);
        }
        match animation {
            UvAnimation::Frames { frames, loop_start } => {
                if !fresh {
                    if self.uv_elapsed < frames[self.uv_frame].duration {
                        return Ok(());
                    }
                    if self.uv_frame + 1 < frames.len() {
                        self.uv_frame += 1;
                    } else if let Some(start) = loop_start {
                        self.uv_frame = *start;
                    } else {
                        return Ok(());
                    }
                    self.uv_elapsed = 0;
                }
                match frames[self.uv_frame].change {
                    UvChange::Rectangle { rect } => state.uv = rect,
                    UvChange::Palette { index } => state.palettes[0] = index,
                }
            }
            UvAnimation::Scroll {
                origin,
                step,
                interval,
            } if !fresh && self.uv_elapsed >= *interval => {
                self.uv_elapsed = 0;
                let scroll = self.frame.scroll.get_or_insert(ParticleScroll {
                    travel: [0; 2],
                    origin: self.definition.model.is_none().then_some(*origin),
                });
                for axis in 0..2 {
                    scroll.travel[axis] += i64::from(step[axis]);
                    if self.definition.model.is_some() {
                        state.uv[axis] = state.uv[axis].wrapping_add(step[axis]);
                        continue;
                    }
                    let extent = i64::from(state.uv[axis + 2]);
                    (extent > 0).require("nonpositive particle UV scroll extent")?;
                    state.uv[axis] = (i64::from(origin[axis])
                        + scroll.travel[axis].rem_euclid(extent))
                    .try_into()
                    .context("particle UV scroll exceeds coordinate range")?;
                }
            }
            _ => {}
        }
        Ok(())
    }
}

/// The same dimensions accept birth settings, sums and later motion edits.
pub(crate) fn size_motion(geometry: &mut ParticleGeometry) -> Option<[&mut [f32; 3]; 3]> {
    match geometry {
        ParticleGeometry::Size {
            value,
            velocity,
            acceleration,
        }
        | ParticleGeometry::Spiral {
            value,
            velocity,
            acceleration,
            ..
        } => Some([value, velocity, acceleration]),
        _ => None,
    }
}

pub(crate) fn add(value: &mut [f32; 3], delta: [f32; 3]) {
    for i in 0..3 {
        value[i] += delta[i];
    }
}

pub(crate) fn apply_scale(state: &mut ParticleState, scale: f32) -> Result<()> {
    let multiply = |v: &mut [f32; 3]| v.iter_mut().for_each(|x| *x *= scale);
    multiply(&mut state.offset);
    match &mut state.geometry {
        BillboardTrail {
            size,
            radius,
            radius_velocity,
            segment_size_step,
            ..
        } => {
            size.iter_mut().for_each(|v| *v *= scale);
            *radius *= scale;
            *radius_velocity *= scale;
            multiply(segment_size_step);
        }
        Ribbon {
            length,
            width,
            jitter,
            ..
        } => {
            *length *= scale;
            *width *= scale;
            *jitter *= scale;
        }
        MotionTrail { width, .. } => *width *= scale,
        geometry @ (Size { .. } | Spiral { .. }) => {
            size_motion(geometry)
                .unwrap()
                .into_iter()
                .for_each(multiply);
        }
        Quad { vertices, velocity } => {
            for vector in vertices.iter_mut().chain(velocity.iter_mut()) {
                multiply(vector);
            }
            multiply(&mut state.orbit);
        }
    }
    state.finite().require("particle scale overflow")
}

impl Effects {
    /// Resolve the model once. Unavailable equipment has no instance or ID,
    /// but a model selection still requires the source animation binding.
    pub(crate) fn prepare_particle(
        &mut self,
        definition: ParticleDefinition,
        request: &EffectRequest,
        require_model: bool,
    ) -> Result<Option<Particle>> {
        let mut model = definition.model.and_then(|binding| {
            self.model(request.appearance.resource, request.owner, binding.slot)
                .cloned()
        });
        if definition.model.is_some() && model.is_none() && !require_model {
            return Ok(None);
        }
        // Reserve an ID before applying overrides and parent bindings. Only publish
        // after those succeed, so an error never exposes a partial spawn.
        let id = ParticleId(self.next_particle);
        self.next_particle = self
            .next_particle
            .checked_add(1)
            .ok_or_else(|| anyhow::anyhow!("battle particle handle exhausted"))?;
        let data = definition.template();
        let mut state = data.state.clone();
        if let MotionTrail { points, .. } = &mut state.geometry {
            // The first follow sample can already be a step past the launch point.
            points.push(request.origin);
        }
        if let Some(binding) = definition.model {
            if data.owner_bone.is_none() {
                state.angles[1] += request.heading;
            }
            let model = model.as_mut().context("unprepared particle model")?;
            if let Some(animation) = binding.animation {
                model.play_repeating(animation, binding.repeat)?;
            }
        }
        Ok(Some(Particle::new(id, definition, request, state, model)))
    }

    fn particle_parent_world(
        &self,
        particle: &Particle,
        frame: &BattleFrame,
    ) -> Result<Option<(EffectModelParent, Matrix)>> {
        let (source, world, joint) = if let Some(bone) = particle
            .frame
            .owner_bone
            .filter(|_| particle.model.is_some())
        {
            particle
                .model_parent
                .is_none()
                .require("model has two attachment parents")?;
            let actor = particle.frame.owner;
            let model = frame
                .models
                .iter()
                .find(|model| model.actor == actor)
                .context("model particle owner is unavailable")?;
            let bone = usize::from(bone);
            let joint = model
                .bones
                .get(bone)
                .context("model particle owner bone is unavailable")?;
            (EffectModelParent::Actor { actor, bone }, model.world, joint)
        } else if let Some((id, joint)) = particle.model_parent {
            let parent = self
                .particles
                .get(&id)
                .context("model attachment parent expired")?;
            let bone = parent
                .model
                .as_ref()
                .context("model attachment parent has no model")?
                .attachment_bone(joint)?;
            let pose = parent
                .frame
                .model
                .as_ref()
                .context("model attachment parent has no pose")?;
            let joint = pose
                .bones
                .get(bone)
                .context("model attachment joint has no pose")?;
            (
                EffectModelParent::Particle { particle: id, bone },
                pose.world,
                joint,
            )
        } else {
            return Ok(None);
        };
        let transform =
            glam::Mat4::from_cols_array_2d(&world) * glam::Mat4::from_cols_array_2d(joint);
        Ok(Some((source, transform.to_cols_array_2d())))
    }

    #[cfg(test)]
    pub(crate) fn advance_particles(&mut self, frame: &BattleFrame) -> Result<()> {
        self.advance_particles_filtered(frame, false)
    }

    pub(crate) fn advance_particles_filtered(
        &mut self,
        frame: &BattleFrame,
        only_pause_effects: bool,
    ) -> Result<()> {
        // IDs increase with every birth. Resuming just past this ID visits new
        // children after all existing siblings and ignores failed births.
        use std::ops::Bound::{Excluded, Unbounded};
        let mut next = Unbounded;
        while let Some((&id, particle)) = self.particles.range((next, Unbounded)).next() {
            next = Excluded(id);
            let data = particle.definition.template();
            let frozen = only_pause_effects && !data.during_pause;
            if frozen && particle.age == 0 {
                continue;
            }
            if !frozen
                && particle
                    .lifetime
                    .is_some_and(|duration| particle.age >= duration)
            {
                self.particles.remove(&id);
                continue;
            }
            let result = self
                .particle_parent_world(particle, frame)
                .and_then(|parent| {
                    let particle = self.particles.get_mut(&id).unwrap();
                    if frozen {
                        if parent.is_some() {
                            particle.sample_model(parent, false)?;
                        }
                        Ok(None)
                    } else {
                        let origin = particle
                            .follow
                            .and_then(|follow| follow.particle_position(frame));
                        particle.step(origin, parent)
                    }
                });
            match result {
                Ok(Some(request)) => {
                    let result = self.emit_now(&request, frame, crate::effect::Emission::Normal);
                    self.diagnostics.attempt("battle child effect", result)?;
                }
                Ok(None) => {}
                Err(error) => {
                    self.particles.remove(&id);
                    self.diagnostics.report("battle particle", error)?;
                }
            }
        }
        Ok(())
    }

    /// Publish owned particle snapshots while retaining the caller's allocation.
    pub fn write_frames(&self, output: &mut Vec<ParticleFrame>) {
        output.clear();
        output.extend(
            self.particles
                .values()
                .filter(|p| p.age > 0)
                .map(|p| p.frame.clone()),
        );
    }

    pub fn frames(&self) -> Vec<ParticleFrame> {
        let mut frames = Vec::new();
        self.write_frames(&mut frames);
        frames
    }
}

#[cfg(test)]
mod uv_tests;

#[cfg(test)]
mod model_follow_tests;
