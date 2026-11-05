//! Admit authored initial rotations while retaining each instance's later transform.
use super::{
    Observation, Trace, Witness,
    compare::{EffectKey as Key, effect_key as key, effect_models, particle_matches},
};
use anyhow::{Context as ContextExt, Result, ensure};
use resonance_content::battle_effect::ValueRange;
use serde::Deserialize;
use serde_json::Value;
use std::collections::{BTreeMap, BTreeSet};

pub(super) type Rotations = BTreeMap<Key, Rotation>;

#[derive(Default)]
pub(super) struct Rotation {
    initial: [f64; 3],
    offset: [f64; 3],
    ordinal: u64,
    motion: Option<Motion>,
    spin: Option<Spin>,
    relative: Option<Relative>,
    scaled_pitch: bool,
}

struct Relative {
    basis: [[f64; 3]; 3],
    frames: BTreeMap<usize, u64>,
}

struct Spin {
    first: [f64; 3],
    velocity: [f64; 3],
    frames: BTreeMap<usize, (u64, [f64; 3])>,
}

struct Motion {
    vertical_velocity: f64,
    frames: BTreeMap<usize, u64>,
}

#[derive(Deserialize)]
struct Template {
    path: String,
    sha256: String,
    member: u64,
    program: u64,
    modifier_words: Vec<u16>,
}

impl Template {
    fn binds(&self, bank: &str, member: u64) -> bool {
        !self.path.is_empty() && digest(&self.sha256) && digest(bank) && self.member == member
    }
}

fn program_started(trace: &Trace, id: &Key, program: u64, clock: u64) -> bool {
    trace
        .program_starts(id.0, &id.1, program)
        .any(|event| event["clock"] == clock)
}

#[derive(Deserialize)]
struct Pitch {
    owner: u64,
    bank: String,
    member: u64,
    ordinal: u64,
    birth_clock: u64,
    heading: f64,
    first_step: f64,
    template: Template,
}

#[derive(Deserialize)]
struct Descriptor {
    owner: u64,
    bank: String,
    member: u64,
    ordinal: u64,
    birth_clock: u64,
    program_clock: u64,
    template: Template,
    // Deserialize the remaining object separately. Flattening Choices
    // directly would silently bypass its deny_unknown_fields check.
    #[serde(flatten)]
    modifier: Value,
}

#[derive(Deserialize)]
struct Yaw {
    first_step: f64,
    fixed_model: Option<u64>,
}

enum Rule {
    Yaw,
    Choices,
}

pub(super) fn validate(source: &Trace, native: &Trace) -> Result<[Rotations; 2]> {
    let descriptors: Vec<Pitch> = source.setup.list("effect_random_pitch")?;
    let mut result = [BTreeMap::new(), BTreeMap::new()];
    for pitch in descriptors {
        let words = &pitch.template.modifier_words;
        ensure!(
            pitch.template.binds(&pitch.bank, pitch.member)
                && pitch.heading.is_finite()
                && pitch.first_step.is_finite()
                && matches!(words.as_slice(), [11, 0x58, _, 0, u16::MAX]),
            "random pitch lacks an independently bound scalar modifier"
        );
        let extent = (i32::from(words[2] as i16).abs() - 1) as f64 * 0.1;
        ensure!(
            (0. ..180.).contains(&extent),
            "random pitch cannot be resolved from one matrix turn"
        );
        let id = (pitch.owner, pitch.bank, pitch.member, pitch.ordinal);
        for (side, trace) in [source, native].into_iter().enumerate() {
            let start = trace.start_tick()?;
            let (frame, model) = trace
                .frames
                .iter()
                .find_map(|frame| {
                    frame["effect_models"].as_array()?.iter().find_map(|model| {
                        (key(model).ok().as_ref() == Some(&id)).then_some((frame, model))
                    })
                })
                .context("random-pitch model was not observed")?;
            ensure!(
                frame["combat_tick"]
                    .as_u64()
                    .and_then(|clock| clock.checked_sub(start))
                    == Some(pitch.birth_clock)
                    && program_started(trace, &id, pitch.template.program, pitch.birth_clock),
                "random-pitch birth clock or program differs"
            );
            let world = world(model)?;
            let (sine, cosine) = pitch.heading.to_radians().sin_cos();
            let observed = (sine * world[1] + cosine * world[9])
                .atan2(world[5])
                .to_degrees();
            let initial = (observed - pitch.first_step + 180.).rem_euclid(360.) - 180.;
            ensure!(
                initial.abs() <= extent + 0.001
                    && (initial * 10. - (initial * 10.).round()).abs() <= 0.01,
                "initial model pitch {initial} is outside the authored tenth-degree choices"
            );
            let rotation = Rotation {
                initial: [initial, 0., 0.],
                ordinal: pitch.ordinal,
                ..Rotation::default()
            };
            ensure!(
                result[side].insert(id.clone(), rotation).is_none(),
                "duplicate random-pitch model binding"
            );
        }
    }
    for rule in [Rule::Yaw, Rule::Choices] {
        validate_births(source, native, &mut result, rule)?;
    }
    validate_relative(source, native, &mut result)?;
    match_detached_lifetimes(source, native, &mut result)?;
    Ok(result)
}

/// Allocation order is not visible identity. Reuse the admitted-birth lifetime
/// matcher without removing any transform for unqualified detached models.
/// A failed family remains untouched so the ordinary frame comparison reports
/// its geometry, missing instance or retirement difference.
fn match_detached_lifetimes(
    source: &Trace,
    native: &Trace,
    result: &mut [Rotations; 2],
) -> Result<()> {
    let mut families = BTreeSet::new();
    for trace in [source, native] {
        for frame in &trace.frames {
            for model in effect_models(frame)? {
                if model.get("attachment").is_some_and(Value::is_null) {
                    let id = key(model)?;
                    families.insert((id.0, id.1, id.2));
                }
            }
        }
    }
    let families: Vec<_> = families.into_iter().collect();
    let observed = [births(source, &families)?, births(native, &families)?];
    let unchanged = |ordinal| Rotation {
        ordinal,
        ..Rotation::default()
    };
    for family in families {
        let eligible = |side: usize| {
            observed[side]
                .iter()
                .filter(|(id, birth)| {
                    (id.0, id.1.as_str(), id.2) == (family.0, family.1.as_str(), family.2)
                        && birth.model().get("attachment").is_some_and(Value::is_null)
                        && !result[side].contains_key(*id)
                })
                .collect::<Vec<_>>()
        };
        let sources = eligible(0);
        let natives = eligible(1);
        if sources.is_empty() || sources.len() != natives.len() {
            continue;
        }
        let candidates: Vec<Vec<_>> = sources
            .iter()
            .map(|(id, birth)| {
                natives
                    .iter()
                    .filter_map(|(other, other_birth)| {
                        let rotation = unchanged(id.3);
                        same_history([birth, other_birth], [&rotation, &rotation])
                            .is_ok()
                            .then(|| ((*other).clone(), rotation))
                    })
                    .collect()
            })
            .collect();
        if let Some(matches) = match_births(candidates) {
            for (id, _) in &sources {
                result[0].insert((*id).clone(), unchanged(id.3));
            }
            result[1].extend(matches);
        }
    }
    Ok(())
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Choices {
    heading: f64,
    origin: Option<[f64; 3]>,
    first_step: [f64; 3],
    first_offset: [f64; 3],
    offsets: [Option<ValueRange>; 3],
    angles: [Option<ValueRange>; 3],
    angle_additions: Option<[f32; 3]>,
    vertical_velocity: Option<ValueRange>,
    model: ValueRange,
    lifetime: Option<u64>,
    // Old normalized traces retained matrices but omitted these deterministic
    // fields. This declaration is allowed only for an unchanging authored
    // orientation and model slot; the observed matrix still proves its basis.
    static_binding: Option<StaticBinding>,
    angular_velocity: Option<[f64; 3]>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct StaticBinding {
    angles: [f64; 3],
    model: u64,
}

impl Choices {
    fn validate(&self, template: &Template) -> Result<()> {
        self.model.validate()?;
        if let Some(binding) = &self.static_binding {
            ensure!(
                self.angles.iter().all(Option::is_none)
                    && self.model.min == self.model.max
                    && f64::from(self.model.min) == binding.model as f64
                    && binding.angles.iter().all(|angle| angle.is_finite()),
                "authored static binding contains a random field"
            );
        }
        ensure!(
            self.model.draw.is_none() && !self.model.reverse,
            "shared or reversed model choices are unsupported"
        );
        ensure!(
            self.heading.is_finite()
                && self
                    .first_step
                    .iter()
                    .chain(&self.first_offset)
                    .all(|x| x.is_finite())
                && self.offsets[1].is_none()
                && (self.origin.is_some() || self.offsets.iter().all(Option::is_none))
                && (self.angles[1].is_none()
                    || self.first_step[2] == 0.
                    || self.angular_velocity.is_some())
                && self
                    .angular_velocity
                    .is_none_or(|velocity| velocity.iter().all(|v| v.is_finite()))
                && self.lifetime.is_none_or(|lifetime| lifetime > 0),
            "unsupported random model birth"
        );
        // A draw can write its target directly or through the temporary
        // register. Keep those encodings together as one mandatory choice.
        let mut modifiers = Vec::new();
        let mut scalar = |target, range: ValueRange, max| -> Result<()> {
            range.validate()?;
            let limit = (f64::from(range.max) * 10.).round() + 1.;
            ensure!(
                range.draw.is_none()
                    && !range.reverse
                    && range.min == -range.max
                    && range.step == 0.1
                    && (2. ..=max).contains(&limit),
                "unsupported scalar birth choice at {target:#x}"
            );
            let divisor = limit as u16;
            modifiers.push(vec![
                vec![11, target, divisor, 0],
                vec![11, 0x7ff8, divisor, 0, 8, target, 0, 0, 0x7ff8, 0],
            ]);
            Ok(())
        };
        for (base, ranges, max) in [(0x34, &self.offsets, 1800.), (0x58, &self.angles, 3600.)] {
            for (axis, range) in ranges.iter().enumerate() {
                if let Some(range) = range {
                    scalar(base + axis as u16 * 4, *range, max)?;
                }
            }
        }
        if let Some(range) = self.vertical_velocity {
            ensure!(
                self.origin.is_some() && self.offsets.iter().all(Option::is_none),
                "unsupported vertical birth velocity"
            );
            scalar(0x44, range, 1800.)?;
        }
        for (axis, addition) in self
            .angle_additions
            .unwrap_or_default()
            .into_iter()
            .enumerate()
        {
            ensure!(addition.is_finite(), "invalid fixed angle addition");
            if addition != 0. {
                let bits = addition.to_bits();
                let target = 0x58 + axis as u16 * 4;
                modifiers.push(vec![vec![
                    8,
                    target,
                    (bits >> 16) as u16,
                    bits as u16,
                    0,
                    0,
                ]]);
            }
        }
        let model = self.model;
        ensure!(
            model.min >= 0.
                && model.max <= 255.
                && model.min.fract() == 0.
                && model.max.fract() == 0.
                && (model.min == model.max || model.step == 1.),
            "invalid model choices"
        );
        let mut words = template.modifier_words.as_slice();
        let first = model.min as u16;
        if model.min != model.max {
            let count = (model.max - model.min) as u16 + 1;
            let mut assignments = vec![
                vec![2, 0x7ffc, count, 0, 12, 0xd4, 0x7ffc, 0],
                vec![
                    2, 0x7ffc, count, 0, 3, 0x7ffc, first, 0, 10, 0xd4, 0x7ffc, 0,
                ],
            ];
            if first == 0 {
                assignments.push(vec![2, 0x7ffc, count, 0, 10, 0xd4, 0x7ffc, 0]);
            }
            modifiers.push(assignments);
        } else {
            let assignment = vec![0, 0x7ffc, first, 0, 10, 0xd4, 0x7ffc, 0];
            if words
                .windows(assignment.len())
                .any(|block| block == assignment)
            {
                modifiers.push(vec![assignment]);
            }
        }
        // Independent draw blocks may be reordered, never omitted or reused.
        while words != [u16::MAX] {
            if let Some(mut remaining) = words.strip_prefix(&[11, 0x7ff8, 1, 0]) {
                // A draw modulo one only allows zero additions to known vector fields.
                let before = remaining.len();
                while let [8, target, 0, 0, 0x7ff8, 0, rest @ ..] = remaining {
                    let allowed = [0x34, 0x40, 0x58, 0xb0]
                        .into_iter()
                        .any(|base| [base, base + 4, base + 8].contains(target));
                    ensure!(allowed, "zero birth addition targets an unsupported field");
                    remaining = rest;
                }
                ensure!(remaining.len() < before, "zero birth draw has no additions");
                words = remaining;
                continue;
            }
            let (index, rest) = modifiers
                .iter()
                .enumerate()
                .find_map(|(i, variants)| {
                    let rest = variants
                        .iter()
                        .find_map(|block| words.strip_prefix(block.as_slice()))?;
                    Some((i, rest))
                })
                .context("birth choices differ from the independently bound modifier")?;
            modifiers.remove(index);
            words = rest;
        }
        ensure!(
            modifiers.is_empty(),
            "birth modifier omitted an authored choice"
        );
        Ok(())
    }
}

/// Both recipe families must identify every observed instance by family,
/// parent program and birth clock. Yaw has a unique canonical first frame.
/// Other simultaneous births can require a complete lifetime assignment.
fn validate_births(
    source: &Trace,
    native: &Trace,
    result: &mut [Rotations; 2],
    rule: Rule,
) -> Result<()> {
    let field = match rule {
        Rule::Yaw => "effect_random_yaw",
        Rule::Choices => "effect_random_births",
    };
    let descriptors: Vec<Descriptor> = source.setup.list(field)?;
    let families: Vec<_> = descriptors
        .iter()
        .map(|d| (d.owner, d.bank.clone(), d.member))
        .collect();
    let observed = [births(source, &families)?, births(native, &families)?];
    ensure!(
        observed
            .iter()
            .all(|births| births.len() == descriptors.len()),
        "{field} descriptors do not cover every instance"
    );
    let mut bindings = Vec::new();
    for d in descriptors {
        let id = (d.owner, d.bank, d.member, d.ordinal);
        ensure!(
            d.template.binds(&id.1, d.member)
                && d.program_clock <= d.birth_clock
                && [source, native].into_iter().all(|trace| program_started(
                    trace,
                    &id,
                    d.template.program,
                    d.program_clock
                )),
            "{field} parent program or binding differs for {id:?}"
        );
        let birth = observed[0]
            .get(&id)
            .context("source birth ordinal differs")?;
        ensure!(birth.clock == d.birth_clock, "source birth clock differs");
        let matches = observed[1].iter().filter(|(other, sample)| {
            other.0 == id.0 && other.1 == id.1 && other.2 == id.2 && sample.clock == birth.clock
        });
        let rotation = match rule {
            Rule::Yaw => {
                let yaw = &Yaw::deserialize(&d.modifier)?;
                let mut words = vec![11, 0x5c, 1800, 0];
                if let Some(slot) = yaw.fixed_model {
                    ensure!(slot <= 255, "invalid fixed yaw model slot");
                    words.extend([0, 0x7ffc, slot as u16, 0, 10, 0xd4, 0x7ffc, 0]);
                    yaw_model_binding(birth, slot, true)?;
                }
                words.push(u16::MAX);
                ensure!(
                    yaw.first_step.is_finite() && d.template.modifier_words == words,
                    "random yaw lacks an independently bound scalar modifier"
                );
                let rotation = yaw_rotation(birth.model(), yaw, id.3)?;
                let mut expected = birth.model().clone();
                apply(&mut expected, &rotation, 0)?;
                let mut candidates = Vec::new();
                for (other, sample) in matches {
                    if result[1].contains_key(other)
                        || yaw
                            .fixed_model
                            .is_some_and(|slot| yaw_model_binding(sample, slot, false).is_err())
                    {
                        continue;
                    }
                    let native = yaw_rotation(sample.model(), yaw, id.3)?;
                    let mut model = sample.model().clone();
                    apply(&mut model, &native, 0)?;
                    if super::compare::equal(&expected, &model, "random-yaw birth").is_ok() {
                        candidates.push((other.clone(), native));
                    }
                }
                ensure!(
                    candidates.len() == 1,
                    "random-yaw birth {id:?} clock={} has {} native matches",
                    birth.clock,
                    candidates.len()
                );
                result[1].extend(candidates);
                rotation
            }
            Rule::Choices => {
                let choice = &Choices::deserialize(&d.modifier)?;
                choice.validate(&d.template)?;
                let rotation = choice_rotation(birth, choice, id.3, true)?;
                let mut candidates: Vec<_> = matches
                    .filter_map(|(other, sample)| {
                        choice_rotation(sample, choice, id.3, false)
                            .ok()
                            .map(|native| (other.clone(), native))
                    })
                    .collect();
                if candidates.len() > 1 {
                    // Projectile-following ambiguity needs a separate trajectory proof.
                    ensure!(choice.origin.is_some(), "ambiguous attached random birth");
                    candidates.retain(|(other, native)| {
                        same_history([birth, &observed[1][other]], [&rotation, native]).is_ok()
                    });
                }
                ensure!(
                    !candidates.is_empty(),
                    "random birth has no matching lifetime"
                );
                bindings.push(candidates);
                rotation
            }
        };
        ensure!(
            result[0].insert(id, rotation).is_none(),
            "duplicate random birth binding"
        );
    }
    for (id, rotation) in match_births(bindings)
        .context("random birth histories have no one-to-one lifetime matching")?
    {
        ensure!(
            result[1].insert(id, rotation).is_none(),
            "duplicate random birth binding"
        );
    }
    Ok(())
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct RelativeTemplate {
    metadata: super::content_evidence::Evidence,
    member: u64,
    program: u64,
}

fn validate_relative(source: &Trace, native: &Trace, result: &mut [Rotations; 2]) -> Result<()> {
    let templates: Vec<RelativeTemplate> = source.setup.list("effect_relative_rotations")?;
    for template in templates {
        let metadata = super::content_evidence::effect_value(
            template.metadata.registered_effect(&source.setup)?,
        )?;
        let bank = template.metadata.source_digest()?;
        ensure!(digest(bank), "invalid relative rotation bank");
        let declaration = &metadata["actors"][template.member as usize];
        let slot = declaration["binding"].uint("slot")?;
        let particle: resonance_content::battle_effect::ParticleTemplate =
            serde_json::from_value(declaration["template"].clone())?;
        let resonance_content::battle_effect::ParticleGeometry::Size {
            value: scale,
            velocity,
            acceleration,
        } = &particle.state.geometry
        else {
            anyhow::bail!("relative rotation requires size geometry");
        };
        let scale = (*scale).map(f64::from);
        let program = metadata["programs"][template.program as usize]
            .as_array()
            .context("missing relative rotation program")?;
        let [emission] = program.as_slice() else {
            anyhow::bail!("relative rotation has additional operations");
        };
        let birth = &emission["operation"]["birth"];
        ensure!(
            declaration["kind"] == "model_particle"
                && declaration["binding"]["animation"].is_null()
                && !metadata["art"]["models"][slot.to_string()].is_null()
                && particle.follow_origin
                && !particle.follow_orientation
                && scale.iter().all(|value| value.is_finite() && *value > 0.)
                && *velocity == [0.; 3]
                && *acceleration == [0.; 3]
                && emission["at"] == 0
                && emission["operation"]["kind"] == "spawn"
                && emission["operation"]["particle"] == template.member
                && birth.as_object().is_some_and(|fields| fields.len() == 2)
                && birth["random_draws"] == 3,
            "unsupported relative rotation recipe"
        );
        for axis in 0..3 {
            let range = &birth["angles"][axis];
            let min = range.number("min")?;
            let max = range.number("max")?;
            ensure!(
                min <= -179.9
                    && max >= 179.9
                    && min >= -360.
                    && max <= 360.
                    && range["draw"] == axis,
                "birth does not independently randomize every rotation axis"
            );
        }
        let owner = source.setup.uint("owner")?;
        let families = [(owner, bank.to_owned(), template.member)];
        let observed = [births(source, &families)?, births(native, &families)?];
        ensure!(
            !observed[0].is_empty() && observed[0].len() == observed[1].len(),
            "relative model instance count differs"
        );
        let mut used = BTreeSet::new();
        for (id, birth) in &observed[0] {
            let (native_id, native_birth) = observed[1]
                .iter()
                .filter(|(other, candidate)| {
                    !used.contains(*other)
                        && candidate.clock == birth.clock
                        && candidate.model()["attachment"] == birth.model()["attachment"]
                })
                .only()
                .context("relative model lacks a unique projectile binding")?;
            let mut rotations = [
                relative_rotation(source, id, birth, template.program, slot, scale)?,
                relative_rotation(
                    native,
                    native_id,
                    native_birth,
                    template.program,
                    slot,
                    scale,
                )?,
            ];
            rotations[1].ordinal = id.3;
            same_history([birth, native_birth], [&rotations[0], &rotations[1]])?;
            let [source_rotation, native_rotation] = rotations;
            ensure!(
                result[0].insert(id.clone(), source_rotation).is_none()
                    && result[1]
                        .insert(native_id.clone(), native_rotation)
                        .is_none(),
                "relative rotation already normalized"
            );
            used.insert(native_id.clone());
        }
    }
    Ok(())
}

fn relative_rotation(
    trace: &Trace,
    id: &Key,
    birth: &Birth<'_>,
    program: u64,
    slot: u64,
    scale: [f64; 3],
) -> Result<Rotation> {
    ensure!(
        birth.model()["attachment"]["kind"] == "projectile"
            && program_started(trace, id, program, birth.clock),
        "relative rotation is not bound to its projectile program"
    );
    let mut relative = Relative {
        basis: rotation_basis(birth.model(), scale)?,
        frames: BTreeMap::new(),
    };
    let mut particle_id = None;
    for (offset, sample) in birth.samples.iter().enumerate() {
        let model = sample.model;
        rotation_basis(model, scale)?;
        ensure!(
            model["attachment"] == birth.model()["attachment"]
                && model["model"]["clip"].is_null()
                && model["model"]["frame"].is_null(),
            "relative model binding changed"
        );
        let particle = sample
            .particle()
            .context("relative model particle is ambiguous")?;
        let age = particle.uint("age")?;
        let actual_id = particle.uint("id")?;
        ensure!(
            particle["initialized"] == true
                && age == (offset + 1) as u64
                && particle_id.is_none_or(|id| id == actual_id)
                && particle
                    .get("model_slot")
                    .is_none_or(|observed| observed.as_u64() == Some(slot)),
            "relative model age, identity or fixed mesh differs"
        );
        particle_id = Some(actual_id);
        relative.frames.insert(birth.first_frame + offset, age);
    }
    Ok(Rotation {
        ordinal: id.3,
        relative: Some(relative),
        ..Rotation::default()
    })
}

fn rotation_basis(model: &Value, scale: [f64; 3]) -> Result<[[f64; 3]; 3]> {
    let world = world(model)?;
    let basis: [[f64; 3]; 3] = std::array::from_fn(|row| {
        std::array::from_fn(|column| world[row * 4 + column] / scale[column])
    });
    for first in 0..3 {
        for second in 0..3 {
            let dot: f64 = (0..3)
                .map(|row| basis[row][first] * basis[row][second])
                .sum();
            super::compare::equal(
                &Value::from(dot),
                &Value::from(if first == second { 1. } else { 0. }),
                "relative model positive scale and orthogonality",
            )?;
        }
    }
    let determinant = basis[0][0] * (basis[1][1] * basis[2][2] - basis[1][2] * basis[2][1])
        - basis[0][1] * (basis[1][0] * basis[2][2] - basis[1][2] * basis[2][0])
        + basis[0][2] * (basis[1][0] * basis[2][1] - basis[1][1] * basis[2][0]);
    super::compare::equal(
        &Value::from(determinant),
        &Value::from(1.),
        "relative model handedness",
    )?;
    Ok(basis)
}

/// Commit one complete one-to-one match, or leave all bindings untouched.
fn match_births(mut candidates: Vec<Vec<(Key, Rotation)>>) -> Option<Rotations> {
    let mut assigned = BTreeMap::new();
    for index in 0..candidates.len() {
        if !assign_birth(index, &candidates, &mut assigned, &mut BTreeSet::new()) {
            return None;
        }
    }
    assigned
        .into_iter()
        .map(|(id, index)| {
            let options = &mut candidates[index];
            let selected = options.iter().position(|(key, _)| key == &id)?;
            Some(options.swap_remove(selected))
        })
        .collect()
}

fn assign_birth(
    index: usize,
    candidates: &[Vec<(Key, Rotation)>],
    assigned: &mut BTreeMap<Key, usize>,
    visited: &mut BTreeSet<Key>,
) -> bool {
    for (id, _) in &candidates[index] {
        if !visited.insert(id.clone()) {
            continue;
        }
        if assigned
            .get(id)
            .copied()
            .is_none_or(|previous| assign_birth(previous, candidates, assigned, visited))
        {
            assigned.insert(id.clone(), index);
            return true;
        }
    }
    false
}

fn same_history(births: [&Birth<'_>; 2], rotations: [&Rotation; 2]) -> Result<()> {
    ensure!(
        births[0].first_frame == births[1].first_frame
            && births[0].samples.len() == births[1].samples.len(),
        "random model birth or retirement differs"
    );
    for index in 0..births[0].samples.len() {
        let frame = births[0].first_frame + index;
        let mut models = births.map(|birth| birth.samples[index].model.clone());
        for side in 0..2 {
            apply(&mut models[side], rotations[side], frame)?;
        }
        super::compare::equal(&models[0], &models[1], "random model lifetime")?;
    }
    Ok(())
}

fn admit(value: f64, range: ValueRange) -> Result<()> {
    range.validate()?;
    let (min, max, step) = (
        f64::from(range.min),
        f64::from(range.max),
        f64::from(range.step),
    );
    if min == max {
        super::compare::equal(&Value::from(value), &Value::from(min), "fixed birth value")?;
    } else {
        ensure!(
            step > 0. && value.is_finite(),
            "invalid discrete birth choice"
        );
        let index = (value - min) / step;
        let nearest = index.round();
        ensure!(
            nearest >= 0.
                && min + nearest * step <= max + step * 0.01
                && (index - nearest).abs() <= 0.01,
            "birth value {value} is outside authored discrete choices"
        );
    }
    Ok(())
}

fn choice_rotation(
    birth: &Birth<'_>,
    choice: &Choices,
    ordinal: u64,
    source: bool,
) -> Result<Rotation> {
    let particle = birth.samples[0]
        .particle()
        .context("model birth lacks a unique particle identity")?;
    let particle_id = particle.uint("id")?;
    let angles: [f64; 3] = if source && particle.get("angles").is_none() {
        choice
            .static_binding
            .as_ref()
            .context("missing actual birth angles")?
            .angles
    } else {
        serde_json::from_value(particle["angles"].clone())?
    };
    let offset: [f64; 3] = serde_json::from_value(particle["offset"].clone())?;
    let delta = std::array::from_fn::<_, 3, _>(|axis| offset[axis] - choice.first_offset[axis]);
    let (sin, cos) = choice.heading.to_radians().sin_cos();
    let local = [
        cos * delta[0] - sin * delta[2],
        delta[1],
        sin * delta[0] + cos * delta[2],
    ];
    let mut rotation = Rotation {
        ordinal,
        spin: choice.angular_velocity.map(|velocity| Spin {
            first: angles,
            velocity,
            frames: BTreeMap::new(),
        }),
        scaled_pitch: choice.angles[0].is_some(),
        ..Rotation::default()
    };
    let base_angles = [0., choice.heading, 0.];
    let mut admitted_offset = [0.; 3];
    for axis in 0..3 {
        if let Some(range) = choice.angles[axis] {
            let initial = angles[axis] - choice.first_step[axis];
            admit(initial, range)?;
            rotation.initial[axis] = initial;
        } else {
            super::compare::equal(
                &Value::from(angles[axis]),
                &Value::from(base_angles[axis] + choice.first_step[axis]),
                "deterministic birth angle",
            )?;
        }
        if axis == 1
            && let Some(range) = choice.vertical_velocity
        {
            admit(local[axis], range)?;
            rotation.motion = Some(Motion {
                vertical_velocity: local[axis],
                frames: BTreeMap::new(),
            });
        } else if let Some(range) = choice.offsets[axis] {
            admit(local[axis], range)?;
            admitted_offset[axis] = local[axis];
        } else {
            super::compare::equal(
                &Value::from(local[axis]),
                &Value::from(0.),
                "deterministic birth offset",
            )?;
        }
    }
    rotation.offset = [
        cos * admitted_offset[0] + sin * admitted_offset[2],
        0.,
        cos * admitted_offset[2] - sin * admitted_offset[0],
    ];
    let slot = if source && particle.get("model_slot").is_none() {
        choice
            .static_binding
            .as_ref()
            .context("missing actual model choice")?
            .model
    } else {
        particle.uint("model_slot")?
    };
    admit(slot as f64, choice.model)?;
    ensure!(
        choice
            .lifetime
            .is_none_or(|lifetime| birth.samples.len() == lifetime as usize),
        "random model lifetime differs"
    );
    for (offset, sample) in birth.samples.iter().enumerate() {
        let index = birth.first_frame + offset;
        let model = sample.model;
        let particle = sample
            .frame
            .rows("particles")?
            .iter()
            .filter(|particle| particle["id"] == particle_id)
            .only()
            .context("random model identity changed during its lifetime")?;
        ensure!(
            particle["initialized"] == true
                && (particle["model_slot"] == slot
                    || (source
                        && particle.get("model_slot").is_none()
                        && choice
                            .static_binding
                            .as_ref()
                            .is_some_and(|binding| binding.model == slot)))
                && particle_matches(particle, model)
                && model["model"]["clip"].is_null()
                && model["model"]["frame"].is_null()
                && if choice.origin.is_some() {
                    model["attachment"].is_null()
                } else {
                    model["attachment"]["kind"] == "projectile"
                },
            "random model binding changed"
        );
        if let Some(binding) = &choice.static_binding {
            if let Some(observed) = particle.get("angles") {
                super::compare::equal(
                    observed,
                    &serde_json::to_value(binding.angles)?,
                    "authored static model angles",
                )?;
            }
            positive_scale(model, binding.angles)?;
        }
        if let Some(spin) = &mut rotation.spin {
            let age = particle.uint("age")?;
            let previous = spin.frames.last_key_value().map(|(_, (age, _))| *age);
            ensure!(
                previous.map_or(age == 1, |previous| age == previous || age == previous + 1),
                "model spin age is discontinuous"
            );
            let angles: [f64; 3] = serde_json::from_value(particle["angles"].clone())?;
            if choice.origin.is_some() {
                let expected = std::array::from_fn::<_, 3, _>(|axis| {
                    spin.first[axis] + spin.velocity[axis] * (age - 1) as f64
                });
                super::compare::equal(
                    &particle["angles"],
                    &serde_json::to_value(expected)?,
                    "authored model spin",
                )?;
            }
            // Projectile contact and rebound can change angular velocity. Keep
            // every observed angle so the comparison retains those responses.
            positive_scale(model, angles)?;
            spin.frames.insert(index, (age, angles));
        } else if rotation.scaled_pitch {
            positive_scale(model, serde_json::from_value(particle["angles"].clone())?)?;
        }
        if let Some(origin) = choice.origin {
            super::compare::equal(
                &particle["origin"],
                &serde_json::to_value(origin)?,
                "retained model origin",
            )?;
        }
        if let Some(motion) = &mut rotation.motion {
            let age = particle.uint("age")?;
            let previous = motion.frames.last_key_value().map(|(_, age)| *age);
            ensure!(
                previous.map_or(age == 1, |previous| age == previous || age == previous + 1),
                "particle motion age is discontinuous"
            );
            super::compare::equal(
                &particle["offset"][1],
                &Value::from(choice.first_offset[1] + motion.vertical_velocity * age as f64),
                "retained vertical birth velocity",
            )?;
            motion.frames.insert(index, age);
        }
    }
    Ok(rotation)
}

/// One contiguous lifetime. Every comparison uses these same observations,
/// including when several indistinguishable births must be paired across traces.
struct Birth<'a> {
    clock: u64,
    first_frame: usize,
    samples: Vec<Sample<'a>>,
}

impl Birth<'_> {
    fn model(&self) -> &Value {
        self.samples[0].model
    }
}

struct Sample<'a> {
    frame: &'a Value,
    model: &'a Value,
}

impl<'a> Sample<'a> {
    fn particle(&self) -> Option<&'a Value> {
        self.frame["particles"]
            .as_array()?
            .iter()
            .filter(|particle| particle_matches(particle, self.model))
            .only()
    }
}

fn births<'a>(
    trace: &'a Trace,
    families: &[(u64, String, u64)],
) -> Result<BTreeMap<Key, Birth<'a>>> {
    let mut births: BTreeMap<Key, Birth<'a>> = BTreeMap::new();
    if families.is_empty() {
        return Ok(births);
    }
    let start = trace.start_tick()?;
    for (index, frame) in trace.frames.iter().enumerate() {
        for model in effect_models(frame)? {
            let id = key(model)?;
            if !families
                .iter()
                .any(|family| id.0 == family.0 && id.1 == family.1 && id.2 == family.2)
            {
                continue;
            }
            if let Some(birth) = births.get_mut(&id) {
                ensure!(
                    birth.first_frame + birth.samples.len() == index,
                    "random-yaw identity duplicated or reappeared after retirement"
                );
                birth.samples.push(Sample { frame, model });
            } else {
                let clock = frame["combat_tick"]
                    .as_u64()
                    .and_then(|clock| clock.checked_sub(start))
                    .context("invalid model birth clock")?;
                births.insert(
                    id,
                    Birth {
                        clock,
                        first_frame: index,
                        samples: vec![Sample { frame, model }],
                    },
                );
            }
        }
    }
    Ok(births)
}

fn yaw_model_binding(birth: &Birth<'_>, slot: u64, source: bool) -> Result<()> {
    let mut particle_id = None;
    for (offset, sample) in birth.samples.iter().enumerate() {
        let particle = sample
            .particle()
            .context("fixed yaw model lacks a unique particle")?;
        let observed_id = particle.uint("id")?;
        ensure!(
            particle_id.is_none_or(|id| id == observed_id)
                && particle["initialized"] == true
                && particle["age"] == offset + 1
                && (particle["model_slot"] == slot
                    || (source && particle.get("model_slot").is_none())),
            "fixed yaw model identity, age or authored slot differs"
        );
        particle_id = Some(observed_id);
    }
    Ok(())
}

fn yaw_rotation(model: &Value, yaw: &Yaw, ordinal: u64) -> Result<Rotation> {
    ensure!(
        model.get("attachment").is_some_and(Value::is_null),
        "random-yaw model is not detached"
    );
    let initial_world = world(model)?;
    let observed = (-initial_world[8]).atan2(initial_world[0]).to_degrees();
    let initial = (observed - yaw.first_step + 180.).rem_euclid(360.) - 180.;
    ensure!(
        initial.abs() <= 179.901 && (initial * 10. - (initial * 10.).round()).abs() <= 0.01,
        "initial model yaw {initial} is outside the authored tenth-degree choices"
    );
    let rotation = Rotation {
        initial: [0., initial, 0.],
        ordinal,
        ..Rotation::default()
    };
    let mut model = model.clone();
    apply(&mut model, &rotation, 0)?;
    let canonical = world(&model)?;
    let [sx, sy, sz] = [0, 1, 2].map(|column| column_length(&initial_world, column));
    ensure!(
        [sx, sy, sz].into_iter().all(|scale| scale > 0.),
        "random-yaw model has nonpositive scale"
    );
    let (sine, cosine) = yaw.first_step.to_radians().sin_cos();
    let expected = [
        cosine * sx,
        -sine * sy,
        0.,
        initial_world[3],
        0.,
        0.,
        sz,
        initial_world[7],
        -sine * sx,
        -cosine * sy,
        0.,
        initial_world[11],
    ];
    super::compare::equal(
        &serde_json::to_value(expected)?,
        &serde_json::to_value(canonical)?,
        "random-yaw birth pitch, roll or scale",
    )?;
    Ok(rotation)
}

/// Remove only the admitted constant draw, and retain the birth-time identity
/// mapping for the full lifetime. Translation and later angular motion stay strict.
pub(super) fn canonicalize(model: &mut Value, rotations: &Rotations, frame: usize) -> Result<()> {
    let Some(rotation) = rotations.get(&key(model)?) else {
        return Ok(());
    };
    apply(model, rotation, frame)
}

fn apply(model: &mut Value, rotation: &Rotation, frame: usize) -> Result<()> {
    let mut world = world(model)?;
    if let Some(relative) = &rotation.relative {
        let original = world;
        for row in 0..3 {
            for column in 0..3 {
                world[row * 4 + column] = (0..3)
                    .map(|axis| relative.basis[axis][row] * original[axis * 4 + column])
                    .sum();
            }
        }
        model["rotation_age"] = (*relative
            .frames
            .get(&frame)
            .context("missing relative rotation age")?)
        .into();
    }
    if let Some(spin) = &rotation.spin {
        let (age, observed) = spin.frames.get(&frame).context("missing model spin age")?;
        let angles = std::array::from_fn(|axis| observed[axis] - rotation.initial[axis]);
        let basis = angle_basis(angles);
        // Euler increments on multiple axes do not commute with a constant
        // inverse birth rotation. Every observed basis was independently
        // checked against its retained angles above; retain its column scales.
        for column in 0..3 {
            let scale = column_length(&world, column);
            for row in 0..3 {
                world[row * 4 + column] = basis[row][column] * scale;
            }
        }
        model["rotation_age"] = (*age).into();
    }
    // Pitch rotates between the Y/Z basis vectors, not their scale magnitudes.
    // Positive scales were independently checked against retained particle angles.
    let [sy, sz] = if rotation.scaled_pitch {
        [1, 2].map(|column| column_length(&world, column))
    } else {
        [1.; 2]
    };
    // Inverse birth roll and yaw act on the left; inverse pitch acts on the right.
    // Only constant birth choices are removed, never the subsequent motion.
    for (angle, first, second) in if rotation.spin.is_none() {
        [(rotation.initial[2], 0, 4), (rotation.initial[1], 8, 0)]
    } else {
        [(0., 0, 4), (0., 8, 0)]
    } {
        let (sine, cosine) = angle.to_radians().sin_cos();
        for column in 0..3 {
            let a = world[first + column];
            let b = world[second + column];
            world[first + column] = cosine * a + sine * b;
            world[second + column] = cosine * b - sine * a;
        }
    }
    if let Some(motion) = &rotation.motion {
        let age = motion
            .frames
            .get(&frame)
            .context("missing vertical motion age")?;
        world[7] -= motion.vertical_velocity * *age as f64;
        model["motion_age"] = (*age).into();
    }
    let (sine, cosine) = if rotation.spin.is_none() {
        rotation.initial[0]
    } else {
        0.
    }
    .to_radians()
    .sin_cos();
    for row in 0..3 {
        let y = world[row * 4 + 1] / sy;
        let z = world[row * 4 + 2] / sz;
        world[row * 4 + 1] = (cosine * y - sine * z) * sy;
        world[row * 4 + 2] = (sine * y + cosine * z) * sz;
        world[row * 4 + 3] -= rotation.offset[row];
    }
    model["model"]["world"] = serde_json::to_value(world)?;
    model["ordinal"] = rotation.ordinal.into();
    Ok(())
}

fn angle_basis(angles: [f64; 3]) -> [[f64; 3]; 3] {
    let [(sx, cx), (sy, cy), (sz, cz)] = angles.map(|angle| angle.to_radians().sin_cos());
    [
        [cy * cz, sx * sy * cz - cx * sz, cx * sy * cz + sx * sz],
        [cy * sz, sx * sy * sz + cx * cz, cx * sy * sz - sx * cz],
        [-sy, sx * cy, cx * cy],
    ]
}

fn column_length(world: &[f64; 12], column: usize) -> f64 {
    (0..3)
        .map(|row| world[row * 4 + column].powi(2))
        .sum::<f64>()
        .sqrt()
}

fn positive_scale(model: &Value, angles: [f64; 3]) -> Result<()> {
    let basis = angle_basis(angles);
    let world = world(model)?;
    for column in 0..3 {
        let scale = (0..3)
            .map(|row| world[row * 4 + column] * basis[row][column])
            .sum::<f64>();
        ensure!(
            scale.is_finite() && scale > 0.,
            "ambiguous random-pitch scale"
        );
        for row in 0..3 {
            super::compare::equal(
                &Value::from(world[row * 4 + column]),
                &Value::from(scale * basis[row][column]),
                "random-pitch matrix differs from retained angles",
            )?;
        }
    }
    Ok(())
}

fn world(model: &Value) -> Result<[f64; 12]> {
    let world: [f64; 12] = serde_json::from_value(model["model"]["world"].clone())?;
    ensure!(
        world.iter().all(|value| value.is_finite()),
        "invalid model world"
    );
    Ok(world)
}

fn digest(value: &str) -> bool {
    value.len() == 64 && value.bytes().all(|byte| byte.is_ascii_hexdigit())
}

#[cfg(test)]
mod fixed_yaw_tests {
    use super::*;
    use serde_json::json;

    fn trace(initial: f64, source: bool) -> Trace {
        let bank = "a".repeat(64);
        let frames = (0..3)
            .map(|frame| {
                let basis = angle_basis([-90., initial + 0.25 * (frame + 1) as f64, 0.]);
                let world: [f64; 12] = std::array::from_fn(|index| {
                    if index % 4 == 3 {
                        0.
                    } else {
                        basis[index / 4][index % 4] * [1.1, 1.1, 1.][index % 4]
                    }
                });
                let model = json!({"owner":0,"bank":bank,"member":2,"ordinal":1,
                "attachment":null,"model":{"clip":null,"frame":null,"world":world}});
                let mut particle = json!({"id":1,"owner":0,"bank":bank,"member":2,
                "initialized":true,"age":frame+1,"model":model["model"],"model_slot":2});
                if source {
                    particle.as_object_mut().unwrap().remove("model_slot");
                }
                json!({"combat_tick":frame,"effect_models":if frame<2 {vec![model]} else {vec![]},
                "particles":if frame<2 {vec![particle]} else {vec![]}})
            })
            .collect();
        Trace {
            case: "fixed-yaw".into(),
            setup: json!({"effect_random_yaw":[{"owner":0,"bank":bank,"member":2,"ordinal":1,
                "birth_clock":0,"program_clock":0,"first_step":0.25,"fixed_model":2,
                "template":{"path":"authored.bank","sha256":bank,"member":2,"program":1,
                    "modifier_words":[11,92,1800,0,0,32764,2,0,10,212,32764,0,65535]}}]}),
            frames,
            events: vec![
                json!({"kind":"program_started","owner":0,"bank":bank,"program":1,"clock":0}),
            ],
            assessment: Value::Null,
            incomplete_observations: vec![],
        }
    }

    #[test]
    fn fixed_yaw_models_require_authored_slot_and_stable_particle_identity() {
        assert!(validate(&trace(35., true), &trace(-80., false)).is_ok());
        for (field, value) in [
            ("model_slot", json!(3)),
            ("id", json!(2)),
            ("age", json!(3)),
        ] {
            let mut wrong = trace(-80., false);
            wrong.frames[1]["particles"][0][field] = value;
            assert!(validate(&trace(35., true), &wrong).is_err());
        }
        let mut missing = trace(-80., false);
        missing.frames[0]["particles"][0]
            .as_object_mut()
            .unwrap()
            .remove("model_slot");
        assert!(validate(&trace(35., true), &missing).is_err());
        let mut wrong_source = trace(35., true);
        wrong_source.frames[0]["particles"][0]["model_slot"] = json!(3);
        assert!(validate(&wrong_source, &trace(-80., false)).is_err());
        let mut wrong_recipe = trace(35., true);
        wrong_recipe.setup["effect_random_yaw"][0]["template"]["modifier_words"][6] = json!(3);
        assert!(validate(&wrong_recipe, &trace(-80., false)).is_err());
    }
}

#[cfg(test)]
mod relative_tests {
    use super::*;
    use serde_json::json;

    fn model(angles: [f64; 3], x: f64) -> Value {
        let basis = angle_basis(angles);
        let world: [f64; 12] = std::array::from_fn(|index| {
            if index % 4 == 3 {
                if index == 3 { x } else { 0. }
            } else {
                basis[index / 4][index % 4]
            }
        });
        json!({"owner":0,"bank":"test","member":90,"ordinal":1,
            "attachment":{"kind":"projectile","projectile":1},
            "model":{"clip":null,"frame":null,"world":world}})
    }

    #[test]
    fn relative_birth_rotation_keeps_contact_spin_changes_and_placement() {
        let births = [model([25., 60., -30.], 4.), model([-10., 15., 80.], 4.)];
        let rotations = births.each_ref().map(|birth| Rotation {
            ordinal: 1,
            relative: Some(Relative {
                basis: rotation_basis(birth, [1.; 3]).unwrap(),
                frames: BTreeMap::from([(0, 1), (1, 2)]),
            }),
            ..Rotation::default()
        });
        for change in [5., -6.] {
            let mut frames = [
                model([25. + change, 60., -30.], 10.),
                model([-10. + change, 15., 80.], 10.),
            ];
            for side in 0..2 {
                apply(&mut frames[side], &rotations[side], 1).unwrap();
            }
            super::super::compare::equal(&frames[0], &frames[1], "relative rotation").unwrap();
            frames[1]["model"]["world"][3] = json!(11.);
            assert!(
                super::super::compare::equal(&frames[0], &frames[1], "relative placement").is_err()
            );
        }
        let mut wrong = model([-4., 15., 80.], 10.); // Wrong +6 spin instead of +5.
        let mut expected = model([30., 60., -30.], 10.);
        apply(&mut wrong, &rotations[1], 1).unwrap();
        apply(&mut expected, &rotations[0], 1).unwrap();
        assert!(super::super::compare::equal(&expected, &wrong, "relative spin").is_err());
    }

    #[test]
    fn observed_projectile_spin_keeps_contact_reversal_and_rejects_wrong_motion() {
        let initial = [[40., 20., 0.], [-70., -30., 0.]];
        let changes = [[2., 3., 0.], [4., 6., 0.], [-2., 9., 0.]];
        let mut rotations = initial.map(|initial| Rotation {
            initial,
            ordinal: 1,
            scaled_pitch: true,
            spin: Some(Spin {
                first: std::array::from_fn(|axis| initial[axis] + changes[0][axis]),
                velocity: [2., 3., 0.],
                frames: changes
                    .iter()
                    .enumerate()
                    .map(|(frame, change)| {
                        (
                            frame,
                            (
                                frame as u64 + 1,
                                std::array::from_fn(|axis| initial[axis] + change[axis]),
                            ),
                        )
                    })
                    .collect(),
            }),
            ..Rotation::default()
        });
        for frame in 0..changes.len() {
            let mut models = std::array::from_fn::<_, 2, _>(|side| {
                let angles = rotations[side].spin.as_ref().unwrap().frames[&frame].1;
                let model = model(angles, frame as f64);
                positive_scale(&model, angles).unwrap();
                model
            });
            for side in 0..2 {
                apply(&mut models[side], &rotations[side], frame).unwrap();
            }
            super::super::compare::equal(&models[0], &models[1], "projectile spin").unwrap();
        }
        let expected_angles = rotations[0].spin.as_ref().unwrap().frames[&2].1;
        let wrong = rotations[1]
            .spin
            .as_mut()
            .unwrap()
            .frames
            .get_mut(&2)
            .unwrap();
        wrong.1[0] += 8.; // Continuing +2 instead of reversing to -6 at contact.
        let mut models = [model(expected_angles, 2.), model(wrong.1, 2.)];
        for side in 0..2 {
            apply(&mut models[side], &rotations[side], 2).unwrap();
        }
        assert!(super::super::compare::equal(&models[0], &models[1], "contact spin").is_err());
    }

    #[test]
    fn relative_basis_rejects_scale_shear_and_reflection() {
        let base = model([0.; 3], 0.);
        assert!(rotation_basis(&base, [1.; 3]).is_ok());
        for (element, value) in [(0, 2.), (1, 0.2), (0, -1.)] {
            let mut wrong = base.clone();
            wrong["model"]["world"][element] = json!(value);
            assert!(rotation_basis(&wrong, [1.; 3]).is_err());
        }
    }
}
