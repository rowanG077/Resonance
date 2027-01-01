//! Replay independently attributed cosmetic draws through ordinary effect emission.
use super::Event;
use super::{
    Observation, Witness,
    random_inputs::{Interval, Pin},
};
use crate::battle::prelude::*;
use anyhow::{Context as ContextExt, Result};
use resonance_battle::{ActorId, EffectAppearance, Effects, FixtureEffectBirth};
use resonance_content::battle_effect::declaration::Declaration;
use serde::Deserialize;

#[derive(Clone, Copy, PartialEq, Deserialize)]
#[serde(rename_all = "snake_case")]
enum DrawKind {
    SignedRemainder,
    UnsignedRemainder,
    PolarRadius,
    PolarAngle,
}
#[derive(Deserialize)]
struct Draw {
    draw: u32,
    interval_index: usize,
    operation_word_offset: usize,
    kind: DrawKind,
}
#[derive(Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case", deny_unknown_fields)]
enum BirthAttachment {
    Projectile { projectile: u64 },
}
#[derive(Deserialize)]
struct Birth {
    clock: u32,
    program_clock: u32,
    event_age: u32,
    owner: usize,
    program: u16,
    spawn: usize,
    particle: u8,
    model_ordinal: Option<usize>,
    heading: Option<f32>,
    first_draw: usize,
    modifier_offset: usize,
    birth_clock: u32,
    source_particle: u64,
    attachment: Option<BirthAttachment>,
    modifier_words: Vec<u16>,
    draws: Vec<Draw>,
}
#[derive(Deserialize)]
struct TimedInterval {
    clock: u32,
    #[serde(flatten)]
    interval: Interval,
}
#[derive(Deserialize)]
struct Proof {
    format: String,
    case: String,
    metadata: super::content_evidence::Evidence,
    archive: Pin,
    bank_offset: usize,
    bank_length: usize,
    source_capture: Pin,
    intervals: Vec<TimedInterval>,
    births: Vec<Birth>,
}

#[derive(Default)]
pub(super) struct Inputs {
    pending: BTreeMap<u32, Vec<FixtureEffectBirth>>,
}

impl Inputs {
    pub(super) fn admit(
        source: &super::Trace,
        banks: &BTreeMap<resonance_battle::ResourceId, String>,
        effects: &mut Effects,
    ) -> Result<Self> {
        let Some(pin) = source.setup.get("effect_birth_inputs") else {
            return Ok(Self::default());
        };
        let proof: Proof = Pin::load(pin)?;
        (proof.format == "source-effect-birth-inputs-v1"
            && proof.case == source.case
            && source.setup["capture"]["sha256"] == proof.source_capture.sha256)
            .require("unqualified effect birth inputs")?;
        proof.source_capture.read_bytes()?;
        let metadata = proof.metadata.registered_effect(&source.setup)?;
        let bank_digest = proof.metadata.source_digest()?;
        let archive = proof.archive.read_bytes()?;
        let end = proof
            .bank_offset
            .checked_add(proof.bank_length)
            .context("effect bank range overflows")?;
        let raw = archive
            .get(proof.bank_offset..end)
            .context("effect bank range differs")?;
        (raw == proof.metadata.source()?)
            .require("effect bank differs from independent original evidence")?;
        let (&resource, _) = banks
            .iter()
            .filter(|(_, hash)| hash.as_str() == bank_digest)
            .witness("recorded effect bank is not unique")?;
        for interval in &proof.intervals {
            source.draw_interval(interval.clock, &interval.interval)?;
        }
        let mut headings = BTreeMap::<_, BTreeSet<_>>::new();
        for birth in &proof.births {
            if let Some(heading) = birth.heading {
                heading
                    .is_finite()
                    .require("invalid effect heading input")?;
                headings
                    .entry((birth.owner, birth.program, birth.program_clock))
                    .or_default()
                    .insert(heading.to_bits());
            }
        }
        let mut result = Self::default();
        let mut scopes = Vec::new();
        let schedules: Vec<_> = metadata
            .programs
            .iter()
            .map(|program| {
                let mut first = 0;
                super::content_evidence::spawns(program)
                    .map(|(at, particle, birth)| {
                        let entry = (at, particle, birth, first);
                        first += birth.random_draws as usize;
                        entry
                    })
                    .collect::<Vec<_>>()
            })
            .collect();
        for input in proof.births {
            let interval = proof
                .intervals
                .iter()
                .find(|interval| interval.clock == input.clock)
                .context("effect draw has no observed interval")?;
            (source
                .program_starts(input.owner as u64, bank_digest, u64::from(input.program))
                .filter(|e| e["presentation_clock"] == input.program_clock)
                .count()
                == input.heading.map_or(1, |_| {
                    headings[&(input.owner, input.program, input.program_clock)].len()
                }))
            .require("effect input source program multiplicity differs")?;
            let emissions = schedules
                .get(usize::from(input.program))
                .context("missing effect program")?;
            let &(age, particle, birth, first) = emissions
                .get(input.spawn)
                .context("missing effect emission")?;
            (age == input.event_age
                && input.program_clock <= input.clock
                && particle == input.particle
                && input.draws.len() == birth.random_draws as usize)
                .require("effect input emission differs")?;
            (input.first_draw == first).require("effect shared draw slot differs")?;
            let frame = &source.frames[source.presentation_frame(input.birth_clock)?];
            let particle = select!(frame.rows("particles")?, id = input.source_particle)
                .only()
                .filter(|particle| {
                    observes!(
                        particle,
                        owner = input.owner,
                        bank = bank_digest,
                        member = input.particle,
                        initialized = true,
                        age = 1
                    )
                })
                .context("effect allocation identity is not observed at birth")?;
            let model = if let Some(ordinal) = input.model_ordinal {
                let observed = frame
                    .rows("effect_models")?
                    .iter()
                    .filter(|model| {
                        model["ordinal"] == ordinal
                            && super::observation::particle_matches(particle, model)
                    })
                    .witness("effect model birth is not unique")?;
                Some(observed)
            } else {
                (matches!(
                    metadata.actors.get(usize::from(input.particle)),
                    Some(Declaration::Particle { .. })
                ) && particle["model"].is_null()
                    && particle["owner_bone"].is_null())
                .require("effect sprite birth differs from its authored declaration")?;
                None
            };
            let attachment = match input.attachment {
                None => serde_json::Value::Null,
                Some(BirthAttachment::Projectile { projectile }) => {
                    select!(frame.rows("projectiles")?, id = projectile)
                        .only()
                        .filter(|shot| {
                            projectile != 0
                                && input.event_age == 0
                                && input.program_clock == input.birth_clock
                                && input.clock == input.birth_clock
                                && observes!(shot, owner = input.owner, age = 1)
                                && select!(
                                    source.events,
                                    kind = Event::ProjectileStarted,
                                    projectile,
                                    owner = input.owner,
                                    target = shot["target"],
                                    presentation_clock = input.birth_clock
                                )
                                .only()
                                .is_some()
                        })
                        .context("effect attachment lacks a unique owned projectile birth")?;
                    serde_json::json!({"kind": "projectile", "projectile": projectile})
                }
            };
            model
                .map_or_else(
                    || attachment.is_null(),
                    |model| model["attachment"] == attachment,
                )
                .require("effect birth attachment differs")?;
            let bytes: Vec<_> = input
                .modifier_words
                .iter()
                .flat_map(|word| word.to_be_bytes())
                .collect();
            (raw.get(input.modifier_offset..input.modifier_offset + bytes.len())
                == Some(bytes.as_slice()))
            .require("effect modifier bytes differ")?;
            let mut samples = Vec::new();
            for draw in &input.draws {
                (draw.draw as usize == input.first_draw + samples.len())
                    .require("effect shared draw order differs")?;
                let value = *interval
                    .interval
                    .values
                    .get(draw.interval_index)
                    .context("missing observed effect draw")?;
                let words = input
                    .modifier_words
                    .get(draw.operation_word_offset..)
                    .context("missing effect random operation")?;
                // Each observed draw belongs to exactly one distribution. Inspect
                // every reference, including those carried into subsequent births.
                let slot = |first: usize| Some(i64::from(draw.draw) - first as i64);
                let mut ranges = emissions
                    .iter()
                    .flat_map(|&(_, _, birth, first)| {
                        birth.ranges().filter(move |r| r.draw == slot(first))
                    })
                    .peekable();
                let mut spreads = emissions
                    .iter()
                    .flat_map(|&(_, _, birth, first)| {
                        [(0x34, birth.offset_spread), (0x40, birth.velocity_spread)]
                            .into_iter()
                            .filter_map(move |(target, spread)| {
                                Some((target, spread?, slot(first)))
                            })
                    })
                    .filter(|(_, s, slot)| s.radius_draw == *slot || s.angle_draw == *slot)
                    .peekable();
                use DrawKind::*;
                let (index, count, offset) = match draw.kind {
                    SignedRemainder | UnsignedRemainder => {
                        let signed = draw.kind == SignedRemainder;
                        (words.len() >= 4
                            && words[0] == if signed { 11 } else { 2 }
                            && words[3] == 0)
                            .require("effect remainder operation differs")?;
                        let divisor = i32::from(words[2] as i16);
                        (divisor > 0).require("invalid effect divisor")?;
                        let (index, count) = if signed {
                            (
                                i32::from(value as i16) % divisor + divisor - 1,
                                2 * divisor - 1,
                            )
                        } else {
                            (i32::from(value) % divisor, divisor)
                        };
                        if ranges.peek().is_none() {
                            if signed {
                                (0x7ff8..=0x7ffb)
                                    .contains(&words[1])
                                    .require("unused effect draw is not a carried scratch value")?;
                            } else {
                                (words.get(4..8) == Some(&[3, 0xd4, words[1], 0]))
                                    .require("unused effect integer has no packed addition")?;
                                let table =
                                    raw.get(8..10).context("missing effect declarations")?;
                                let member = usize::from(input.particle);
                                let at = usize::from(u16::from_be_bytes(table.try_into()?))
                                    + proof.metadata.source_template(member)? * 352;
                                let declaration = raw
                                    .get(at..at + 352)
                                    .context("missing effect declaration")?;
                                let flags = u32::from_be_bytes(declaration[20..24].try_into()?);
                                (flags & 0x24 == 0 && i32::from(declaration[213]) + divisor - 1 <= 255 && birth.animation.is_none() && matches!(metadata.actors.get(member), Some(Declaration::ModelParticle { binding, .. })
                                            if binding.animation.is_none() && !binding.program_animation)).require("unused packed effect field can change an active model")?;
                            }
                        }
                        (spreads.peek().is_none()
                            && ranges.all(|range| {
                                range.step > 0. && range.choice_count() == count as f32
                            }))
                        .require("effect discrete distribution differs")?;
                        (index, count, 0.5)
                    }
                    PolarRadius | PolarAngle => {
                        (words.len() >= 12 && words[0] == 9)
                            .require("effect polar operation differs")?;
                        let radius = draw.kind == PolarRadius;
                        let divisor = i32::from(words[if radius { 10 } else { 11 }] as i16);
                        (divisor > 0).require("invalid effect polar divisor")?;
                        let scalar = |at: usize| {
                            f32::from_bits(u32::from(words[at]) << 16 | u32::from(words[at + 1]))
                        };
                        (ranges.peek().is_none()
                            && spreads.peek().is_some()
                            && spreads.all(|(target, spread, slot)| {
                                let (id, extent) = if radius {
                                    (spread.radius_draw, spread.radius_jitter)
                                } else {
                                    (spread.angle_draw, spread.angle_jitter)
                                };
                                target == words[1]
                                    && id == slot
                                    && extent == divisor as f32 * 0.1
                                    && spread.angles == [scalar(2), scalar(4), scalar(6)]
                                    && spread.radius == scalar(8)
                            }))
                        .require("effect polar distribution differs")?;
                        (i32::from(value as i16) % divisor + divisor, 2 * divisor, 0.)
                    }
                };
                samples.push((index as f32 + offset) / count as f32);
            }
            let appearance = EffectAppearance {
                resource,
                member: input.program,
            };
            let owner = ActorId::from_index(input.owner)?;
            if !scopes.contains(&(owner, appearance, input.particle)) {
                scopes.push((owner, appearance, input.particle));
            }
            result
                .pending
                .entry(input.clock)
                .or_default()
                .push(FixtureEffectBirth {
                    owner,
                    appearance,
                    spawn: input.spawn,
                    particle: input.particle,
                    first_draw: input.first_draw,
                    birth: birth.clone(),
                    samples,
                    model_ordinal: input.model_ordinal,
                    heading: input.heading,
                });
        }
        effects.observe_fixture_births(&scopes)?;
        Ok(result)
    }

    pub(super) fn prepare(&mut self, clock: Option<u32>, effects: &mut Effects) -> Result<()> {
        let inputs = clock
            .and_then(|clock| self.pending.remove(&clock))
            .unwrap_or_default();
        effects.fixture_birth_inputs(inputs)
    }

    pub(super) fn finish(&self, effects: &Effects) -> Result<()> {
        effects.finish_fixture_birth_inputs()?;
        self.pending
            .is_empty()
            .require("effect input clocks were not reached")
    }
}
