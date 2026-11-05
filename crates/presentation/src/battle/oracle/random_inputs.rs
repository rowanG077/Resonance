use super::{Observation, Trace, Witness};
use anyhow::{Context as ContextExt, Result, ensure};
use resonance_battle::{
    ActorId, HammerRing, ProjectileScatter,
    random_inputs::{
        Ailment, Contact, Critical, CriticalRole, HammerRingLaunch, Key, Positioning,
        RecordedInputs, Scatter, Seal, Stun, TargetChoice, Velocity,
    },
};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use sha2::{Digest, Sha256};

#[derive(Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Pin {
    path: String,
    pub(super) sha256: String,
}

impl Pin {
    pub(super) fn read_bytes(&self) -> Result<Vec<u8>> {
        for path in std::path::Path::new(&self.path)
            .ancestors()
            .filter(|path| !path.as_os_str().is_empty())
        {
            ensure!(
                !std::fs::symlink_metadata(path)?.file_type().is_symlink(),
                "symbolic links are unsupported in evidence: {}",
                path.display()
            );
        }
        let bytes = std::fs::read(&self.path).with_context(|| self.path.clone())?;
        ensure!(
            Sha256::digest(&bytes)
                .iter()
                .map(|byte| format!("{byte:02x}"))
                .collect::<String>()
                == self.sha256,
            "input evidence changed: {}",
            self.path
        );
        Ok(bytes)
    }

    fn read(&self) -> Result<Value> {
        Ok(serde_json::from_slice(&self.read_bytes()?)?)
    }
}

/// Check every source draw before trusting the recorded endpoint.
pub(super) fn verified_state(mut state: u32, draws: &[u16]) -> Option<u32> {
    for &value in draws {
        state = state.wrapping_mul(0x41c64e6d).wrapping_add(0x12d687);
        if (state >> 16) as u16 != value {
            return None;
        }
    }
    Some(state)
}

impl Trace {
    pub(super) fn presentation_frame(&self, clock: u32) -> Result<usize> {
        let start = self
            .frames
            .first()
            .context("missing admission frame")?
            .uint("presentation_tick")?;
        let tick = start
            .checked_add(u64::from(clock))
            .context("presentation clock overflow")?;
        self.frames
            .iter()
            .position(|f| f["presentation_tick"] == tick)
            .with_context(|| format!("source presentation clock {clock} is absent"))
    }

    pub(super) fn draw_interval(
        &self,
        clock: u32,
        before: u32,
        after: u32,
        draws: &[u16],
    ) -> Result<(&Value, &Value)> {
        let index = self.presentation_frame(clock)?;
        ensure!(index > 0, "RNG interval lacks a preceding frame");
        let (start, end) = (&self.frames[index - 1], &self.frames[index]);
        ensure!(
            start["source_random_state"] == before && end["source_random_state"] == after,
            "RNG endpoints not witnessed at clock {clock}"
        );
        ensure!(
            verified_state(before, draws) == Some(after),
            "incomplete RNG interval at clock {clock}"
        );
        Ok((start, end))
    }
}

fn signed_draws(row: &Value, ranges: [u16; 3]) -> Result<[u16; 3]> {
    let values: [u16; 3] = row.read("values")?;
    let remainders =
        std::array::from_fn::<_, 3, _>(|i| i32::from(values[i] as i16) % i32::from(ranges[i]));
    ensure!(
        serde_json::to_value(remainders)? == row["signed_remainders"],
        "launch signed remainders differ"
    );
    Ok(values)
}

#[derive(Deserialize)]
#[serde(remote = "ProjectileScatter", deny_unknown_fields)]
struct Distribution {
    position_range: u16,
    position_step: f32,
    lateral_range: u16,
    lateral_step: f32,
}

fn input_key(row: &Value) -> Result<Key> {
    let projectile: Option<u64> = row.optional("projectile")?.flatten();
    let source: Option<String> = row.optional("contact_source")?.flatten();
    let contact = match (projectile, source.as_deref()) {
        (Some(id), None) if id != 0 => Contact::Projectile(id),
        (None, Some("attached")) => Contact::Attached,
        _ => anyhow::bail!("random input contact identity is not witnessed"),
    };
    Ok(Key {
        clock: row.read("clock")?,
        owner: ActorId::from_index(row.read("owner")?)?,
        target: ActorId::from_index(row.read("target")?)?,
        action: row.read("action")?,
        contact,
    })
}

pub(super) type Inputs = RecordedInputs;

pub(super) fn admit(source: &Trace) -> Result<Option<Inputs>> {
    let Some(fixture) = source.setup.get("random_inputs") else {
        return Ok(None);
    };
    let fixture = Pin::deserialize(fixture)?;
    let proof = fixture.read()?;
    ensure!(
        observes!(
            proof,
            format = "source-observed-random-input-proof-v1",
            case = source.case,
            status = "source_role_attribution_complete"
        ),
        "unqualified random input evidence"
    );
    qualify(source, &proof).map(Some)
}

pub(super) fn qualify(source: &Trace, proof: &Value) -> Result<Inputs> {
    let types = &proof["input_types"];
    ensure!(
        types["stun_return"] == "unsigned_u16_modulo_100",
        "random input return type is not witnessed"
    );
    // An absent role means there was no recorded stream. An empty recorded
    // stream still needs the return type used by the source routine.
    let stream = |field: &str, role: &str, expected: &str| -> Result<_> {
        if proof.get(field).is_none() {
            return Ok(None);
        }
        ensure!(
            types[role] == expected,
            "unwitnessed random input distribution {role}"
        );
        proof.rows(field).map(Some)
    };
    let launches = proof.rows("launches")?;
    let contacts = proof.rows("contacts")?;
    let witnessed = |row: &Value, kind, clock: &str| {
        source
            .events_of(kind)
            .filter(|event| {
                event["presentation_clock"] == row[clock]
                    && event.agrees(row, &["owner", "target", "action", "projectile"])
            })
            .only()
            .is_some()
    };
    let launch = |row: &Value| -> Result<Key> {
        ensure!(
            witnessed(row, "projectile_started", "clock"),
            "no unique source projectile launch"
        );
        input_key(row)
    };
    let hit = |row: &Value| -> Result<Key> {
        ensure!(witnessed(row, "hit", "clock"), "no unique source contact");
        input_key(row)
    };
    let mut inputs = Inputs::default();
    if let Some(rows) = stream(
        "target_choices",
        "target_return",
        "unsigned_u16_modulo_roster",
    )? {
        let mut choices = Vec::new();
        let mut previous_release = None;
        let mut remaining = Vec::new();
        let mut roster = Vec::new();
        for row in rows {
            let key = launch(row)?;
            let observed_roster: Vec<usize> = row.read("roster")?;
            let release = (key.clock, key.owner, key.action);
            if previous_release != Some(release) {
                let actors = source.setup.rows("actors")?;
                let owner = actors
                    .get(key.owner.index())
                    .context("missing target-choice owner")?;
                roster = actors
                    .iter()
                    .enumerate()
                    .filter(|(_, actor)| {
                        actor["side"] != owner["side"]
                            && actor["hp"].as_u64().is_some_and(|hp| hp > 0)
                    })
                    .map(|(index, _)| index)
                    .collect();
                remaining = roster.clone();
                previous_release = Some(release);
            }
            let candidates: Vec<usize> = row.read("candidates")?;
            let values: Vec<u16> = row.read("values")?;
            ensure!(
                !roster.is_empty()
                    && observed_roster == roster
                    && candidates == remaining
                    && !values.is_empty(),
                "target choice roster or draw sequence differs"
            );
            for (index, value) in values.iter().enumerate() {
                let target = roster[usize::from(*value) % roster.len()];
                ensure!(
                    if index + 1 == values.len() {
                        target == key.target.index() && remaining.contains(&target)
                    } else {
                        !remaining.contains(&target)
                    },
                    "target choice accepted or rejected draw differs"
                );
            }
            let index = remaining
                .iter()
                .position(|target| *target == key.target.index())
                .unwrap();
            remaining.swap_remove(index);
            choices.push(TargetChoice {
                key,
                candidates: candidates
                    .into_iter()
                    .map(ActorId::from_index)
                    .collect::<Result<_>>()?,
            });
        }
        inputs.targets = Some(choices);
    }
    if let Some(rows) = stream(
        "positioning",
        "positioning_return",
        "unsigned_u16_modulo_neighborhood",
    )? {
        let mut recorded = Vec::new();
        source
            .frames
            .first()
            .context("missing positioning frames")?
            .uint("presentation_tick")?;
        for row in rows {
            let clock: u32 = row.read("clock")?;
            let owner: usize = row.read("owner")?;
            let target: usize = row.read("target")?;
            let action: u64 = row.read("action")?;
            let interval = &row["source_interval"];
            let all: Vec<u16> = interval.read("values")?;
            let (before, after) = source.draw_interval(
                clock,
                interval.read("before")?,
                interval.read("after")?,
                &all,
            )?;
            ensure!(
                row["strategy"] == 1
                    && source.events.iter().any(|event| observes!(
                        event,
                        kind = "recovery_started",
                        owner,
                        action
                    ) && event["presentation_clock"]
                        .as_u64()
                        .is_some_and(|at| at < u64::from(clock))),
                "positioning input lacks an observed recovery interval"
            );
            let model = |frame: &Value| {
                frame["models"]
                    .as_array()
                    .and_then(|models| select!(models, actor = owner).next())
                    .cloned()
            };
            let previous = model(before).context("missing prior return pose")?;
            let current = model(after).context("missing return pose")?;
            ensure!(
                previous["clip"] != current["clip"]
                    && observes!(current, clip = row["motion"], frame = 0.),
                "positioning input lacks an observed return pose entry"
            );
            let count: usize = row.read("draw_count")?;
            let values: Vec<u16> = row.read("values")?;
            ensure!(
                count > 0
                    && count.is_multiple_of(2)
                    && values.len() == count
                    && all.get(..count) == Some(values.as_slice()),
                "positioning inputs differ from their attributed source prefix"
            );
            recorded.push(Positioning {
                clock,
                owner: ActorId::from_index(owner)?,
                target: ActorId::from_index(target)?,
                action,
                values,
            });
        }
        inputs.positioning = Some(recorded);
    }
    for row in launches {
        let distribution = Distribution::deserialize(types.required("scatter")?)?;
        ensure!(
            distribution.position_range != 0
                && distribution.lateral_range != 0
                && distribution.position_step.is_finite()
                && distribution.lateral_step.is_finite()
                && types["scatter_return"] == "signed_i16_remainder",
            "invalid random input distribution"
        );
        ensure!(
            row["matching_source_triples"] == 1,
            "ambiguous scatter triple"
        );
        let p = distribution.position_range;
        let values = signed_draws(row, [p, p, distribution.lateral_range])?;
        let key = launch(row)?;
        ensure!(
            matches!(key.contact, Contact::Projectile(_)),
            "scatter input is not a projectile"
        );
        inputs.scatter.push(Scatter {
            key,
            values,
            distribution,
        });
    }
    for row in proof.optional_rows("hammer_ring_launches")? {
        ensure!(
            types["hammer_ring_return"] == "signed_i16_remainder"
                && row["matching_source_triples"] == 1,
            "hammer ring input has no unique source launch"
        );
        let distribution: HammerRing = row.read("distribution")?;
        let index: u8 = row.read("ring_index")?;
        ensure!(
            index < distribution.count && distribution.jitter_range > 0,
            "invalid hammer ring distribution"
        );
        let values = signed_draws(row, [distribution.jitter_range; 3])?;
        inputs.hammer_ring.push(HammerRingLaunch {
            key: launch(row)?,
            index,
            values,
            distribution,
        });
    }
    for row in proof.optional_rows("velocity_launches")? {
        ensure!(
            types["velocity_jitter_return"] == "signed_i16_remainder"
                && row["matching_source_values"] == 1,
            "velocity jitter input has no unique source launch"
        );
        let key = launch(row)?;
        let axis: usize = row.read("axis")?;
        let amplitude: f32 = row.read("amplitude")?;
        let value: u16 = row.read("value")?;
        ensure!(
            matches!(key.contact, Contact::Projectile(_))
                && axis < 3
                && amplitude.is_finite()
                && amplitude.abs() >= 1.,
            "invalid velocity jitter distribution"
        );
        let steps = (amplitude * 10.) as i32;
        ensure!(
            observes!(row, steps, scale = 0.1)
                && row["signed_remainder"] == i32::from(value as i16) % steps,
            "velocity jitter input signed range differs"
        );
        inputs.velocity.push(Velocity {
            key,
            axis,
            amplitude,
            value,
        });
    }
    for row in contacts {
        let value: u16 = row.read("stun_value")?;
        let chance_percent: u16 = row.read("effective_chance")?;
        ensure!(
            u64::from(value % 100) == row.uint("stun_remainder")?,
            "stun input range differs"
        );
        inputs.stun.push(Stun {
            key: hit(row)?,
            value,
            chance_percent,
        });
    }
    if let Some(rows) = proof.get("critical_draws") {
        ensure!(
            types["critical_chance_return"] == "unsigned_u16_modulo_4"
                && types["critical_return"] == "unsigned_u16_modulo_100",
            "critical input return types are not witnessed"
        );
        let mut criticals = Vec::new();
        for row in rows.as_array().context("invalid critical inputs")? {
            let key = hit(row)?;
            for (role, name) in [
                (CriticalRole::Chance, "chance_value"),
                (CriticalRole::Roll, "value"),
            ] {
                criticals.push(Critical {
                    key,
                    role,
                    value: row.read(name)?,
                });
            }
        }
        inputs.criticals = Some(criticals);
    }
    if let Some(rows) = stream("ailment_draws", "ailment_return", "unsigned_u16_modulo_100")? {
        let mut ailments = Vec::new();
        for row in rows {
            let value: u16 = row.read("value")?;
            ensure!(
                row["remainder"] == value % 100,
                "ailment input range differs"
            );
            ailments.push(Ailment {
                key: hit(row)?,
                condition: row.read("condition")?,
                resistance: row.read("resistance")?,
                value,
            });
        }
        inputs.ailments = Some(ailments);
    }
    if let Some(rows) = stream(
        "seal_draws",
        "seal_return",
        "unsigned_u16_reverse_percentile",
    )? {
        let mut seals = Vec::new();
        for row in rows {
            ensure!(
                witnessed(row, "hit", "contact_clock"),
                "seal input has no unique source contact"
            );
            let key = input_key(row)?;
            let contact_clock: u32 = row.read("contact_clock")?;
            ensure!(
                contact_clock < key.clock
                    && (!matches!(key.contact, Contact::Projectile(_))
                        || key.clock - contact_clock == 1),
                "seal input does not follow its contact"
            );
            let value: u16 = row.read("value")?;
            let percentile = 99 - value % 100;
            ensure!(
                row["remainder"] == value % 100 && row["percentile"] == percentile,
                "seal input percentile differs"
            );
            seals.push(Seal {
                key,
                condition: row.read("condition")?,
                chance_percent: row.read("chance_percent")?,
                percentile,
            });
        }
        inputs.seals = Some(seals);
    }
    let outcomes = source.setup.rows("contact_stun")?;
    let protected = proof.optional_rows("protected_contacts")?;
    for row in protected {
        ensure!(
            witnessed(row, "hit", "clock")
                && outcomes.iter().any(|outcome| {
                    observes!(
                        outcome,
                        clock = row["clock"],
                        target = row["target"],
                        stunned = false
                    )
                }),
            "protected contact lacks its observed unstunned outcome"
        );
    }
    ensure!(
        outcomes.len() == inputs.stun.len() + protected.len(),
        "random input fixture omits an observed stun attempt"
    );
    // Keep the source observations intact; inputs never supply expected outcomes.
    ensure!(
        proof["contact_stun"] == source.setup["contact_stun"],
        "random input proof contacts differ from observations"
    );
    Ok(inputs)
}
