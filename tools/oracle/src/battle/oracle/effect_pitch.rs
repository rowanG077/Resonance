//! Admit authored initial rotations while retaining each instance's later transform.
use super::{
    Observation, Trace, Witness,
    compare::{axes, equal, near},
    observation::{
        EffectKey as Key, Lifetime as Birth, Models, angle_basis, effect_key as key, model_world,
        particle_matches, row_major, scale as column_scales,
    },
};
use crate::battle::prelude::*;
use anyhow::{Context as ContextExt, Result};
use glam::{DAffine3, DMat3, DVec3};
use resonance_content::battle_effect::{ParticleBirth, ParticleGeometry, ValueRange};
use serde::Deserialize;
use serde_json::Value;

type Rotations = BTreeMap<Key, Rotation>;

pub(super) struct Validated {
    attached: [BTreeMap<Key, u64>; 2],
    debris: [super::ballistic_particles::Validated; 2],
    rotations: [Rotations; 2],
}

#[derive(Default)]
pub(super) struct Rotation {
    initial: [f64; 3],
    offset: [f64; 3],
    ordinal: u64,
    relative: Option<DMat3>,
    scaled_pitch: bool,
    frames: BTreeMap<usize, Correction>,
}

/// A particle can both spin and move vertically. The two projections must
/// always use one witnessed age, even when a combat pause repeats a sample.
struct Correction {
    age: u64,
    spin: Option<[f64; 3]>,
    rise: Option<f64>,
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

pub(super) fn validate(source: &Trace, native: &Trace) -> Result<Validated> {
    let tracks = [Models::record(source)?, Models::record(native)?];
    let attached = [tracks[0].attached()?, tracks[1].attached()?];
    let descriptors: Vec<Pitch> = source.setup.list("effect_random_pitch")?;
    let mut result = [BTreeMap::new(), BTreeMap::new()];
    for pitch in descriptors {
        let words = &pitch.template.modifier_words;
        (pitch.template.binds(&pitch.bank, pitch.member)
            && pitch.heading.is_finite()
            && pitch.first_step.is_finite()
            && matches!(words.as_slice(), [11, 0x58, _, 0, u16::MAX]))
        .require("random pitch lacks an independently bound scalar modifier")?;
        let extent = (i32::from(words[2] as i16).abs() - 1) as f64 * 0.1;
        (0. ..180.)
            .contains(&extent)
            .require("random pitch cannot be resolved from one matrix turn")?;
        let id = (pitch.owner, pitch.bank, pitch.member, pitch.ordinal);
        for (side, trace) in [source, native].into_iter().enumerate() {
            let birth = tracks[side]
                .observed
                .get(&id)
                .context("random-pitch model was not observed")?;
            let model = birth.model();
            (birth.clock() == pitch.birth_clock
                && program_started(trace, &id, pitch.template.program, pitch.birth_clock))
            .require("random-pitch birth clock or program differs")?;
            let up = world(model)?.matrix3.y_axis;
            let (sine, cosine) = pitch.heading.to_radians().sin_cos();
            let observed = (sine * up.x + cosine * up.z).atan2(up.y).to_degrees();
            let initial = (observed - pitch.first_step + 180.).rem_euclid(360.) - 180.;
            (initial.abs() <= extent + 0.001
                && (initial * 10. - (initial * 10.).round()).abs() <= 0.01)
                .require_with(|| {
                    format!(
                        "initial model pitch {initial} is outside the authored tenth-degree choices"
                    )
                })?;
            let rotation = Rotation {
                initial: [initial, 0., 0.],
                ordinal: pitch.ordinal,
                ..Rotation::default()
            };
            result[side]
                .insert(id.clone(), rotation)
                .is_none()
                .require("duplicate random-pitch model binding")?;
        }
    }
    for rule in [Rule::Yaw, Rule::Choices] {
        validate_births(&tracks, &mut result, rule)?;
    }
    validate_relative(&tracks, &mut result)?;
    match_detached_lifetimes(&tracks, &mut result)?;
    Ok(Validated {
        debris: super::ballistic_particles::validate(&tracks)?,
        attached,
        rotations: result,
    })
}

/// Allocation order is not visible identity. Reuse the admitted-birth lifetime
/// matcher without removing any transform for unqualified detached models.
/// A failed family remains untouched so the ordinary frame comparison reports
/// its geometry, missing instance or retirement difference.
fn match_detached_lifetimes(tracks: &[Models; 2], result: &mut [Rotations; 2]) -> Result<()> {
    let detached = |model: &Value| model.get("attachment").is_some_and(Value::is_null);
    let families: BTreeSet<_> = tracks
        .iter()
        .flat_map(|run| &run.observed)
        .filter(|(_, birth)| birth.samples.iter().any(|sample| detached(sample.row)))
        .map(|(id, _)| family(id))
        .collect();
    let observed = select_families(tracks, &families)?;
    let unchanged = |ordinal| Rotation {
        ordinal,
        ..Rotation::default()
    };
    for group in families {
        let eligible = |side: usize| {
            observed[side]
                .iter()
                .filter(|(id, birth)| {
                    family(id) == group
                        && detached(birth.model())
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
    // A fixed binding proves the same slot and orientation for every sample.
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
            (self.angles.iter().all(Option::is_none)
                && self.model.min == self.model.max
                && f64::from(self.model.min) == binding.model as f64
                && binding.angles.iter().all(|angle| angle.is_finite()))
            .require("authored static binding contains a random field")?;
        }
        (self.model.draw.is_none() && !self.model.reverse)
            .require("shared or reversed model choices are unsupported")?;
        (self.heading.is_finite()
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
            && self.lifetime.is_none_or(|lifetime| lifetime > 0))
        .require("unsupported random model birth")?;
        // A scalar may write its target directly or through the temporary
        // register. Compare decoded writes, once per authored field, so the
        // validation does not depend on instruction order or encoding.
        #[derive(PartialEq, Eq, PartialOrd, Ord)]
        enum Write {
            Draw(u16, u16),
            Add(u16, u32),
            Mesh,
        }
        use Write::*;
        let mut modifiers = BTreeSet::new();
        let mut scalar = |target, range: ValueRange, max| -> Result<()> {
            range.validate()?;
            let limit = (f64::from(range.max) * 10.).round() + 1.;
            (range.draw.is_none()
                && !range.reverse
                && range.min == -range.max
                && range.step == 0.1
                && (2. ..=max).contains(&limit))
            .require_with(|| format!("unsupported scalar birth choice at {target:#x}"))?;
            modifiers.insert(Draw(target, limit as u16));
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
            (self.origin.is_some() && self.offsets.iter().all(Option::is_none))
                .require("unsupported vertical birth velocity")?;
            scalar(0x44, range, 1800.)?;
        }
        for (axis, addition) in self
            .angle_additions
            .unwrap_or_default()
            .into_iter()
            .enumerate()
        {
            addition
                .is_finite()
                .require("invalid fixed angle addition")?;
            if addition != 0. {
                modifiers.insert(Add(0x58 + axis as u16 * 4, addition.to_bits()));
            }
        }
        let model = self.model;
        (model.min >= 0.
            && model.max <= 255.
            && model.min.fract() == 0.
            && model.max.fract() == 0.
            && (model.min == model.max || model.step == 1.))
            .require("invalid model choices")?;
        let mut words = template.modifier_words.as_slice();
        let first = model.min as u16;
        let count = (model.max - model.min) as u16 + 1;
        let fixed = [0, 0x7ffc, first, 0, 10, 0xd4, 0x7ffc, 0];
        if count > 1 || words.windows(fixed.len()).any(|block| block == fixed) {
            modifiers.insert(Mesh);
        }
        while words != [u16::MAX] {
            if let Some(mut remaining) = words.strip_prefix(&[11, 0x7ff8, 1, 0]) {
                // A draw modulo one only allows zero additions to known vector fields.
                let before = remaining.len();
                while let [8, target, 0, 0, 0x7ff8, 0, rest @ ..] = remaining {
                    let allowed = [0x34, 0x40, 0x58, 0xb0]
                        .into_iter()
                        .any(|base| [base, base + 4, base + 8].contains(target));
                    allowed.require("zero birth addition targets an unsupported field")?;
                    remaining = rest;
                }
                (remaining.len() < before).require("zero birth draw has no additions")?;
                words = remaining;
                continue;
            }
            let (write, rest) = match words {
                [11, 0x7ff8, n, 0, 8, target, 0, 0, 0x7ff8, 0, rest @ ..]
                | [11, target, n, 0, rest @ ..] => (Draw(*target, *n), rest),
                [8, target, hi, lo, 0, 0, rest @ ..] => {
                    (Add(*target, u32::from(*hi) << 16 | u32::from(*lo)), rest)
                }
                _ => {
                    let next = if count == 1 {
                        words.strip_prefix(&fixed)
                    } else {
                        // Relative model draws may add the authored base before assignment.
                        words.strip_prefix(&[2, 0x7ffc, count, 0]).and_then(|next| {
                            let relative = next
                                .strip_prefix(&[3, 0x7ffc, first, 0])
                                .or_else(|| (first == 0).then_some(next));
                            next.strip_prefix(&[12, 0xd4, 0x7ffc, 0])
                                .or_else(|| relative?.strip_prefix(&[10, 0xd4, 0x7ffc, 0]))
                        })
                    };
                    (Mesh, next.context("unsupported birth modifier")?)
                }
            };
            modifiers
                .remove(&write)
                .require("birth choices differ from the independently bound modifier")?;
            words = rest;
        }
        modifiers
            .is_empty()
            .require("birth modifier omitted an authored choice")
    }
}

/// Both recipe families must identify every observed instance by family,
/// parent program and birth clock. Yaw has a unique canonical first frame.
/// Other simultaneous births can require a complete lifetime assignment.
fn validate_births(tracks: &[Models; 2], result: &mut [Rotations; 2], rule: Rule) -> Result<()> {
    let [source, native] = tracks.each_ref().map(|run| run.trace);
    let field = match rule {
        Rule::Yaw => "effect_random_yaw",
        Rule::Choices => "effect_random_births",
    };
    let descriptors: Vec<Descriptor> = source.setup.list(field)?;
    let families = descriptors
        .iter()
        .map(|d| (d.owner, d.bank.as_str(), d.member))
        .collect();
    let observed = select_families(tracks, &families)?;
    observed
        .iter()
        .all(|births| births.len() == descriptors.len())
        .require_with(|| format!("{field} descriptors do not cover every instance"))?;
    let mut bindings = Vec::new();
    for d in descriptors {
        let id = (d.owner, d.bank, d.member, d.ordinal);
        (d.template.binds(&id.1, d.member)
            && d.program_clock <= d.birth_clock
            && [source, native]
                .into_iter()
                .all(|trace| program_started(trace, &id, d.template.program, d.program_clock)))
        .require_with(|| format!("{field} parent program or binding differs for {id:?}"))?;
        let birth = observed[0]
            .get(&id)
            .context("source birth ordinal differs")?;
        (birth.clock() == d.birth_clock).require("source birth clock differs")?;
        let matches = observed[1].iter().filter(|(other, sample)| {
            family(other) == family(&id) && sample.clock() == birth.clock()
        });
        let rotation = match rule {
            Rule::Yaw => {
                let yaw = &Yaw::deserialize(&d.modifier)?;
                let mut words = vec![11, 0x5c, 1800, 0];
                if let Some(slot) = yaw.fixed_model {
                    (slot <= 255).require("invalid fixed yaw model slot")?;
                    words.extend([0, 0x7ffc, slot as u16, 0, 10, 0xd4, 0x7ffc, 0]);
                    fixed_mesh(birth, slot)?;
                }
                words.push(u16::MAX);
                (yaw.first_step.is_finite() && d.template.modifier_words == words)
                    .require("random yaw lacks an independently bound scalar modifier")?;
                let rotation = yaw_rotation(birth.model(), yaw, id.3)?;
                let mut expected = birth.model().clone();
                apply(&mut expected, &rotation, 0)?;
                let mut candidates = Vec::new();
                for (other, sample) in matches {
                    if result[1].contains_key(other)
                        || yaw
                            .fixed_model
                            .is_some_and(|slot| fixed_mesh(sample, slot).is_err())
                    {
                        continue;
                    }
                    let native = yaw_rotation(sample.model(), yaw, id.3)?;
                    let mut model = sample.model().clone();
                    apply(&mut model, &native, 0)?;
                    if equal(&expected, &model, "random-yaw birth").is_ok() {
                        candidates.push((other.clone(), native));
                    }
                }
                (candidates.len() == 1).require_with(|| {
                    format!(
                        "random-yaw birth {id:?} clock={} has {} native matches",
                        birth.clock(),
                        candidates.len()
                    )
                })?;
                result[1].extend(candidates);
                rotation
            }
            Rule::Choices => {
                let choice = &Choices::deserialize(&d.modifier)?;
                choice.validate(&d.template)?;
                let rotation = choice_rotation(birth, choice, id.3)?;
                let mut candidates: Vec<_> = matches
                    .filter_map(|(other, sample)| {
                        choice_rotation(sample, choice, id.3)
                            .ok()
                            .map(|native| (other.clone(), native))
                    })
                    .collect();
                if candidates.len() > 1 {
                    // Projectile-following ambiguity needs a separate trajectory proof.
                    choice
                        .origin
                        .is_some()
                        .require("ambiguous attached random birth")?;
                    candidates.retain(|(other, native)| {
                        same_history([birth, &observed[1][other]], [&rotation, native]).is_ok()
                    });
                }
                (!candidates.is_empty()).require("random birth has no matching lifetime")?;
                bindings.push(candidates);
                rotation
            }
        };
        result[0]
            .insert(id, rotation)
            .is_none()
            .require("duplicate random birth binding")?;
    }
    for (id, rotation) in match_births(bindings)
        .context("random birth histories have no one-to-one lifetime matching")?
    {
        result[1]
            .insert(id, rotation)
            .is_none()
            .require("duplicate random birth binding")?;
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

fn validate_relative(tracks: &[Models; 2], result: &mut [Rotations; 2]) -> Result<()> {
    let [source, native] = tracks.each_ref().map(|run| run.trace);
    let templates: Vec<RelativeTemplate> = source.setup.list("effect_relative_rotations")?;
    for template in templates {
        let metadata = template.metadata.registered_effect(&source.setup)?;
        let bank = template.metadata.source_digest()?;
        digest(bank).require("invalid relative rotation bank")?;
        let (particle, slot) = super::content_evidence::static_model(&metadata, template.member)?;
        let ParticleGeometry::Size {
            value: scale,
            velocity,
            acceleration,
        } = &particle.state.geometry
        else {
            anyhow::bail!("relative rotation requires size geometry");
        };
        let scale = (*scale).map(f64::from);
        let program = metadata
            .programs
            .get(template.program as usize)
            .context("missing relative rotation program")?;
        let (member, birth) = super::content_evidence::single_birth(program)
            .context("relative rotation needs one initial spawn")?;
        (u64::from(member) == template.member
            && metadata
                .art
                .as_ref()
                .is_some_and(|art| art.models.contains_key(&slot))
            && particle.follow_origin
            && !particle.follow_orientation
            && scale.iter().all(|value| value.is_finite() && *value > 0.)
            && *velocity == [0.; 3]
            && *acceleration == [0.; 3]
            && *birth
                == ParticleBirth {
                    random_draws: 3,
                    angles: birth.angles,
                    ..Default::default()
                })
        .require("unsupported relative rotation recipe")?;
        for (axis, range) in birth.angles.iter().enumerate() {
            let range = range.context("missing birth rotation")?;
            let [min, max] = [range.min, range.max].map(f64::from);
            (min <= -179.9
                && max >= 179.9
                && min >= -360.
                && max <= 360.
                && range.draw == Some(axis as _))
            .require("birth does not independently randomize every rotation axis")?;
        }
        let slot = u64::from(slot);
        let owner = source.setup.uint("owner")?;
        let observed = select_families(tracks, &BTreeSet::from([(owner, bank, template.member)]))?;
        (!observed[0].is_empty() && observed[0].len() == observed[1].len())
            .require("relative model instance count differs")?;
        let mut used = BTreeSet::new();
        for (id, birth) in &observed[0] {
            let (native_id, native_birth) = observed[1]
                .iter()
                .filter(|(other, candidate)| {
                    !used.contains(*other)
                        && candidate.clock() == birth.clock()
                        && candidate.model()["attachment"] == birth.model()["attachment"]
                })
                .witness("relative model lacks a unique projectile binding")?;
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
            (result[0].insert(id.clone(), source_rotation).is_none()
                && result[1]
                    .insert(native_id.clone(), native_rotation)
                    .is_none())
            .require("relative rotation already normalized")?;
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
    (birth.model()["attachment"]["kind"] == "projectile"
        && program_started(trace, id, program, birth.clock()))
    .require("relative rotation is not bound to its projectile program")?;
    fixed_mesh(birth, slot)?;
    let mut rotation = Rotation {
        ordinal: id.3,
        relative: Some(rotation_basis(birth.model(), scale)?),
        ..Default::default()
    };
    for (offset, sample) in birth.samples.iter().enumerate() {
        let model = sample.row;
        rotation_basis(model, scale)?;
        (model["attachment"] == birth.model()["attachment"]
            && model["model"]["clip"].is_null()
            && model["model"]["frame"].is_null())
        .require("relative model binding changed")?;
        rotation.frames.insert(
            birth.first_frame + offset,
            Correction {
                age: offset as u64 + 1,
                spin: None,
                rise: None,
            },
        );
    }
    Ok(rotation)
}

fn rotation_basis(model: &Value, [x, y, z]: [f64; 3]) -> Result<DMat3> {
    let matrix = world(model)?.matrix3;
    let basis = DMat3::from_cols(matrix.x_axis / x, matrix.y_axis / y, matrix.z_axis / z);
    let gram = basis.transpose() * basis;
    for (dot, expected) in gram
        .to_cols_array()
        .into_iter()
        .zip(DMat3::IDENTITY.to_cols_array())
    {
        near(
            dot,
            expected,
            "relative model positive scale and orthogonality",
        )?;
    }
    near(basis.determinant(), 1_f64, "relative model handedness")?;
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
    (births[0].first_frame == births[1].first_frame
        && births[0].samples.len() == births[1].samples.len())
    .require("random model birth or retirement differs")?;
    for index in 0..births[0].samples.len() {
        let frame = births[0].first_frame + index;
        let mut models = births.map(|birth| birth.samples[index].row.clone());
        for side in 0..2 {
            apply(&mut models[side], rotations[side], frame)?;
        }
        equal(&models[0], &models[1], "random model lifetime")?;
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
        near(value, min, "fixed birth value")?;
    } else {
        (step > 0. && value.is_finite()).require("invalid discrete birth choice")?;
        let index = (value - min) / step;
        let nearest = index.round();
        (nearest >= 0.
            && min + nearest * step <= max + step * 0.01
            && (index - nearest).abs() <= 0.01)
            .require_with(|| format!("birth value {value} is outside authored discrete choices"))?;
    }
    Ok(())
}

fn choice_rotation(birth: &Birth<'_>, choice: &Choices, ordinal: u64) -> Result<Rotation> {
    let particle = birth.samples[0]
        .particle()
        .context("model birth lacks a unique particle identity")?;
    let particle_id = particle.uint("id")?;
    let angles = particle.vector("angles")?;
    let offset = particle.vector("offset")?;
    let delta = std::array::from_fn::<_, 3, _>(|axis| offset[axis] - choice.first_offset[axis]);
    let (sin, cos) = choice.heading.to_radians().sin_cos();
    let local = [
        cos * delta[0] - sin * delta[2],
        delta[1],
        sin * delta[0] + cos * delta[2],
    ];
    let mut rotation = Rotation {
        ordinal,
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
            near(
                angles[axis],
                base_angles[axis] + choice.first_step[axis],
                "deterministic birth angle",
            )?;
        }
        if axis == 1
            && let Some(range) = choice.vertical_velocity
        {
            admit(local[axis], range)?;
        } else if let Some(range) = choice.offsets[axis] {
            admit(local[axis], range)?;
            admitted_offset[axis] = local[axis];
        } else {
            near(local[axis], 0., "deterministic birth offset")?;
        }
    }
    rotation.offset = [
        cos * admitted_offset[0] + sin * admitted_offset[2],
        0.,
        cos * admitted_offset[2] - sin * admitted_offset[0],
    ];
    let slot = particle.uint("model_slot")?;
    admit(slot as f64, choice.model)?;
    choice
        .lifetime
        .is_none_or(|lifetime| birth.samples.len() == lifetime as usize)
        .require("random model lifetime differs")?;
    for (offset, sample) in birth.samples.iter().enumerate() {
        let index = birth.first_frame + offset;
        let model = sample.row;
        let particle = sample
            .frame
            .rows("particles")?
            .iter()
            .filter(|particle| particle["id"] == particle_id)
            .witness("random model identity changed during its lifetime")?;
        (particle["initialized"] == true
            && particle["model_slot"] == slot
            && particle_matches(particle, model)
            && model["model"]["clip"].is_null()
            && model["model"]["frame"].is_null()
            && (if choice.origin.is_some() {
                model["attachment"].is_null()
            } else {
                model["attachment"]["kind"] == "projectile"
            }))
        .require("random model binding changed")?;
        if let Some(binding) = &choice.static_binding {
            axes(
                particle.vector("angles")?,
                binding.angles,
                "authored static model angles",
            )?;
            positive_scale(model, binding.angles)?;
        }
        if choice.angular_velocity.is_some() || choice.vertical_velocity.is_some() {
            let age = particle.uint("age")?;
            let previous = rotation
                .frames
                .last_key_value()
                .map(|(_, sample)| sample.age);
            previous
                .map_or(age == 1, |prev| age == prev || age == prev + 1)
                .require("particle spin or motion age is discontinuous")?;
            let rise = choice.vertical_velocity.map(|_| local[1] * age as f64);
            if let Some(y) = rise {
                equal(
                    &particle["offset"][1],
                    &Value::from(choice.first_offset[1] + y),
                    "retained vertical birth velocity",
                )?;
            }
            let spin = if let Some(velocity) = choice.angular_velocity {
                let observed = particle.vector("angles")?;
                if choice.origin.is_some() {
                    let expected = std::array::from_fn::<_, 3, _>(|axis| {
                        angles[axis] + velocity[axis] * (age - 1) as f64
                    });
                    axes(observed, expected, "authored model spin")?;
                }
                // A projectile rebound may change angular velocity. Compare
                // the observed angle at each age, including contact responses.
                Some(observed)
            } else {
                None
            };
            rotation
                .frames
                .insert(index, Correction { age, spin, rise });
        }
        if choice.angular_velocity.is_some() || rotation.scaled_pitch {
            positive_scale(model, particle.vector("angles")?)?;
        }
        if let Some(origin) = choice.origin {
            axes(particle.vector("origin")?, origin, "retained model origin")?;
        }
    }
    Ok(rotation)
}

impl Birth<'_> {
    fn model(&self) -> &Value {
        self.samples[0].row
    }

    fn clock(&self) -> u64 {
        self.samples[0].clock.0
    }
}

type Family<'a> = (u64, &'a str, u64);
fn family(key: &Key) -> Family<'_> {
    (key.0, &key.1, key.2)
}

impl Models<'_> {
    /// Actor-attached effects are numbered within their recipient, independent
    /// of interleaving between actors. Never reassign an identity after birth.
    fn attached(&self) -> Result<BTreeMap<Key, u64>> {
        let mut ordinals = BTreeMap::new();
        let mut result = BTreeMap::new();
        for (key, birth) in &self.observed {
            let Some(first) = birth.samples.iter().position(|sample| {
                matches!(
                    sample.row["attachment"]["kind"].as_str(),
                    Some("actor" | "center")
                )
            }) else {
                continue;
            };
            let samples = &birth.samples[first..];
            let attachment = &samples[0].row["attachment"];
            samples
                .iter()
                .enumerate()
                .all(|(i, s)| s.index == samples[0].index + i && &s.row["attachment"] == attachment)
                .require("attached effect identity changed, duplicated or reappeared")?;
            let ordinal = ordinals
                .entry((family(key), attachment.to_string()))
                .or_insert(0);
            *ordinal += 1;
            result.insert(key.clone(), *ordinal);
        }
        Ok(result)
    }
}

fn select_families<'a>(
    tracks: &'a [Models; 2],
    families: &BTreeSet<Family>,
) -> Result<[BTreeMap<Key, &'a Birth<'a>>; 2]> {
    let mut groups = [BTreeMap::new(), BTreeMap::new()];
    for (run, group) in tracks.iter().zip(&mut groups) {
        for (key, birth) in &run.observed {
            if families.contains(&family(key)) {
                birth
                    .samples
                    .iter()
                    .enumerate()
                    .all(|(i, s)| s.index == birth.first_frame + i)
                    .require("random model identity duplicated or reappeared after retirement")?;
                group.insert(key.clone(), birth);
            }
        }
    }
    Ok(groups)
}

fn fixed_mesh(birth: &Birth<'_>, slot: u64) -> Result<()> {
    let mut particle_id = None;
    for (offset, sample) in birth.samples.iter().enumerate() {
        let particle = sample
            .particle()
            .context("fixed model lacks a unique particle")?;
        let observed_id = particle.uint("id")?;
        (particle_id.is_none_or(|id| id == observed_id)
            && particle["initialized"] == true
            && particle["age"] == offset + 1
            && particle["model_slot"] == slot)
            .require("fixed model identity, age or authored slot differs")?;
        particle_id = Some(observed_id);
    }
    Ok(())
}

fn yaw_rotation(model: &Value, yaw: &Yaw, ordinal: u64) -> Result<Rotation> {
    model
        .get("attachment")
        .is_some_and(Value::is_null)
        .require("random-yaw model is not detached")?;
    let initial_world = world(model)?;
    let right = initial_world.matrix3.x_axis;
    let observed = (-right.z).atan2(right.x).to_degrees();
    let initial = (observed - yaw.first_step + 180.).rem_euclid(360.) - 180.;
    (initial.abs() <= 179.901 && (initial * 10. - (initial * 10.).round()).abs() <= 0.01)
        .require_with(|| {
            format!("initial model yaw {initial} is outside the authored tenth-degree choices")
        })?;
    let rotation = Rotation {
        initial: [0., initial, 0.],
        ordinal,
        ..Rotation::default()
    };
    let mut model = model.clone();
    apply(&mut model, &rotation, 0)?;
    let canonical = world(&model)?;
    let [sx, sy, sz] = column_scales(initial_world.matrix3);
    [sx, sy, sz]
        .into_iter()
        .all(|scale| scale > 0.)
        .require("random-yaw model has nonpositive scale")?;
    let (sine, cosine) = yaw.first_step.to_radians().sin_cos();
    let basis = DMat3::from_cols(
        DVec3::new(cosine * sx, 0., -sine * sx),
        DVec3::new(-sine * sy, 0., -cosine * sy),
        DVec3::new(0., sz, 0.),
    );
    let expected = DAffine3::from_mat3_translation(basis, initial_world.translation);
    equal(
        &serde_json::to_value(row_major(expected))?,
        &serde_json::to_value(row_major(canonical))?,
        "random-yaw birth pitch, roll or scale",
    )?;
    Ok(rotation)
}

/// Remove only the admitted constant draw, and retain the birth-time identity
/// mapping for the full lifetime. Translation and later angular motion stay strict.
impl Validated {
    /// All world-space corrections use the observed identity. Change ordinals
    /// last so a normalized rotation cannot accidentally address another model.
    pub fn project(&self, side: usize, frame: usize, model: &mut Value) -> Result<()> {
        let id = key(model)?;
        if let Some(rotation) = self.rotations[side].get(&id) {
            apply(model, rotation, frame)?;
        }
        super::ballistic_particles::canonicalize(model, &self.debris[side], frame)?;
        if let Some(&ordinal) = self.attached[side].get(&id) {
            model["ordinal"] = ordinal.into();
        }
        Ok(())
    }
}

fn apply(model: &mut Value, rotation: &Rotation, frame: usize) -> Result<()> {
    let mut world = world(model)?;
    let basis = &mut world.matrix3;
    let mut spin = None;
    if !rotation.frames.is_empty() {
        let sample = rotation
            .frames
            .get(&frame)
            .context("missing model motion age")?;
        if let Some(relative) = rotation.relative {
            *basis = relative.transpose() * *basis;
        }
        if rotation.relative.is_some() || sample.spin.is_some() {
            model["rotation_age"] = sample.age.into();
        }
        if let Some(rise) = sample.rise {
            world.translation.y -= rise;
            model["motion_age"] = sample.age.into();
        }
        spin = sample.spin;
    }
    if let Some(observed) = spin {
        let angles = std::array::from_fn(|axis| observed[axis] - rotation.initial[axis]);
        // Multi-axis Euler increments do not commute with the birth rotation.
        // Rebuild each independently verified basis, retaining column scales.
        let scale = DVec3::from_array(column_scales(*basis));
        *basis = angle_basis(angles) * DMat3::from_diagonal(scale);
    } else {
        // Remove constant birth roll and yaw on the left. Pitch acts on
        // the right, between Y/Z basis vectors of independently checked scale.
        let [pitch, yaw, roll] = rotation.initial.map(f64::to_radians);
        let [sy, sz] = if rotation.scaled_pitch {
            [basis.y_axis.length(), basis.z_axis.length()]
        } else {
            [1.; 2]
        };
        *basis = DMat3::from_rotation_z(-roll) * *basis;
        *basis = DMat3::from_rotation_y(-yaw) * *basis;
        let (sine, cosine) = pitch.sin_cos();
        let (y, z) = (basis.y_axis / sy, basis.z_axis / sz);
        basis.y_axis = (cosine * y - sine * z) * sy;
        basis.z_axis = (sine * y + cosine * z) * sz;
    }
    world.translation -= DVec3::from_array(rotation.offset);
    model["model"]["world"] = serde_json::to_value(row_major(world))?;
    model["ordinal"] = rotation.ordinal.into();
    Ok(())
}

fn positive_scale(model: &Value, angles: [f64; 3]) -> Result<()> {
    let basis = angle_basis(angles);
    let matrix = world(model)?.matrix3;
    for column in 0..3 {
        let axis = basis.col(column);
        let actual = matrix.col(column);
        let scale = actual.dot(axis);
        (scale.is_finite() && scale > 0.).require("ambiguous random-pitch scale")?;
        for row in 0..3 {
            near(
                actual[row],
                scale * axis[row],
                "random-pitch matrix differs from retained angles",
            )?;
        }
    }
    Ok(())
}

fn world(model: &Value) -> Result<DAffine3> {
    let world = model_world(model)?;
    world.is_finite().require("invalid model world")?;
    Ok(world)
}

fn digest(value: &str) -> bool {
    value.len() == 64 && value.bytes().all(|byte| byte.is_ascii_hexdigit())
}

#[cfg(test)]
mod fixed_yaw_tests {
    use super::*;
    use serde_json::json;

    fn trace(initial: f64) -> Trace {
        let bank = "a".repeat(64);
        let frames = (0..3)
            .map(|frame| {
                let basis = angle_basis([-90., initial + 0.25 * (frame + 1) as f64, 0.]);
                let scale = DMat3::from_diagonal(DVec3::new(1.1, 1.1, 1.));
                let world = row_major(DAffine3::from_mat3_translation(basis * scale, DVec3::ZERO));
                let model = json!({"owner":0,"bank":bank,"member":2,"ordinal":1,
                "attachment":null,"model":{"clip":null,"frame":null,"world":world}});
                let particle = json!({"id":1,"owner":0,"bank":bank,"member":2,
                "initialized":true,"age":frame+1,"model":model["model"],"model_slot":2});
                json!({"combat_tick":frame,"presentation_tick":frame,"effect_models":if frame<2 {vec![model]} else {vec![]},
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
            ..Trace::default()
        }
    }

    #[test]
    fn fixed_yaw_models_require_authored_slot_and_stable_particle_identity() {
        let check = validate;
        replay! {
            check, trace(35.), trace(-80.);
            native {
                native.frames[1]["particles"][0]["model_slot"] = json!(3),
                native.frames[1]["particles"][0]["id"] = json!(2),
                native.frames[1]["particles"][0]["age"] = json!(3),
                native.frames[0]["particles"][0].as_object_mut().unwrap().remove("model_slot"),
            }
            source {
                source.frames[0]["particles"][0]["model_slot"] = json!(3),
                source.frames[0]["particles"][0].as_object_mut().unwrap().remove("model_slot"),
                source.setup["effect_random_yaw"][0]["template"]["modifier_words"][6] = json!(3),
            }
        }
    }
}

#[cfg(test)]
mod relative_tests {
    use super::*;
    use serde_json::json;

    fn model(angles: [f64; 3], x: f64) -> Value {
        let basis = angle_basis(angles);
        let world = row_major(DAffine3::from_mat3_translation(
            basis,
            DVec3::new(x, 0., 0.),
        ));
        json!({"owner":0,"bank":"test","member":90,"ordinal":1,
            "attachment":{"kind":"projectile","projectile":1},
            "model":{"clip":null,"frame":null,"world":world}})
    }

    #[test]
    fn relative_birth_rotation_keeps_contact_spin_changes_and_placement() {
        let births = [model([25., 60., -30.], 4.), model([-10., 15., 80.], 4.)];
        let rotations = births.each_ref().map(|birth| Rotation {
            ordinal: 1,
            relative: Some(rotation_basis(birth, [1.; 3]).unwrap()),
            frames: (0..2)
                .map(|i| {
                    (
                        i,
                        Correction {
                            age: i as u64 + 1,
                            spin: None,
                            rise: None,
                        },
                    )
                })
                .collect(),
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
            super::equal(&frames[0], &frames[1], "relative rotation").unwrap();
            frames[1]["model"]["world"][3] = json!(11.);
            assert!(super::equal(&frames[0], &frames[1], "relative placement").is_err());
        }
        let mut wrong = model([-4., 15., 80.], 10.); // Wrong +6 spin instead of +5.
        let mut expected = model([30., 60., -30.], 10.);
        apply(&mut wrong, &rotations[1], 1).unwrap();
        apply(&mut expected, &rotations[0], 1).unwrap();
        assert!(super::equal(&expected, &wrong, "relative spin").is_err());
    }

    #[test]
    fn observed_projectile_spin_keeps_contact_reversal_and_rejects_wrong_motion() {
        let initial = [[40., 20., 0.], [-70., -30., 0.]];
        let changes = [[2., 3., 0.], [4., 6., 0.], [-2., 9., 0.]];
        let mut rotations = initial.map(|initial| Rotation {
            initial,
            ordinal: 1,
            scaled_pitch: true,
            frames: changes
                .iter()
                .enumerate()
                .map(|(i, change)| {
                    let angles = std::array::from_fn(|axis| initial[axis] + change[axis]);
                    (
                        i,
                        Correction {
                            age: i as u64 + 1,
                            spin: Some(angles),
                            rise: None,
                        },
                    )
                })
                .collect(),
            ..Rotation::default()
        });
        for frame in 0..changes.len() {
            let mut models = std::array::from_fn::<_, 2, _>(|side| {
                let angles = rotations[side].frames[&frame].spin.unwrap();
                let model = model(angles, frame as f64);
                positive_scale(&model, angles).unwrap();
                model
            });
            for side in 0..2 {
                apply(&mut models[side], &rotations[side], frame).unwrap();
            }
            super::equal(&models[0], &models[1], "projectile spin").unwrap();
        }
        let expected_angles = rotations[0].frames[&2].spin.unwrap();
        let wrong = rotations[1]
            .frames
            .get_mut(&2)
            .unwrap()
            .spin
            .as_mut()
            .unwrap();
        wrong[0] += 8.; // Continuing +2 instead of reversing to -6 at contact.
        let mut models = [model(expected_angles, 2.), model(*wrong, 2.)];
        for side in 0..2 {
            apply(&mut models[side], &rotations[side], 2).unwrap();
        }
        assert!(super::equal(&models[0], &models[1], "contact spin").is_err());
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
