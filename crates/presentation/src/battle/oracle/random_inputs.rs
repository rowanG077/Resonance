use super::{Observation, Trace, Witness};
use anyhow::{Context as ContextExt, Result, ensure};
use resonance_battle::{
    ActorId, HammerRing, ProjectileScatter,
    random_inputs::{
        Ailment, Contact, Critical, CriticalRole, HammerRingLaunch, Key, Positioning,
        RecordedInputs, Scatter, Seal, Stun, TargetChoice, Velocity,
    },
};
use resonance_content::requirements;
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
        resonance_content::library::reject_links(std::path::Path::new(&self.path))?;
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

    pub(super) fn load<T: serde::de::DeserializeOwned>(row: &Value) -> Result<T> {
        Ok(serde_json::from_slice(
            &Pin::deserialize(row)?.read_bytes()?,
        )?)
    }
}

#[derive(Deserialize)]
pub(super) struct Interval {
    before: u32,
    after: u32,
    pub values: Vec<u16>,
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
    pub(super) fn draw_interval(
        &self,
        clock: u32,
        interval: &Interval,
    ) -> Result<(&Value, &Value)> {
        let Interval {
            before,
            after,
            ref values,
        } = *interval;
        let index = self.presentation_frame(clock)?;
        ensure!(index > 0, "RNG interval lacks a preceding frame");
        let (start, end) = (&self.frames[index - 1], &self.frames[index]);
        requirements! {
            "RNG endpoints not witnessed at clock {clock}" =>
                start["source_random_state"] == before, end["source_random_state"] == after;
            "incomplete RNG interval at clock {clock}" =>
                verified_state(before, values) == Some(after);
        }
        Ok((start, end))
    }
}

fn hammer_ring(row: &Value) -> Result<(HammerRing, u8)> {
    let distribution: HammerRing = row.read("distribution")?;
    let index: u8 = row.read("ring_index")?;
    ensure!(index < distribution.count);
    ensure!(distribution.jitter_range > 0);
    Ok((distribution, index))
}

fn signed_draws(row: &Value, ranges: [u16; 3]) -> Result<[u16; 3]> {
    let values: [u16; 3] = row.read("values")?;
    let remainders =
        std::array::from_fn::<_, 3, _>(|i| i32::from(values[i] as i16) % i32::from(ranges[i]));
    requirements!("launch signed remainders differ" =>
        serde_json::to_value(remainders)? == row["signed_remainders"]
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
    let proof: Value = Pin::load(fixture)?;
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
    requirements!("random input return type is not witnessed" =>
        types["stun_return"] == "unsigned_u16_modulo_100"
    );
    // An absent role means there was no recorded stream. An empty recorded
    // stream still needs the return type used by the source routine.
    macro_rules! stream {
        ($name:literal, $($role:literal => $expected:literal),+) => {{
            if proof.get($name).is_none() {
                None
            } else {
                $(requirements!("unwitnessed random input distribution {}", $role => types[$role] == $expected);)+
                Some(proof.rows($name)?)
            }
        }};
    }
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
    let key = |row: &Value, kind, clock, label| -> Result<_> {
        ensure!(witnessed(row, kind, clock), "no unique source {label}");
        input_key(row)
    };
    let launch = |row| key(row, "projectile_started", "clock", "projectile launch");
    let hit = |row| key(row, "hit", "clock", "contact");
    let mut inputs = Inputs::default();
    if let Some(rows) = stream!("target_choices", "target_return" => "unsigned_u16_modulo_roster") {
        let choices = inputs.targets.insert(Vec::new());
        let mut previous_release = None;
        let mut remaining = Vec::new();
        let mut roster = Vec::new();
        for row in rows {
            let key = launch(row)?;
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
            let values: Vec<u16> = row.read("values")?;
            requirements!("target choice roster or draw sequence differs" =>
                !roster.is_empty(),
                row.read::<Vec<usize>>("roster")? == roster,
                row.read::<Vec<usize>>("candidates")? == remaining,
                !values.is_empty()
            );
            let (&last, rejected) = values.split_last().unwrap();
            let pick = |value: u16| roster[usize::from(value) % roster.len()];
            let winner = remaining.iter().position(|&id| id == key.target.index());
            requirements!("target choice accepted or rejected draw differs" =>
                rejected.iter().all(|&value|!remaining.contains(&pick(value))),
                pick(last) == key.target.index(), winner.is_some()
            );
            choices.push(TargetChoice {
                key,
                candidates: remaining
                    .iter()
                    .copied()
                    .map(ActorId::from_index)
                    .collect::<Result<_>>()?,
            });
            remaining.swap_remove(winner.unwrap());
        }
    }
    if let Some(rows) =
        stream!("positioning", "positioning_return" => "unsigned_u16_modulo_neighborhood")
    {
        let recorded = inputs.positioning.insert(Vec::new());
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
            let interval: Interval = row.read("source_interval")?;
            let (before, after) = source.draw_interval(clock, &interval)?;
            requirements!("positioning input lacks an observed recovery interval" =>
                row["strategy"] == 1,
                source.events.iter().any(|event| observes!(
                        event,
                        kind = "recovery_started",
                        owner,
                        action
                    ) && event["presentation_clock"]
                        .as_u64()
                        .is_some_and(|at| at < u64::from(clock)))
            );
            let pose = |frame: &Value| {
                frame["models"]
                    .as_array()
                    .and_then(|models| select!(models, actor = owner).next().cloned())
            };
            let previous = pose(before).context("missing prior return pose")?;
            let current = pose(after).context("missing return pose")?;
            requirements!("positioning input lacks an observed return pose entry" =>
                previous["clip"] != current["clip"],
                observes!(current, clip = row["motion"], frame = 0.)
            );
            let count: usize = row.read("draw_count")?;
            let values: Vec<u16> = row.read("values")?;
            requirements!("positioning inputs differ from their attributed source prefix" =>
                count > 0, count.is_multiple_of(2),
                values.len() == count,
                interval.values.get(..count) == Some(values.as_slice())
            );
            recorded.push(Positioning {
                clock,
                owner: ActorId::from_index(owner)?,
                target: ActorId::from_index(target)?,
                action,
                values,
            });
        }
    }
    for row in launches {
        let distribution = Distribution::deserialize(types.required("scatter")?)?;
        requirements! {
            "invalid random input distribution" =>
                distribution.position_range != 0, distribution.lateral_range != 0,
                distribution.position_step.is_finite(), distribution.lateral_step.is_finite(),
                types["scatter_return"] == "signed_i16_remainder";
            "ambiguous scatter triple" => row["matching_source_triples"] == 1;
        }
        let p = distribution.position_range;
        let values = signed_draws(row, [p, p, distribution.lateral_range])?;
        let key = launch(row)?;
        requirements!("scatter input is not a projectile" =>
            matches!(key.contact, Contact::Projectile(_))
        );
        inputs.scatter.push(Scatter {
            key,
            values,
            distribution,
        });
    }
    for row in proof.optional_rows("hammer_ring_launches")? {
        requirements!("hammer ring input has no unique source launch" =>
            types["hammer_ring_return"] == "signed_i16_remainder",
            row["matching_source_triples"] == 1
        );
        let (distribution, index) = hammer_ring(row).context("invalid hammer ring distribution")?;
        let values = signed_draws(row, [distribution.jitter_range; 3])?;
        inputs.hammer_ring.push(HammerRingLaunch {
            key: launch(row)?,
            index,
            values,
            distribution,
        });
    }
    for row in proof.optional_rows("velocity_launches")? {
        requirements!("velocity jitter input has no unique source launch" =>
            types["velocity_jitter_return"] == "signed_i16_remainder",
            row["matching_source_values"] == 1
        );
        let key = launch(row)?;
        let axis: usize = row.read("axis")?;
        let amplitude: f32 = row.read("amplitude")?;
        let value: u16 = row.read("value")?;
        requirements!("invalid velocity jitter distribution" =>
            matches!(key.contact, Contact::Projectile(_)),
            axis < 3,
            amplitude.is_finite(), amplitude.abs() >= 1.
        );
        let steps = (amplitude * 10.) as i32;
        requirements!("velocity jitter input signed range differs" =>
            observes!(row, steps, scale = 0.1),
            row["signed_remainder"] == i32::from(value as i16) % steps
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
        requirements!("stun input range differs" =>
            u64::from(value % 100) == row.uint("stun_remainder")?
        );
        inputs.stun.push(Stun {
            key: hit(row)?,
            value,
            chance_percent,
        });
    }
    if let Some(rows) = stream!("critical_draws",
        "critical_chance_return" => "unsigned_u16_modulo_4", "critical_return" => "unsigned_u16_modulo_100"
    ) {
        let criticals = inputs.criticals.insert(Vec::new());
        for row in rows {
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
    }
    if let Some(rows) = stream!("ailment_draws", "ailment_return" => "unsigned_u16_modulo_100") {
        let ailments = inputs.ailments.insert(Vec::new());
        for row in rows {
            let value: u16 = row.read("value")?;
            requirements!("ailment input range differs" => row["remainder"] == value % 100);
            ailments.push(Ailment {
                key: hit(row)?,
                condition: row.read("condition")?,
                resistance: row.read("resistance")?,
                value,
            });
        }
    }
    if let Some(rows) = stream!("seal_draws","seal_return" => "unsigned_u16_reverse_percentile") {
        let seals = inputs.seals.insert(Vec::new());
        for row in rows {
            let key = key(row, "hit", "contact_clock", "seal contact")?;
            let contact_clock: u32 = row.read("contact_clock")?;
            requirements!("seal input does not follow its contact" =>
                contact_clock < key.clock,
                (!matches!(key.contact, Contact::Projectile(_))
                    || key.clock - contact_clock == 1)
            );
            let value: u16 = row.read("value")?;
            let percentile = 99 - value % 100;
            requirements!("seal input percentile differs" =>
                row["remainder"] == value % 100, row["percentile"] == percentile
            );
            seals.push(Seal {
                key,
                condition: row.read("condition")?,
                chance_percent: row.read("chance_percent")?,
                percentile,
            });
        }
    }
    let outcomes = source.setup.rows("contact_stun")?;
    let protected = proof.optional_rows("protected_contacts")?;
    for row in protected {
        requirements!("protected contact lacks its observed unstunned outcome" =>
            witnessed(row, "hit", "clock"),
            select!(outcomes, clock=row["clock"], target=row["target"], stunned=false).next().is_some()
        );
    }
    requirements!("random input fixture omits an observed stun attempt" =>
        outcomes.len() == inputs.stun.len() + protected.len()
    );
    // Keep the source observations intact; inputs never supply expected outcomes.
    requirements!("random input proof contacts differ from observations" =>
        proof["contact_stun"] == source.setup["contact_stun"]
    );
    Ok(inputs)
}
