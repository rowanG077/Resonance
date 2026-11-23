use super::*;
use crate::particle::Particle;
use resonance_content::battle_effect::*;

#[derive(Debug, Clone, Default)]
pub struct EffectDefinition {
    pub events: Arc<Vec<ScheduledEvent>>,
    pub particles: BTreeMap<u8, Arc<crate::ParticleDefinition>>,
}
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
        for event in self.events.iter() {
            if muted(&event.operation, bound) {
                continue;
            }
            ensure!(event.at >= previous, "effect schedule is out of order");
            previous = event.at;
            match &event.operation {
                EffectOperation::Unsupported { reason } => anyhow::bail!("{reason}"),
                EffectOperation::Sound { .. } | EffectOperation::Shake { .. } => {}
                EffectOperation::StageTint { duration, .. } => {
                    ensure!(*duration > 0, "zero stage tint duration")
                }
                EffectOperation::Notice { text } => {
                    ensure!(!text.is_empty(), "empty effect notice")
                }
                EffectOperation::SetMotion { spawn, motion } => {
                    validate_motion(&spawned, *spawn, motion, models)?;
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
        blend: Option<u8>,
        palette: Option<u8>,
        models: &mut impl FnMut(u8) -> Option<&'a crate::PreparedEffectModel>,
    ) -> Result<()> {
        let Self { definition, birth } = *self;
        let data = &definition.data;
        birth.validate()?;
        ensure!(
            has_size_motion(&data.state.geometry)
                || !birth
                    .sums
                    .iter()
                    .any(|sum| matches!(sum.field, BirthField::Size(_))),
            "summed particle size requires size geometry"
        );
        ensure!(
            birth.attachment_bone.is_none()
                || (definition.model.is_none()
                    && birth.origin_bone.is_none()
                    && (data.owner_bone.is_some() != data.follow_bone.is_some())),
            "bone override requires an existing particle attachment"
        );
        ensure!(
            birth.origin_bone.is_none()
                || (definition.model.is_none_or(|binding| {
                    binding.animation.is_none()
                        && !binding.program_animation
                        && binding.attachment.is_none()
                }) && birth.model_parent.is_none()
                    && !data.follow_origin
                    && !data.follow_orientation
                    && (data.follow_bone.is_none()
                        || (definition.model.is_some() && data.follow_bone == birth.origin_bone))
                    && data.owner_bone.is_none()),
            "bone birth requires a detached particle or a static model with matching bone follow"
        );
        ensure!(
            definition
                .model
                .and_then(|binding| binding.attachment)
                .map(|attachment| attachment.joint)
                == birth.model_parent.map(|parent| parent.joint),
            "model attachment has no matching parent binding"
        );
        if let Some(parent) = birth.model_parent {
            ensure!(
                earlier
                    .get(parent.spawn)
                    .is_some_and(|spawn| spawn.definition.model.is_some()),
                "model attachment requires an earlier model birth"
            );
        }
        ensure!(
            birth.effect_group.is_none() || data.state.effect_group.is_some(),
            "effect group has no prepared binding"
        );
        *draws = draws
            .checked_add(birth.random_draws)
            .context("too many particle random draws")?;
        ensure!(
            birth
                .draw_references()
                .all(|draw| draw >= 0 && draw < i64::from(*draws)),
            "unbound particle random draw"
        );
        ensure!(blend.is_none_or(|v| v <= 1), "invalid particle blend");
        ensure!(
            definition.model.is_none()
                || (blend.is_none()
                    && palette.is_none()
                    && birth.palette.is_none()
                    && birth.alpha_palette.is_none()),
            "model appearance override is unsupported"
        );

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
            ensure!(
                binding.program_animation || held_default,
                "unbound program-owned model animation"
            );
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
                    ensure!(
                        animation.model == slot,
                        "model animation selects a different model"
                    );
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
    ensure!(
        matches!(geometry, Quad { .. })
            || (birth
                .vertices
                .iter()
                .chain(&birth.vertex_velocity)
                .flatten()
                .all(Option::is_none)
                && !birth.sums.iter().any(|sum| matches!(
                    sum.field,
                    BirthField::QuadVertex { .. } | BirthField::QuadVertexVelocity { .. }
                ))),
        "vertex edits require a quad"
    );
    ensure!(
        !birth.ribbon_depth || ribbon,
        "depth modifier requires a ribbon"
    );
    ensure!(
        segmented || birth.segment_offset.iter().all(Option::is_none),
        "particle has no segmented displacement"
    );
    ensure!(
        sized
            || trail
            || (ribbon && birth.size[2].is_none())
            || birth.size.iter().all(Option::is_none),
        "particle has no size settings"
    );
    // A billboard trail only integrates radius, encoded by the third velocity.
    ensure!(
        sized
            || (birth.size_velocity[..2]
                .iter()
                .chain(&birth.size_acceleration)
                .all(Option::is_none)
                && (trail || birth.size_velocity[2].is_none())),
        "particle has no size motion settings"
    );
    ensure!(
        segmented || birth.segment_angle_step.is_none(),
        "particle has no segment angle"
    );
    ensure!(
        ribbon || birth.phase.is_none(),
        "particle has no ribbon phase"
    );
    Ok(())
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
        ensure!(
            source.and_then(Spawn::animated_slot) == Some(animation.model),
            "delayed animation requires the selected program-owned model"
        );
        models(animation.model)
            .context("unprepared animated model")?
            .validate_clip(animation.clip)?;
    }
    let definition = source
        .context("motion edit has no earlier birth")?
        .definition;
    ensure!(
        motion.local_jerk.is_none() || definition.integrates_jerk(),
        "particle motion does not integrate jerk"
    );
    let sizes = [
        &motion.size,
        &motion.size_velocity,
        &motion.size_acceleration,
    ];
    ensure!(
        has_size_motion(&definition.data.state.geometry)
            || sizes.into_iter().flatten().all(Option::is_none),
        "size edit requires size geometry"
    );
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
    ensure!(
        components
            .into_iter()
            .chain(sizes)
            .flatten()
            .flatten()
            .all(|value| value.is_finite())
            && vectors.into_iter().flatten().flatten().all(f32::is_finite)
            && motion.forward_motion.is_none_or(|forward| {
                forward.velocity.is_none_or(f32::is_finite)
                    && forward.acceleration.is_none_or(f32::is_finite)
            }),
        "nonfinite particle motion edit"
    );
    Ok(())
}

impl Active {
    /// Execute due events and return whether delayed work remains.
    pub(super) fn step(
        &mut self,
        effects: &mut Effects,
        frame: &BattleFrame,
        cues: &mut Vec<Cue>,
        initialize: Option<&EffectRequest>,
    ) -> Result<bool> {
        let anchor = initialize
            .and_then(|request| Some((request.follow?.particle_position(frame)?, request.origin)));
        let events = self.definition.events.clone();
        while let Some(event) = events.get(self.next) {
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
            match &event.operation {
                EffectOperation::Unsupported { reason } => anyhow::bail!("{reason}"),
                EffectOperation::Notice { text } => {
                    cues.push(Cue::effect_notice(self.request.owner, text, 90))
                }
                EffectOperation::Shake {
                    duration,
                    amplitude,
                } => cues.push(Cue::Shake {
                    duration: *duration,
                    amplitude: *amplitude,
                }),
                EffectOperation::StageTint { color, duration } => {
                    cues.push(Cue::StageTint(crate::StageTint {
                        color: *color,
                        duration: *duration,
                    }));
                }
                EffectOperation::Sound { id, priority } => {
                    if let Some(sound) = effects.banks[&self.request.appearance.resource].sound(*id)
                    {
                        cues.push(Cue::sound(
                            self.request.owner,
                            sound,
                            self.request.origin,
                            *priority,
                        ));
                    }
                }
                EffectOperation::SetMotion { spawn, motion } => {
                    if let Some(handle) = self.spawned[*spawn]
                        && let Some(particle) = effects.particles.get_mut(&handle)
                    {
                        apply_motion(particle, motion)?;
                    }
                }
                EffectOperation::Spawn {
                    particle,
                    blend,
                    palette,
                    birth,
                } => {
                    let birth = self.spawn(effects, frame, *particle, *blend, *palette, birth)?;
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
        blend: Option<u8>,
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
            .data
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
        #[cfg(feature = "test-support")]
        let first_draw = self.samples.len();
        for _ in 0..birth.random_draws {
            self.samples.push(unit(&mut effects.random));
        }
        #[cfg(feature = "test-support")]
        if let Some(recorded) = &recorded {
            self.samples[first_draw..].copy_from_slice(&recorded.samples);
        }
        // Preserve timeline indices and random draws for invisible equipment.
        if let Some(binding) = definition.model
            && birth.model.is_none()
            && effects.banks[&self.request.appearance.resource]
                .model(self.request.owner, binding.slot)
                .is_none()
        {
            return Ok(None);
        }
        let request = EffectRequest {
            origin,
            ..self.request
        };
        let mut particle = effects.prepare_particle(definition.clone(), &request)?;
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
            .filter(|_| definition.data.follow_origin));
        let mut samples = BirthSamples {
            random: &mut effects.random,
            shared: &self.samples,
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
            let bank = &effects.banks[&particle.frame.resource];
            let model = |slot| bank.model(particle.frame.owner, slot);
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
            let Some(handle) = self.spawned[parent.spawn] else {
                return Ok(None);
            };
            particle.attach(effects, handle, parent.joint)?;
        }
        let state = &mut particle.frame.state;
        crate::particle::apply_scale(state, self.request.scale)?;
        let tint = self.request.tint;
        if tint.enabled && particle.element_tint {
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

/// The same dimensions accept birth settings, sums and later motion edits.
fn size_motion(geometry: &mut ParticleGeometry) -> Option<[&mut [f32; 3]; 3]> {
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

fn add(output: &mut [f32; 3], delta: Option<[f32; 3]>) {
    if let Some(delta) = delta {
        for (current, value) in output.iter_mut().zip(delta) {
            *current += value;
        }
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
}
impl BirthSamples<'_> {
    fn sample(&mut self, range: ValueRange) -> f32 {
        let value = match range.draw {
            Some(index) => self.shared[index as usize],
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

    fn scalar(&mut self, output: &mut f32, range: Option<ValueRange>) {
        if let Some(range) = range {
            *output = self.sample(range);
        }
    }

    fn write<T, const N: usize>(
        &mut self,
        output: &mut [T; N],
        values: &[Option<ValueRange>; N],
        convert: impl Fn(f32) -> T,
    ) {
        for (out, range) in output.iter_mut().zip(values) {
            if let Some(range) = range {
                *out = convert(self.sample(*range));
            }
        }
    }

    fn floats<const N: usize>(&mut self, output: &mut [f32; N], values: &[Option<ValueRange>; N]) {
        self.write(output, values, std::convert::identity);
    }

    fn geometry(&mut self, geometry: &mut ParticleGeometry, birth: &ParticleBirth) {
        if let Some([value, velocity, acceleration]) = size_motion(geometry) {
            self.floats(value, &birth.size);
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
                self.floats(size, &[birth.size[0], birth.size[1]]);
                self.scalar(radius, birth.size[2]);
                self.scalar(radius_velocity, birth.size_velocity[2]);
                self.scalar(segment_angle_step, birth.segment_angle_step);
            }
            ParticleGeometry::Spiral {
                segment_angle_step, ..
            } => {
                self.scalar(segment_angle_step, birth.segment_angle_step);
            }
            ParticleGeometry::Ribbon {
                length,
                width,
                phase,
                ..
            } => {
                self.scalar(length, birth.size[0]);
                self.scalar(width, birth.size[1]);
                if let Some(range) = birth.phase {
                    *phase = byte(self.sample(range));
                }
            }
            ParticleGeometry::Quad { vertices, velocity } => {
                for (vertex, settings) in vertices.iter_mut().zip(&birth.vertices) {
                    self.floats(vertex, settings);
                }
                for (speed, settings) in velocity.iter_mut().zip(&birth.vertex_velocity) {
                    self.floats(speed, settings);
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

        self.floats(&mut state.offset, &birth.offset);
        self.floats(&mut state.velocity, &birth.velocity);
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
        self.write(&mut state.uv, &birth.uv, word);
        self.write(&mut state.brighten, &birth.brighten, byte);
        self.write(&mut particle.fade, &birth.fade, byte);
        if let Some(range) = birth.brighten_until {
            let duration = self.sample(range).round() as u32;
            state.brighten_until = (duration != 0).then_some(duration);
        }
        if let Some(range) = birth.lifetime {
            let duration = self.sample(range).round() as u32;
            particle.lifetime = (duration != 0).then_some(duration);
        }
        if let Some(range) = birth.fade_from {
            particle.fade_from = u32::from(byte(self.sample(range)));
        }
        if let Some(range) = birth.geometry_count {
            state.geometry_count = byte(self.sample(range));
        }

        self.write(
            &mut state.palettes,
            &[birth.palette, birth.alpha_palette],
            byte,
        );
        if let Some(group) = birth.effect_group {
            state.effect_group = Some(group);
        }
        for sum in &birth.sums {
            let value = sum
                .terms
                .iter()
                .map(|&term| self.sample(term))
                .reduce(|a, b| a + b)
                .expect("validated sum");
            match sum.field {
                BirthField::Offset(axis) => state.offset[usize::from(axis)] = value,
                BirthField::Velocity(axis) => state.velocity[usize::from(axis)] = value,
                BirthField::Uv(axis) => state.uv[usize::from(axis)] = value.round() as i16,
                BirthField::QuadVertex { corner, axis }
                | BirthField::QuadVertexVelocity { corner, axis } => {
                    let ParticleGeometry::Quad { vertices, velocity } = &mut state.geometry else {
                        unreachable!("validated quad sum geometry");
                    };
                    let values = if matches!(sum.field, BirthField::QuadVertex { .. }) {
                        vertices
                    } else {
                        velocity
                    };
                    values[usize::from(corner)][usize::from(axis)] = value;
                }
                BirthField::Size(axis) => {
                    let [size, _, _] =
                        size_motion(&mut state.geometry).expect("validated particle sum geometry");
                    size[usize::from(axis)] = value;
                }
            }
        }
        state.cull_back |= birth.cull_back;
        state.ribbon_depth |= birth.ribbon_depth;
        particle.element_tint |= birth.element_tint;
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
