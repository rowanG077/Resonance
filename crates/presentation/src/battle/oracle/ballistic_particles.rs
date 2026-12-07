//! Validate detached random debris using the ordinary particle integrator.
use super::compare::{EffectKey as Key, effect_key as key};
use super::{
    Observation, Trace, Witness,
    compare::{axes, near},
    random_inputs::Pin,
};
use anyhow::{Context as ContextExt, Result, ensure};
use resonance_battle::{FixtureParticle, ParticleGeometry, ParticleTemplate};
use resonance_content::battle_effect::{EffectOperation, ParticleBirth, SourceBank, ValueRange};
use resonance_content::requirements;
use serde::Deserialize;
use serde_json::{Value, json};
use std::collections::BTreeMap;

pub(super) type Validated = BTreeMap<Key, Lifetime>;
pub(super) struct Lifetime {
    first: usize,
    last: usize,
    ordinal: usize,
    origin: [f32; 3],
    heading: f32,
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Descriptor {
    metadata: super::content_evidence::Evidence,
    scheduler: Option<Pin>,
    member: u64,
    program: u64,
}

pub(super) fn validate(source: &Trace, native: &Trace) -> Result<[Validated; 2]> {
    let descriptors: Vec<Descriptor> = source.setup.list("effect_ballistic_particles")?;
    let mut result = [BTreeMap::new(), BTreeMap::new()];
    for descriptor in descriptors {
        let metadata = descriptor.metadata.effects()?;
        let bank = descriptor.metadata.source_digest()?;
        let raw_bank = descriptor.metadata.source()?;
        if descriptor.scheduler.is_none() {
            for trace in [source, native] {
                let registration = trace.setup["stored_scenes"]
                    .rows("registrations")?
                    .iter()
                    .find(|r| r["bank_sha256"] == bank)
                    .context("debris metadata is not registered")?;
                super::content_evidence::registered_scene(registration)?;
                let effects = super::content_evidence::Evidence::parse(&registration["effects"])?;
                requirements!("debris effect entry differs" =>
                    effects.entry == descriptor.metadata.entry
                );
                effects.includes(&descriptor.metadata)?;
                descriptor.metadata.includes(&effects)?;
            }
        }
        let (template, slot) = super::content_evidence::static_model(&metadata, descriptor.member)?;
        requirements!("unsupported debris declaration" =>
            template.lifetime.is_some_and(|life| life > 1), !template.origin_motion,
            !template.fixed_orientation, template.jerk == [0.; 3],
            template.state.acceleration[0] == 0., template.state.acceleration[2] == 0.,
            template.state.acceleration[1] <= 0.
        );
        let events = metadata
            .programs
            .get(descriptor.program as usize)
            .context("missing debris program")?;
        let mut spawns = Vec::new();
        let mut sequence = Vec::new();
        for event in events {
            match &event.operation {
                EffectOperation::Spawn {
                    particle, birth, ..
                } => {
                    if u64::from(*particle) == descriptor.member {
                        spawns.push((event.at.max(1), &**birth));
                    }
                    sequence.push(u64::from(*particle));
                }
                EffectOperation::SetMotion { spawn, .. } => ensure!(
                    sequence.get(*spawn) != Some(&descriptor.member),
                    "debris receives later scripted motion"
                ),
                _ => {}
            }
        }
        ensure!(!spawns.is_empty(), "debris has no authored births");
        let program_epoch = descriptor
            .scheduler
            .as_ref()
            .map(|observations| {
                embedded_epoch(source, &descriptor, observations, &raw_bank, &spawns)
            })
            .transpose()?;
        let run = DebrisRun {
            bank,
            descriptor: &descriptor,
            metadata: &metadata,
            template,
            fixed_slot: slot.into(),
            spawns: &spawns,
            program_epoch,
        };
        for (side, trace) in [source, native].into_iter().enumerate() {
            validate_run(trace, run, &mut result[side])?;
        }
    }
    Ok(result)
}

/// Bind an embedded emitter's execution clock to original observer rows. The same
/// source epoch is used for both runs, so no native time shift can be admitted.
fn embedded_epoch(
    source: &Trace,
    descriptor: &Descriptor,
    observations: &Pin,
    bank: &[u8],
    spawns: &[(u32, &ParticleBirth)],
) -> Result<u64> {
    let capture: Value = serde_json::from_slice(
        &serde_json::from_value::<Pin>(source.setup["capture"].clone())?.read_bytes()?,
    )?;
    requirements!("scheduler rows do not belong to the captured source" =>
        capture["combined_observations_sha256"] == observations.sha256
    );
    let rows: Vec<Value> = serde_json::from_slice(&observations.read_bytes()?)?;
    let owner = source.setup.uint("owner")?;
    let slot = select!(source.setup.rows("source_actor_map")?, actor = owner)
        .next()
        .context("missing scheduler source actor")?["source_slot"]
        .as_u64()
        .context("missing source actor slot")?;
    let prefix = format!("actor_{slot}_effect_");
    let scalar = |row: &Value, field: &str| {
        row[format!("{prefix}{field}")]
            .as_u64()
            .context("missing embedded scheduler observation")
    };
    let word = |offset: usize| -> Result<u16> {
        Ok(u16::from_be_bytes(
            bank.get(offset..offset + 2)
                .context("truncated original bank")?
                .try_into()?,
        ))
    };
    requirements!("invalid original scheduler bank" =>
        bank.get(..4) == Some(b"ef1\0".as_slice()),
        descriptor.program < u64::from(*bank.get(4).context("truncated original bank")?)
    );
    let table = usize::from(word(16)?);
    let root =
        i64::from(word(10)?) + i64::from(word(table + descriptor.program as usize * 2)? as i16);
    let signature = descriptor.metadata.source_digest()?;
    let parent = source
        .program_starts(owner, signature, descriptor.program)
        .witness("ambiguous embedded program admission")?;
    let parent = parent.uint("clock")?;
    let start = source.frames[0].uint("combat_tick")?;
    let mut epoch = None;
    let mut last = None;
    for frame in &source.frames {
        let clock = frame.uint("combat_tick")?;
        if clock < start + parent {
            continue;
        }
        let row = select!(
            rows,
            battle_combat_tick_word = frame["combat_tick"],
            battle_presentation_tick_word = frame["presentation_tick"]
        )
        .next()
        .context("missing exact scheduler row")?;
        let base = scalar(row, "bank")?;
        if i64::try_from(scalar(row, "program")?)? - i64::try_from(base)? != root {
            break;
        }
        let age = (scalar(row, "clock_word")? as u16) as i16;
        let observed = i64::try_from(clock - start + 1)? - i64::from(age);
        if epoch.is_some_and(|epoch| epoch != observed) {
            break;
        }
        epoch = Some(observed);
        last = Some(clock - start);
    }
    let epoch = u64::try_from(epoch.context("no independently observed scheduler epoch")?)?;
    requirements!("scheduler evidence does not cover all particle births" =>
        last.is_some_and(|last| spawns.iter().all(|(at, _)| epoch + u64::from(*at) <= last))
    );
    Ok(epoch)
}

#[derive(Clone, Copy)]
struct DebrisRun<'a> {
    bank: &'a str,
    descriptor: &'a Descriptor,
    metadata: &'a SourceBank,
    template: &'a ParticleTemplate,
    fixed_slot: u64,
    spawns: &'a [(u32, &'a ParticleBirth)],
    program_epoch: Option<u64>,
}

fn validate_run(
    trace: &Trace,
    DebrisRun {
        bank,
        descriptor,
        metadata,
        template,
        fixed_slot,
        spawns,
        program_epoch,
    }: DebrisRun<'_>,
    output: &mut Validated,
) -> Result<()> {
    let owner = trace.setup.uint("owner")?;
    let parents: Vec<_> = trace
        .program_starts(owner, bank, descriptor.program)
        .collect();
    let parent = parents.first().context("debris has no parent program")?;
    let parent_clock = parent.uint("clock")?;
    requirements!("debris parent programs are not simultaneous" =>
        parents.iter().all(|p| p["clock"] == parent_clock)
    );
    let emission_clock = program_epoch.unwrap_or(parent_clock);
    requirements!("simultaneous debris parents need independently observed fixed yaw" =>
        parents.len() == 1 || spawns.iter().all(|(_, birth)| birth.angles[1].is_none())
    );
    let start = trace.start_tick()?;
    let parent_frame = trace
        .frames
        .iter()
        .find(|f| f["combat_tick"] == start + parent_clock)
        .context("missing parent observation")?;
    let actor = parent_frame
        .actor(owner)
        .context("missing debris owner pose")?;
    let heading = actor.number("heading")? as f32;
    let is_debris = |value: &Value| observes!(value, owner, bank, member = descriptor.member);
    let mut lives: BTreeMap<Key, Vec<(usize, &Value, &Value)>> = BTreeMap::new();
    for (index, frame) in trace.frames.iter().enumerate() {
        let particles = frame.rows("particles")?;
        let models = super::compare::effect_models(frame)?;
        for particle in particles {
            if is_debris(particle) && particle["age"].as_u64().is_some_and(|age| age > 0) {
                requirements!("debris particle has no unique visible model" =>
                    !particle["model"].is_null(),
                    models
                        .iter()
                        .filter(|m| is_debris(m) && m["model"] == particle["model"])
                        .count()
                        == 1
                );
            }
        }
        for model in models {
            if !is_debris(model) {
                continue;
            }
            let particle = particles
                .iter()
                .filter(|p| is_debris(p) && p["model"] == model["model"])
                .witness("ambiguous debris particle/model binding")?;
            lives
                .entry(key(model)?)
                .or_default()
                .push((index, model, particle));
        }
    }
    requirements!("debris birth count differs" => lives.len() == spawns.len() * parents.len());
    let mut recipes = Vec::new();
    for &(at, birth) in spawns {
        let mut recipe = birth.clone();
        let mut draws = BTreeMap::new();
        recipe.map_draws(|id| {
            let next = draws.len() as i64;
            Ok(if id < 0 {
                id
            } else {
                *draws.entry(id).or_insert(next)
            })
        })?;
        recipes.push((at, recipe));
    }
    let mut groups = BTreeMap::<u32, Vec<_>>::new();
    for (key, samples) in lives {
        let observed_heading = if parents.len() == 1 {
            heading
        } else {
            let angles: [f32; 3] = serde_json::from_value(samples[0].2["angles"].clone())?;
            angles[1] - template.state.angles[1] - template.state.angular_velocity[1]
        };
        ensure!(
            observed_heading.is_finite(),
            "nonfinite debris parent heading"
        );
        groups
            .entry(observed_heading.to_bits())
            .or_default()
            .push((key, samples));
    }
    requirements!("debris parent heading count differs" => groups.len() == parents.len());
    let mut groups: Vec<_> = groups.into_iter().collect();
    groups.sort_by(|a, b| f32::from_bits(a.0).total_cmp(&f32::from_bits(b.0)));
    for (group_index, (heading_bits, mut lives)) in groups.into_iter().enumerate() {
        let heading = f32::from_bits(heading_bits);
        requirements!("debris parent schedule is incomplete" => lives.len() == spawns.len());
        lives.sort_by_key(|(key, samples)| (samples[0].0, key.3));
        let mut available = vec![true; spawns.len()];
        let validate_lifetime = |samples: &[(usize, &Value, &Value)],
                                 at: u32,
                                 birth: &ParticleBirth|
         -> Result<Lifetime> {
            let (first, model, particle) = samples[0];
            requirements!("debris schedule or lifetime differs" =>
                trace.frames[first]["combat_tick"].as_u64()
                    == Some(start + emission_clock + u64::from(at)),
                samples.len() == template.lifetime.unwrap() as usize,
                samples.last().unwrap().0 + 1 < trace.frames.len()
            );
            let origin: [f32; 3] = serde_json::from_value(particle["origin"].clone())?;
            let state = hydrate_birth(template, birth, particle, model, heading)?;
            let slot = match birth.model {
                Some(range) => {
                    let observed = particle.uint("model_slot")?;
                    range_check(observed as f32, range)?;
                    observed
                }
                None => fixed_slot,
            };
            ensure!(
                metadata.art.as_ref().is_some_and(
                    |art| u8::try_from(slot).is_ok_and(|slot| art.models.contains_key(&slot))
                ),
                "debris mesh is not in the pinned bank"
            );
            let birth_angles = state.angles;
            let mut motion = FixtureParticle::at_first_frame(template.clone(), state, origin)?;
            for (age, (index, model, observed)) in samples.iter().enumerate() {
                requirements!("debris identity, age, binding or motion changed" =>
                    *index == first + age,
                    observed["age"] == age + 1,
                    observes!(observed, id = particle["id"], initialized = true),
                    observed["owner_bone"].is_null(),
                    model["attachment"].is_null(), model["model"]["clip"].is_null(),
                    model["model"]["frame"].is_null(),
                    observed["model_slot"] == slot
                );
                axes(
                    origin.map(f64::from),
                    observed.read("origin")?,
                    "detached debris origin",
                )?;
                check_frame(model, observed, motion.state(), origin, template)?;
                if age + 1 < samples.len() {
                    motion.advance()?;
                }
            }
            let birth_heading = if birth.angles[1].is_none() {
                birth_angles[1] - template.state.angles[1] - template.state.angular_velocity[1]
            } else {
                heading
            };
            Ok(Lifetime {
                first,
                last: first + samples.len() - 1,
                ordinal: 0,
                origin,
                heading: birth_heading,
            })
        };
        for (key, samples) in lives {
            let mut matches = Vec::new();
            let mut failure = None;
            for (index, (at, birth)) in spawns.iter().enumerate() {
                if !available[index]
                    || trace.frames[samples[0].0]["combat_tick"].as_u64()
                        != Some(start + emission_clock + u64::from(*at))
                {
                    continue;
                }
                match validate_lifetime(&samples, *at, birth) {
                    Ok(life) => matches.push((index, life)),
                    Err(error) => failure = Some(error),
                }
            }
            ensure!(
                !matches.is_empty(),
                "debris has no complete authored lifetime: {:?}",
                failure
            );
            let recipe = &recipes[matches[0].0];
            requirements!("debris matches different authored birth recipes" =>
                matches.iter().all(|(index, _)| recipes[*index] == *recipe)
            );
            let (index, mut life) = matches.remove(0);
            available[index] = false;
            life.ordinal = group_index * spawns.len() + index;
            ensure!(
                output.insert(key, life).is_none(),
                "duplicate debris normalization"
            );
        }
        requirements!("debris authored birth is missing" => available.iter().all(|value| !value));
    }
    Ok(())
}

fn hydrate_birth(
    template: &ParticleTemplate,
    birth: &ParticleBirth,
    particle: &Value,
    model: &Value,
    heading: f32,
) -> Result<resonance_battle::ParticleState> {
    let mut state = template.state.clone();
    let [offsets, velocities, sizes] =
        [&birth.offset, &birth.velocity, &birth.size].map(|fields| {
            fields
                .each_ref()
                .map(|field| field.as_ref().and_then(|p| p.as_range()))
        });
    let offset: [f32; 3] = particle.read("offset")?;
    let angles: [f32; 3] = particle.read("angles")?;
    let scale = super::observation::scale(super::observation::model_world(model)?.matrix3)
        .map(|v| v as f32);
    requirements!("invalid debris birth scale" =>
        scale.iter().all(|value| value.is_finite() && *value > 0.)
    );
    let velocity = if offsets.iter().flatten().any(|r| r.min != r.max) {
        requirements!("simultaneous random offset and velocity are not independently observed" =>
            birth.velocity_spread.is_none(),
            velocities.iter().flatten().all(|r| r.min == r.max)
        );
        let velocity: [f32; 3] =
            std::array::from_fn(|axis| velocities[axis].map_or(state.velocity[axis], |r| r.min));
        let local = rotate(offset, -heading);
        for axis in 0..3 {
            range_check(
                local[axis] - velocity[axis],
                offsets[axis].unwrap_or(ValueRange::fixed(state.offset[axis])),
            )?;
        }
        rotate(velocity, heading)
    } else {
        let initial = rotate(
            std::array::from_fn(|axis| offsets[axis].map_or(state.offset[axis], |r| r.min)),
            heading,
        );
        std::array::from_fn(|axis| offset[axis] - initial[axis])
    };
    let supported_ranges =
        |ranges: [Option<ValueRange>; 3]| ranges.map(|range| range.map(Into::into));
    let supported = ParticleBirth {
        random_draws: birth.random_draws,
        offset: supported_ranges(offsets),
        velocity: supported_ranges(velocities),
        angles: birth.angles,
        size: supported_ranges(sizes),
        model: birth.model,
        velocity_spread: birth.velocity_spread,
        ..Default::default()
    };
    requirements! {
        "unsupported debris birth modifier" => *birth == supported;
        "unsupported directional debris velocity" =>
            velocities[0].is_none(), velocities[2].is_none(),
            template.state.velocity[0] == 0., template.state.velocity[2] == 0.;
    }
    if let Some(spread) = birth.velocity_spread {
        requirements!("unsupported debris velocity spread" =>
            spread.angles == [90., 0., 0.], spread.angle_jitter == 360.
        );
        range_check(
            velocity[0].hypot(velocity[2]),
            ValueRange {
                min: spread.radius - spread.radius_jitter,
                max: spread.radius + spread.radius_jitter,
                step: 0.,
                draw: None,
                reverse: false,
            },
        )?;
    } else {
        axes(
            [velocity[0], velocity[2]],
            [0., 0.],
            "deterministic debris horizontal velocity",
        )?;
    }
    range_check(
        velocity[1],
        velocities[1].unwrap_or(ValueRange::fixed(template.state.velocity[1])),
    )?;
    let ParticleGeometry::Size {
        value,
        velocity: growth,
        ..
    } = template.state.geometry
    else {
        anyhow::bail!("debris lacks scale");
    };
    for axis in 0..3 {
        if let Some(range) = birth.angles[axis] {
            range_check(
                wrap(angles[axis] - template.state.angular_velocity[axis]),
                range,
            )?;
        } else if axis != 1 {
            near(
                wrap(angles[axis] - template.state.angular_velocity[axis]),
                wrap(template.state.angles[axis]),
                "debris fixed birth angle",
            )?;
        }
        range_check(
            scale[axis] - growth[axis],
            sizes[axis].unwrap_or(ValueRange::fixed(value[axis])),
        )?;
        for other in 0..axis {
            if sizes[axis].is_some_and(|range| range.draw.is_some() && sizes[other] == Some(range))
            {
                near(scale[axis], scale[other], "shared debris size draw")?;
            }
        }
    }
    state.offset = offset;
    state.velocity = std::array::from_fn(|axis| velocity[axis] + state.acceleration[axis]);
    state.angles = angles;
    let ParticleGeometry::Size { value, .. } = &mut state.geometry else {
        anyhow::bail!("particle does not use size geometry");
    };
    *value = scale;
    Ok(state)
}

fn range_check(value: f32, range: ValueRange) -> Result<()> {
    range.validate()?;
    ensure!(value.is_finite(), "nonfinite debris birth");
    let nearest = if range.step > 0. {
        range.min + ((value - range.min) / range.step).round() * range.step
    } else {
        value.clamp(range.min, range.max)
    };
    near(
        value,
        nearest.clamp(range.min, range.max),
        "authored debris birth range",
    )
}
fn wrap(angle: f32) -> f32 {
    (angle + 180.).rem_euclid(360.) - 180.
}
fn rotate([x, y, z]: [f32; 3], heading: f32) -> [f32; 3] {
    let (sin, cos) = heading.to_radians().sin_cos();
    [cos * x + sin * z, y, cos * z - sin * x]
}
fn check_frame(
    model: &Value,
    particle: &Value,
    state: &resonance_battle::ParticleState,
    origin: [f32; 3],
    template: &ParticleTemplate,
) -> Result<()> {
    axes(
        state.offset.map(f64::from),
        particle.read("offset")?,
        "debris motion",
    )?;
    let actual: [f32; 3] = particle.read("angles")?;
    axes(
        state.angles.map(wrap),
        actual.map(wrap),
        "debris angular motion",
    )?;
    let ParticleGeometry::Size { value: scale, .. } = state.geometry else {
        anyhow::bail!("debris size changed");
    };
    let [x, y, z] = state.angles.map(f32::to_radians);
    let rotation = bevy::math::Quat::from_euler(bevy::math::EulerRot::ZYX, z, y, x);
    let mut position: [f32; 3] = std::array::from_fn(|axis| origin[axis] + state.offset[axis]);
    if template.model_ground_relative {
        position[1] = state.offset[1];
    }
    position[1] += template.model_elevation.unwrap_or(0.);
    let world =
        bevy::math::Mat4::from_scale_rotation_translation(scale.into(), rotation, position.into())
            .to_cols_array_2d();
    let expected = super::affine(world);
    axes(
        expected.map(f64::from),
        model["model"].read("world")?,
        "debris transform",
    )
}
pub(super) fn canonicalize(model: &mut Value, validated: &Validated, index: usize) -> Result<()> {
    let Some(life) = validated.get(&key(model)?) else {
        return Ok(());
    };
    ensure!(
        (life.first..=life.last).contains(&index),
        "debris model appeared outside its validated life"
    );
    let [x, y, z] = life.origin;
    model["model"]["world"] = json!([1., 0., 0., x, 0., 1., 0., y, 0., 0., 1., z]);
    model["ordinal"] = json!(life.ordinal);
    model["particle_age"] = json!(index - life.first + 1);
    model["heading"] = json!(life.heading);
    Ok(())
}
