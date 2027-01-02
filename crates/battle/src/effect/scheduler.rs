use super::*;
use crate::particle::{Particle, ParticleSource, size_motion};
use resonance_content::Required;
use resonance_content::battle_effect::*;
use std::convert::identity;

/// A muted sound takes no place in the order or duration of its timeline.
pub(super) fn muted(operation: &EffectOperation, bound: impl FnOnce(u16) -> bool) -> bool {
    matches!(operation, EffectOperation::Sound { id, .. } if !bound(*id))
}

impl EffectDefinition {
    /// Timelines are shared between banks; each bank binds its own cues.
    /// An unbound cue never runs, so it takes no part in the schedule order.
    pub(crate) fn validate<'a>(
        &self,
        models: &mut impl FnMut(u8) -> Option<&'a crate::PreparedEffectModel>,
        bound: &impl Fn(u16) -> bool,
    ) -> Result<()> {
        for (&member, definition) in &self.particles {
            definition
                .validate()
                .with_context(|| format!("effect particle {member}"))?;
            // The declaration owns this clip even when a birth selects a variant.
            // Static artwork may come from the owner's equipment at spawn time.
            if let Some(binding) = definition.model
                && let Some(clip) = binding.animation
            {
                models(binding.slot)
                    .with_context(|| format!("unprepared effect model {}", binding.slot))?
                    .validate_clip(clip)?;
            }
        }
        let mut previous = 0;
        let mut draws = 0_u32;
        let mut spawned = Vec::new();
        for event in self.events() {
            if muted(&event.operation, bound) {
                continue;
            }
            (event.at >= previous).require("effect schedule is out of order")?;
            previous = event.at;
            match &event.operation {
                EffectOperation::Unsupported { reason } => anyhow::bail!("{reason}"),
                EffectOperation::Sound { .. } | EffectOperation::Shake { .. } => {}
                EffectOperation::StageTint { duration, .. } => {
                    (*duration > 0).require("zero stage tint duration")?
                }
                EffectOperation::Notice { text } => {
                    (!text.is_empty()).require("empty effect notice")?
                }
                EffectOperation::SetMotion {
                    previous_spawn,
                    motion,
                } => {
                    let index = spawned
                        .len()
                        .checked_sub(*previous_spawn)
                        .context("particle target precedes this program")?;
                    validate_motion(&spawned, index, motion, models)?;
                }
                EffectOperation::Spawn {
                    particle,
                    blend,
                    palette,
                    birth,
                } => {
                    let definition = self
                        .particles
                        .get(particle)
                        .context("unbound effect particle")?;
                    let spawn = Spawn { definition, birth };
                    spawn.validate(&spawned, &mut draws, *blend, *palette, models)?;
                    spawned.push(spawn);
                }
            }
        }
        Ok(())
    }
}

/// A spawn ordinal always names both the declaration and its authored overrides.
/// Keep these together so attachments and motion edits consult the same birth.
struct Spawn<'a> {
    definition: &'a crate::ParticleDefinition,
    birth: &'a ParticleBirth,
}

impl Spawn<'_> {
    fn animated_slot(&self) -> Option<u8> {
        let binding = self
            .definition
            .model
            .filter(|binding| binding.program_animation)?;
        match self.birth.model {
            None => Some(binding.slot),
            Some(choice) if choice.min == choice.max => Some(choice.min as u8),
            _ => None,
        }
    }

    fn validate<'a>(
        &self,
        earlier: &[Spawn<'_>],
        draws: &mut u32,
        blend: Option<ParticleBlend>,
        palette: Option<u8>,
        models: &mut impl FnMut(u8) -> Option<&'a crate::PreparedEffectModel>,
    ) -> Result<()> {
        let Self { definition, birth } = *self;
        let data = definition.template();
        birth.validate()?;
        (has_size_motion(&data.state.geometry)
            || !birth
                .size
                .iter()
                .any(|slot| matches!(slot, Some(Parameter::Sum(_)))))
        .require("summed particle size requires size geometry")?;
        (birth.attachment_bone.is_none()
            || (definition.model.is_none()
                && birth.origin_bone.is_none()
                && (data.owner_bone.is_some() != data.follow_bone.is_some())))
        .require("bone override requires an existing particle attachment")?;
        (birth.origin_bone.is_none()
            || (definition.model.is_none_or(|binding| {
                binding.animation.is_none()
                    && !binding.program_animation
                    && binding.attachment.is_none()
            }) && birth.model_parent.is_none()
                && !data.follow_origin
                && !data.follow_orientation
                && (data.follow_bone.is_none()
                    || (definition.model.is_some() && data.follow_bone == birth.origin_bone))
                && data.owner_bone.is_none()))
        .require(
            "bone birth requires a detached particle or a static model with matching bone follow",
        )?;
        (definition
            .model
            .and_then(|binding| binding.attachment)
            .map(|attachment| attachment.joint)
            == birth.model_parent.map(|parent| parent.joint))
        .require("model attachment has no matching parent binding")?;
        if let Some(parent) = birth.model_parent {
            earlier
                .len()
                .checked_sub(parent.previous_spawn)
                .and_then(|i| earlier.get(i))
                .is_some_and(|spawn| spawn.definition.model.is_some())
                .require("model attachment requires an earlier model birth")?;
        }
        (birth.effect_group.is_none() || data.state.effect_group.is_some())
            .require("effect group has no prepared binding")?;
        *draws = birth.next_draw(*draws)?;
        (blend != Some(ParticleBlend::Subtractive)).require("invalid particle blend")?;
        (definition.model.is_none()
            || (blend.is_none()
                && palette.is_none()
                && birth.palette.is_none()
                && birth.alpha_palette.is_none()))
        .require("model appearance override is unsupported")?;

        validate_geometry(&data.state.geometry, birth)?;
        if let Some(animation) = birth.animation {
            let binding = definition
                .model
                .context("model animation requires a model particle")?;
            let held_default = data.owner_bone.is_some()
                && binding.animation == Some(animation.clip)
                && binding.slot == animation.model
                && binding.repeat
                && animation.repeat
                && binding.attachment.is_none()
                && animation.rate == 0.;
            (binding.program_animation || held_default)
                .require("unbound program-owned model animation")?;
        }
        if let Some(choice) = birth.model {
            let binding = definition
                .model
                .context("model selection requires a model particle")?;
            for slot in (choice.min as u8..=choice.max as u8).step_by(choice.step.max(1.) as usize)
            {
                if slot != binding.slot {
                    models(slot).with_context(|| format!("unprepared effect model {slot}"))?;
                }
                if let Some(animation) = birth.animation {
                    (animation.model == slot)
                        .require("model animation selects a different model")?;
                    models(slot)
                        .context("unprepared animated model")?
                        .validate_clip(animation.clip)?;
                }
            }
        }
        Ok(())
    }
}

fn has_size_motion(geometry: &ParticleGeometry) -> bool {
    matches!(
        geometry,
        ParticleGeometry::Size { .. } | ParticleGeometry::Spiral { .. }
    )
}

fn validate_geometry(geometry: &ParticleGeometry, birth: &ParticleBirth) -> Result<()> {
    use ParticleGeometry::{BillboardTrail, Quad, Ribbon, Spiral};
    let segmented = matches!(geometry, BillboardTrail { .. } | Spiral { .. });
    let ribbon = matches!(geometry, Ribbon { .. });
    let trail = matches!(geometry, BillboardTrail { .. });
    let sized = has_size_motion(geometry);
    (matches!(geometry, Quad { .. })
        || birth
            .vertices
            .iter()
            .chain(&birth.vertex_velocity)
            .flatten()
            .all(Option::is_none))
    .require("vertex edits require a quad")?;
    (!birth.ribbon_depth || ribbon).require("depth modifier requires a ribbon")?;
    (segmented || birth.segment_offset.iter().all(Option::is_none))
        .require("particle has no segmented displacement")?;
    (sized
        || trail
        || (ribbon && birth.size[2].is_none())
        || birth.size.iter().all(Option::is_none))
    .require("particle has no size settings")?;
    // A billboard trail only integrates radius, encoded by the third velocity.
    (sized
        || (birth.size_velocity[..2]
            .iter()
            .chain(&birth.size_acceleration)
            .all(Option::is_none)
            && (trail || birth.size_velocity[2].is_none())))
    .require("particle has no size motion settings")?;
    (segmented || birth.segment_angle_step.is_none()).require("particle has no segment angle")?;
    (ribbon || birth.phase.is_none()).require("particle has no ribbon phase")
}

fn validate_motion<'a>(
    earlier: &[Spawn<'_>],
    spawn: usize,
    motion: &MotionChange,
    models: &mut impl FnMut(u8) -> Option<&'a crate::PreparedEffectModel>,
) -> Result<()> {
    let source = earlier.get(spawn);
    if let Some(animation) = motion.animation {
        animation.validate()?;
        (source.and_then(Spawn::animated_slot) == Some(animation.model))
            .require("delayed animation requires the selected program-owned model")?;
        models(animation.model)
            .context("unprepared animated model")?
            .validate_clip(animation.clip)?;
    }
    let definition = source
        .context("motion edit has no earlier birth")?
        .definition;
    (motion.local_jerk.is_none() || definition.integrates_jerk())
        .require("particle motion does not integrate jerk")?;
    let sizes = [
        &motion.size,
        &motion.size_velocity,
        &motion.size_acceleration,
    ];
    (has_size_motion(&definition.template().state.geometry)
        || sizes.into_iter().flatten().all(Option::is_none))
    .require("size edit requires size geometry")?;
    let components = [
        &motion.offset,
        &motion.velocity,
        &motion.acceleration,
        &motion.angles,
        &motion.angular_velocity,
    ];
    let vectors = [
        motion.local_jerk,
        motion.velocity_scale,
        motion.velocity_add,
        motion.angles_add,
        motion.angular_velocity_add,
    ];
    (components
        .into_iter()
        .chain(sizes)
        .flatten()
        .flatten()
        .all(|value| value.is_finite())
        && vectors.into_iter().flatten().flatten().all(f32::is_finite)
        && motion.forward_motion.is_none_or(|forward| {
            forward.velocity.is_none_or(f32::is_finite)
                && forward.acceleration.is_none_or(f32::is_finite)
        }))
    .require("nonfinite particle motion edit")
}

impl Active {
    /// Execute due events and return whether delayed work remains.
    pub(super) fn step(
        &mut self,
        effects: &mut Effects,
        frame: &BattleFrame,
        initialize: Option<&EffectRequest>,
    ) -> Result<bool> {
        use EffectOperation::*;
        let anchor = initialize
            .and_then(|request| Some((request.follow?.particle_position(frame)?, request.origin)));
        let program = self.definition.clone();
        while let Some(event) = program.events().get(self.next) {
            // Muted cues are omitted without extending the emitter's lifetime.
            if muted(&event.operation, |id| {
                effects.banks[&self.request.appearance.resource]
                    .sound(id)
                    .is_some()
            }) {
                self.next += 1;
                continue;
            }
            if event.at > self.age {
                self.age += 1;
                return Ok(true);
            }
            self.next += 1;
            match event.operation {
                Unsupported { ref reason } => anyhow::bail!("{reason}"),
                Notice { ref text } => {
                    effects
                        .cues
                        .push(Cue::effect_notice(self.request.owner, text, 90))
                }
                Shake {
                    duration,
                    amplitude,
                } => effects.cues.push(Cue::Shake {
                    duration,
                    amplitude,
                }),
                StageTint { color, duration } => {
                    effects
                        .cues
                        .push(Cue::StageTint(crate::StageTint { color, duration }));
                }
                Sound { id, priority } => {
                    let EffectRequest {
                        owner,
                        origin,
                        appearance,
                        ..
                    } = self.request;
                    if let Some(sound) = effects.banks[&appearance.resource].sound(id) {
                        effects
                            .cues
                            .push(Cue::sound(owner, sound, origin, priority));
                    }
                }
                SetMotion {
                    previous_spawn,
                    ref motion,
                } => {
                    if let Some(handle) = self.spawned[self.spawned.len() - previous_spawn]
                        && let Some(particle) = effects.particles.get_mut(&handle)
                    {
                        apply_motion(particle, motion)?;
                    }
                }
                Spawn {
                    particle,
                    blend,
                    palette,
                    ref birth,
                } => {
                    let birth = self.spawn(effects, frame, particle, blend, palette, birth)?;
                    let handle = birth.map(|mut particle| {
                        // Only initialized followers adopt the live pose immediately.
                        // Dormant model orientation keeps the emission point.
                        if let Some((origin, launch)) = anchor
                            && particle.follow == self.request.follow
                        {
                            particle.frame.origin = origin;
                            particle.orientation_origin =
                                if particle.model.is_some() && !particle.follow_orientation {
                                    launch
                                } else {
                                    origin
                                };
                        }
                        particle.publish(effects)
                    });
                    self.spawned.push(handle);
                }
            }
        }
        Ok(false)
    }

    fn spawn(
        &mut self,
        effects: &mut Effects,
        frame: &BattleFrame,
        particle: u8,
        blend: Option<ParticleBlend>,
        palette: Option<u8>,
        birth: &ParticleBirth,
    ) -> Result<Option<Particle>> {
        let definition = &self.definition.particles[&particle];
        let bone_anchor = |bone| match self.request.follow {
            Some(EffectFollow::Weapon {
                actor, resource, ..
            }) => EffectFollow::Weapon {
                actor,
                resource,
                bone: Some(bone),
            },
            _ => EffectFollow::Bone {
                actor: self.request.owner,
                bone,
            },
        };
        let bone_follow = definition
            .template()
            .follow_bone
            .map(|bone| bone_anchor(birth.attachment_bone.unwrap_or(bone)));
        let origin = if let Some(follow) = birth.origin_bone.map(bone_anchor).or(bone_follow) {
            (if bone_follow.is_some() {
                follow.particle_position(frame)
            } else {
                follow.position(frame)
            })
            .context("particle attachment has no owner bone pose")?
        } else {
            self.request.origin
        };
        #[cfg(feature = "test-support")]
        let recorded = effects.recorded_births.take(self, particle, birth)?;
        let first_draw = self.samples.len();
        for _ in 0..birth.random_draws {
            self.samples.push(unit(&mut effects.random));
        }
        #[cfg(feature = "test-support")]
        if let Some(recorded) = &recorded {
            self.samples[first_draw..].copy_from_slice(&recorded.samples);
        }
        // Missing equipment still consumes its timeline index and random draws.
        let request = EffectRequest {
            origin,
            ..self.request
        };
        let Some(mut particle) =
            effects.prepare_particle(definition.clone(), &request, birth.model.is_some())?
        else {
            return Ok(None);
        };
        particle.frame.source = match self.emission {
            Emission::Passive => ParticleSource::Passive,
            _ if self.action.is_some() => ParticleSource::Action,
            _ => ParticleSource::Independent,
        };
        #[cfg(feature = "test-support")]
        if let Some(recorded) = recorded
            && let Some(ordinal) = recorded.model_ordinal
        {
            effects
                .recorded_births
                .identities
                .insert(particle.frame.id, ordinal);
        }
        if let Some(bone) = &mut particle.frame.owner_bone {
            *bone = birth.attachment_bone.unwrap_or(*bone);
        }
        let state = &mut particle.frame.state;
        state.blend = blend.or(state.blend);
        state.palettes[0] = palette.unwrap_or(state.palettes[0]);
        particle.follow = bone_follow.or(self
            .request
            .follow
            .filter(|_| definition.template().follow_origin));
        let mut samples = BirthSamples {
            random: &mut effects.random,
            shared: &self.samples,
            first_draw,
        };
        samples.apply(&mut particle, birth);
        let model = particle.model.is_some() || birth.model.is_some();
        if particle.follow_orientation
            && let Some(direction) = self.direction
            && (model || direction[0] != 0. || direction[2] != 0.)
            && crate::distance::length(direction) > 0.1
        {
            let angles = &mut particle.frame.state.angles;
            [angles[0], angles[1]] = crate::particle::follow_angles(direction, model);
        }
        if let Some(choice) = birth.model {
            let slot = samples.sample(choice) as u8;
            let binding = definition.model.context("particle has no model binding")?;
            let model = |slot| effects.model(particle.frame.resource, particle.frame.owner, slot);
            let mut selected = model(slot).context("unprepared particle model")?.clone();
            if let Some(animation) = birth.animation {
                selected.play(animation)?;
            } else if let Some(clip) = binding.animation {
                selected.play_repeating_from(
                    model(binding.slot).context("unprepared particle source model")?,
                    clip,
                    binding.repeat,
                )?;
            }
            particle.model = Some(selected);
        }
        if let Some(parent) = birth.model_parent {
            let Some(handle) = self.spawned[self.spawned.len() - parent.previous_spawn] else {
                return Ok(None);
            };
            particle.attach(effects, handle, parent.joint)?;
        }
        let state = &mut particle.frame.state;
        crate::particle::apply_scale(state, self.request.scale)?;
        let tint = self.request.tint;
        if tint.enabled && (definition.template().element_tint || birth.element_tint) {
            state.palettes[0] = tint.palette;
            state.colors[1][..3].copy_from_slice(&tint.rgb.map(i16::from));
        }
        Ok(Some(particle))
    }
}

fn apply_motion(particle: &mut Particle, motion: &MotionChange) -> Result<()> {
    let heading = particle.frame.heading;
    let state = &mut particle.frame.state;
    assign(&mut state.offset, &motion.offset);
    if let Some(animation) = motion.animation {
        particle
            .model
            .as_mut()
            .context("delayed animation has no model")?
            .play(animation)?;
    }
    assign(&mut state.acceleration, &motion.acceleration);
    if let Some(jerk) = motion.local_jerk {
        particle.jerk = crate::geometry::rotate(jerk, heading);
    }
    assign(&mut state.angles, &motion.angles);
    add(&mut state.angles, motion.angles_add);
    assign(&mut state.angular_velocity, &motion.angular_velocity);
    add(&mut state.angular_velocity, motion.angular_velocity_add);
    if let Some(forward) = motion.forward_motion {
        for (target, value) in [
            (&mut state.velocity, forward.velocity),
            (&mut state.acceleration, forward.acceleration),
        ] {
            if let Some(value) = value {
                *target = crate::geometry::rotate([0., 0., value], heading);
            }
        }
    }
    // Explicit velocity components replace forward motion before scaling and addition.
    assign(&mut state.velocity, &motion.velocity);
    if let Some(scale) = motion.velocity_scale {
        for (value, factor) in state.velocity.iter_mut().zip(scale) {
            *value *= factor;
        }
    }
    add(&mut state.velocity, motion.velocity_add);
    if let Some([value, velocity, acceleration]) = size_motion(&mut state.geometry) {
        assign(value, &motion.size);
        assign(velocity, &motion.size_velocity);
        assign(acceleration, &motion.size_acceleration);
    }
    Ok(())
}

fn add(output: &mut [f32; 3], delta: Option<[f32; 3]>) {
    if let Some(delta) = delta {
        crate::particle::add(output, delta);
    }
}

fn assign<const N: usize>(output: &mut [f32; N], values: &[Option<f32>; N]) {
    for (output, value) in output.iter_mut().zip(values) {
        if let Some(value) = value {
            *output = *value;
        }
    }
}

fn unit(random: &mut crate::Random) -> f32 {
    f32::from(random.next_u16()) / 65536.
}
struct BirthSamples<'a> {
    random: &'a mut crate::Random,
    shared: &'a [f32],
    first_draw: usize,
}
impl BirthSamples<'_> {
    fn sample(&mut self, range: ValueRange) -> f32 {
        let value = match range.draw {
            Some(index) => self.shared[(self.first_draw as i64 + index) as usize],
            None if range.min == range.max => 0.,
            None => unit(self.random),
        };
        range.sample(value)
    }
    fn polar(&mut self, spread: PolarSpread) -> [f32; 3] {
        let mut jitter = |extent: f32, draw| {
            self.sample(ValueRange {
                min: -extent,
                max: extent,
                step: 0.,
                draw,
                reverse: false,
            })
        };
        let radius = spread.radius + jitter(spread.radius_jitter, spread.radius_draw);
        let mut angles = spread.angles;
        angles[2] += jitter(spread.angle_jitter, spread.angle_draw);
        crate::geometry::polar_point(angles, radius)
    }

    fn scalar<T>(&mut self, output: &mut T, range: Option<ValueRange>, convert: impl Fn(f32) -> T) {
        if let Some(range) = range {
            *output = convert(self.sample(range));
        }
    }

    fn write<T, const N: usize>(
        &mut self,
        output: &mut [T; N],
        values: &[Option<ValueRange>; N],
        convert: impl Fn(f32) -> T,
    ) {
        for (out, range) in output.iter_mut().zip(values) {
            self.scalar(out, *range, &convert);
        }
    }

    fn floats<const N: usize>(&mut self, output: &mut [f32; N], values: &[Option<ValueRange>; N]) {
        self.write(output, values, identity);
    }

    fn channels<T>(
        &mut self,
        output: &mut [T],
        values: &[Option<Parameter>],
        convert: impl Fn(f32) -> T,
    ) {
        for (target, value) in output.iter_mut().zip(values) {
            if let Some(value) = value {
                // Shared draws are sampled in authored addition order. Independent
                // sums never advance the generator during this traversal.
                let result = value
                    .terms()
                    .iter()
                    .map(|&term| self.sample(term))
                    .reduce(|a, b| a + b)
                    .expect("validated particle channel");
                *target = convert(result);
            }
        }
    }

    fn geometry(&mut self, geometry: &mut ParticleGeometry, birth: &ParticleBirth) {
        if let Some([value, velocity, acceleration]) = size_motion(geometry) {
            self.channels(value, &birth.size, identity);
            self.floats(velocity, &birth.size_velocity);
            self.floats(acceleration, &birth.size_acceleration);
        }
        match geometry {
            ParticleGeometry::BillboardTrail {
                size,
                radius,
                radius_velocity,
                segment_angle_step,
                ..
            } => {
                self.channels(size, &birth.size[..2], identity);
                self.channels(std::slice::from_mut(radius), &birth.size[2..], identity);
                self.scalar(radius_velocity, birth.size_velocity[2], identity);
                self.scalar(segment_angle_step, birth.segment_angle_step, identity);
            }
            ParticleGeometry::Spiral {
                segment_angle_step, ..
            } => {
                self.scalar(segment_angle_step, birth.segment_angle_step, identity);
            }
            ParticleGeometry::Ribbon {
                length,
                width,
                phase,
                ..
            } => {
                self.channels(std::slice::from_mut(length), &birth.size[0..], identity);
                self.channels(std::slice::from_mut(width), &birth.size[1..], identity);
                self.scalar(phase, birth.phase, byte);
            }
            ParticleGeometry::Quad { vertices, velocity } => {
                for (vertex, settings) in vertices.iter_mut().zip(&birth.vertices) {
                    self.channels(vertex, settings, identity);
                }
                for (speed, settings) in velocity.iter_mut().zip(&birth.vertex_velocity) {
                    self.channels(speed, settings, identity);
                }
            }
            ParticleGeometry::MotionTrail { .. } | ParticleGeometry::Size { .. } => {}
        }
    }

    // Consume every range in authored order, including unshared random draws.
    fn apply(&mut self, particle: &mut Particle, birth: &ParticleBirth) {
        let state = &mut particle.frame.state;
        if let Some(spread) = birth.offset_spread {
            state.offset = self.polar(spread);
        }
        if let Some(spread) = birth.velocity_spread {
            state.velocity = self.polar(spread);
        }

        self.channels(&mut state.offset, &birth.offset, identity);
        self.channels(&mut state.velocity, &birth.velocity, identity);
        self.floats(&mut state.acceleration, &birth.acceleration);
        self.floats(&mut state.angles, &birth.angles);
        self.floats(&mut state.angular_velocity, &birth.angular_velocity);
        self.write(&mut state.segment_offset, &birth.segment_offset, Some);
        self.floats(&mut state.orbit, &birth.orbit);
        self.floats(&mut particle.orbit_velocity, &birth.orbit_velocity);
        state.angles[1] += birth.yaw_heading * particle.frame.heading;

        self.geometry(&mut state.geometry, birth);
        self.write(&mut state.colors[0], &birth.color, word);
        self.write(&mut state.colors[1], &birth.end_color, word);
        self.channels(&mut state.uv, &birth.uv, word);
        self.write(&mut state.brighten, &birth.brighten, byte);
        self.write(&mut particle.fade, &birth.fade, byte);
        let duration = |value: f32| {
            let ticks = value.round() as u32;
            (ticks != 0).then_some(ticks)
        };
        self.scalar(&mut state.brighten_until, birth.brighten_until, duration);
        self.scalar(&mut particle.lifetime, birth.lifetime, duration);
        self.scalar(&mut particle.fade_from, birth.fade_from, |v| {
            u32::from(byte(v))
        });
        self.scalar(&mut state.geometry_count, birth.geometry_count, byte);
        self.write(
            &mut state.palettes,
            &[birth.palette, birth.alpha_palette],
            byte,
        );
        if let Some(group) = birth.effect_group {
            state.effect_group = Some(group);
        }
        state.cull_back |= birth.cull_back;
        state.ribbon_depth |= birth.ribbon_depth;
    }
}

fn byte(value: f32) -> u8 {
    value.round().clamp(0., 255.) as u8
}

fn word(value: f32) -> i16 {
    value
        .round()
        .clamp(f32::from(i16::MIN), f32::from(i16::MAX)) as i16
}
