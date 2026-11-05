use super::{
    Observation, Trace, Witness, attached_effects, ballistic_particles, contact_damage::Bounds,
    effect_pitch, observation::Clock, projectile_random, reaction, recoil, support,
};
use anyhow::{Context as ContextExt, Result, ensure};
use resonance_battle::conditions::{Condition, ConditionSet, MAGICAL_AILMENTS, PHYSICAL_AILMENTS};
use serde::Deserialize;
use serde_json::{Value, json};
use std::collections::{BTreeMap, BTreeSet};

#[derive(Deserialize)]
struct Baseline {
    owner: u64,
    bank: String,
    program: u64,
    member: u64,
    lifetime: u64,
    interval: u64,
    observed_starts: Vec<u64>,
    scenery: Option<SceneryBaseline>,
    scheduler: Option<PassiveScheduler>,
}

#[derive(Deserialize)]
struct SceneryBaseline {
    program_end: u64,
    spawn_offsets: Vec<u64>,
}

#[derive(Deserialize)]
struct PassiveScheduler {
    program_end: u64,
    observed_start_age: u64,
    spawn_offsets: Vec<u64>,
    #[serde(default)]
    pending_ages: Vec<u64>,
}

fn registered_baseline(entry: &Baseline, setup: &Value) -> bool {
    let Some(ready_tick) = setup["initial_battle"]["presentation_tick"].as_u64() else {
        return false;
    };
    let matches_clock = |ready: &Value| {
        ready["interval"] == entry.interval
            && entry.interval > 0
            && ready["counter"].as_u64().is_some_and(|counter| {
                counter <= entry.interval
                    && entry.observed_starts.iter().all(|&time| {
                        (i128::from(time) - i128::from(ready_tick) + i128::from(counter) - 1)
                            .rem_euclid(i128::from(entry.interval))
                            == 0
                    })
            })
    };
    if entry.scenery.is_some() {
        let ready = &setup["ready_ambient_effect"];
        entry.owner == 0
            && observes!(ready, bank = entry.bank, program = entry.program)
            && matches_clock(ready)
    } else {
        [
            ("ready_passive_effects", "program"),
            ("ready_attachment_effects", "slot"),
        ]
        .iter()
        .any(|(field, program)| {
            setup[*field].as_array().is_some_and(|entries| {
                entries.iter().any(|ready| {
                    ready["actor"] == entry.owner
                        && ready[*program] == entry.program
                        && matches_clock(ready)
                })
            })
        })
    }
}

fn baseline_active_at_start(entry: &Baseline, trace: &Trace) -> bool {
    let (program_end, start_age) = match (&entry.scheduler, &entry.scenery) {
        (Some(scheduler), None) => (scheduler.program_end, scheduler.observed_start_age),
        (None, Some(scenery)) => (scenery.program_end, 1),
        _ => return false,
    };
    let Some(frame) = trace.frames.first() else {
        return false;
    };
    let Some(tick) = frame["presentation_tick"].as_u64() else {
        return false;
    };
    let Some(start) = entry
        .observed_starts
        .iter()
        .copied()
        .filter(|&at| at <= tick)
        .max()
    else {
        return false;
    };
    let Some(age) = (tick - start).checked_add(start_age) else {
        return false;
    };
    registered_baseline(entry, &trace.setup)
        && age <= program_end
        && frame["programs"].as_array().is_some_and(|programs| {
            programs.iter().any(|program| {
                program["owner"] == entry.owner
                    && program["bank"] == entry.bank.as_str()
                    && observes!(program, program = entry.program, age)
            })
        })
}

fn baseline_particles(frame: &Value, baseline: &[Baseline], final_frame: bool) -> Result<Vec<u64>> {
    let mut counts = vec![0; baseline.len()];
    let mut pending = vec![0_usize; baseline.len()];
    for particle in frame.rows("particles")? {
        let entry = baseline.iter().position(|entry| {
            particle["owner"] == entry.owner
                && particle["bank"] == entry.bank.as_str()
                && particle["member"] == entry.member
        });
        if let Some(index) = entry {
            let entry = &baseline[index];
            let observed_model = particle["model"]["world"]
                .as_array()
                .is_some_and(|world| world.len() == 12 && world.iter().all(Value::is_number))
                && frame["effect_models"].as_array().is_some_and(|models| {
                    models.iter().any(|model| particle_matches(particle, model))
                });
            ensure!(
                particle["model"].is_null() || observed_model,
                "baseline model lacks a matching complete effect observation"
            );
            if particle["initialized"] == true {
                counts[index] += 1;
            } else {
                let allowed = |age| {
                    if let Some(scenery) = &entry.scenery {
                        usize::from(age == 1 && scenery.spawn_offsets.contains(&0))
                    } else if let Some(scheduler) = &entry.scheduler {
                        if scheduler.pending_ages.is_empty() {
                            usize::from(
                                age == 0
                                    && scheduler.program_end == 0
                                    && scheduler.observed_start_age == 0
                                    && scheduler.spawn_offsets == [0],
                            )
                        } else if age > 0 && age <= scheduler.program_end.saturating_add(1) {
                            scheduler
                                .pending_ages
                                .iter()
                                .filter(|&&at| at == age)
                                .count()
                        } else {
                            0
                        }
                    } else {
                        0
                    }
                };
                let allowance = frame["programs"].as_array().map_or(0, |programs| {
                    select!(programs, owner = entry.owner)
                        .filter(|program| {
                            program["bank"] == entry.bank.as_str()
                                && program["program"] == entry.program
                        })
                        .filter_map(|program| program["age"].as_u64())
                        .map(allowed)
                        .sum::<usize>()
                });
                pending[index] += 1;
                ensure!(
                    pending[index] <= allowance
                        && observes!(particle, initialized = false, age = 0),
                    "uninitialized baseline particle is outside its proven birth phase"
                );
            }
        } else {
            ensure!(
                !final_frame,
                "visible particle cleanup not observed outside the proven baseline"
            );
        }
    }
    Ok(counts)
}

/// Compare observed mechanics and effect identities, independently of random draws.
/// Cosmetic random distributions, rendered pixels and audio are outside this scope.
/// Body bone geometry is also diagnostic: the source's last completed display
/// matrix has no publication timestamp tying it to the observed gameplay update.
pub(super) fn equivalent(source: &Trace, native: &Trace) -> Result<()> {
    ensure!(source.case == native.case, "different arte identities");
    for (label, trace) in [("Dolphin", source), ("native", native)] {
        ensure!(
            trace.incomplete_observations.is_empty(),
            "{label} observations incomplete: {}",
            trace.incomplete_observations.join(", ")
        );
        if let Some(failures) = trace.assessment.get("execution_failures") {
            let failures: Vec<String> = serde_json::from_value(failures.clone())?;
            ensure!(
                failures.is_empty(),
                "{label} execution differs: {}",
                failures.join(", ")
            );
        }
        validate_execution(trace).with_context(|| label)?;
    }
    for field in ["formation", "arena", "owner", "target", "actors"] {
        equal(
            source.setup.required(field)?,
            native.setup.required(field)?,
            &format!("setup.{field}"),
        )?;
    }
    let rules = Rules::admit(source, native)?;
    ensure!(
        source.frames.len() <= native.frames.len(),
        "native observation is shorter than the source: {} / {} frames",
        source.frames.len(),
        native.frames.len()
    );
    if native.frames.len() > source.frames.len() {
        let cleanup = &native.assessment["cleanup"];
        ensure!(
            cleanup["source_frames"] == source.frames.len()
                && cleanup["tail_frames"] == native.frames.len() - source.frames.len()
                && observes!(cleanup, complete = true, budget_exhausted = false)
                && [
                    "remaining_projectiles",
                    "remaining_programs",
                    "remaining_particles"
                ]
                .iter()
                .all(|key| cleanup[*key] == 0),
            "native tail lacks observed complete cleanup"
        );
    }
    for index in 0..source.frames.len() {
        let expected = rules.frame(0, index)?;
        let observed = rules.frame(1, index)?;
        equal(&expected, &observed, &format!("frame {index}"))?;
    }
    for (index, frame) in native.frames.iter().enumerate().skip(source.frames.len()) {
        baseline_particles(frame, &rules.baseline, index + 1 == native.frames.len())?;
    }
    equal(
        source.assessment.required("outcome")?,
        native.assessment.required("outcome")?,
        "outcome",
    )?;
    let (left, right) = contact_events_with_projectiles(source, native, &rules.shots)?;
    equal(
        &rules.events(0, left)?,
        &rules.events(1, right)?,
        "semantic.events",
    )
}

/// Resolve exemptions once per trace pair. No per-event retiming or per-frame
/// rematching. Both sides go through the same projection before strict comparison.
struct Rules<'a> {
    traces: [&'a Trace; 2],
    onset: [Clock; 2],
    shots: projectile_random::Validated,
    stationary: BTreeSet<u64>,
    recoil: recoil::QualifiedRecoil,
    reactions: reaction::QualifiedReactions,
    hidden: BTreeSet<u64>,
    attached: [BTreeMap<EffectKey, u64>; 2],
    rotations: [effect_pitch::Rotations; 2],
    ballistic: [ballistic_particles::Validated; 2],
    baseline: Vec<Baseline>,
}

impl<'a> Rules<'a> {
    fn admit(source: &'a Trace, native: &'a Trace) -> Result<Self> {
        let shots = projectile_random::validate(source, native)?;
        Ok(Self {
            traces: [source, native],
            onset: [source.onset()?, native.onset()?],
            recoil: recoil::validate(source, native, &shots),
            shots,
            stationary: projectile_random::stationary_area_targets(source, native)?,
            reactions: reaction::validate(source, native)?,
            hidden: hidden_fixture_actors(source, native),
            attached: [
                attached_effect_ordinals(source)?,
                attached_effect_ordinals(native)?,
            ],
            rotations: effect_pitch::validate(source, native)?,
            ballistic: ballistic_particles::validate(source, native)?,
            baseline: registered_emitters(source)?,
        })
    }

    fn events(&self, side: usize, mut events: Vec<Value>) -> Result<Value> {
        self.shots.retain_events(side, &mut events)?;
        events.retain_mut(|event| {
            if !self.reactions.retain_event(side, event) {
                return false;
            }
            projectile_random::canonicalize_stored_target(event, &self.stationary);
            event["kind"] != "projectile_expired" || !self.retired(event)
        });
        Ok(Value::Array(events))
    }

    fn retired(&self, event: &Value) -> bool {
        event["projectile"]
            .as_u64()
            .is_some_and(|id| self.shots.boundary_retirements.contains(&id))
    }

    fn frame(&self, side: usize, index: usize) -> Result<Value> {
        let trace = self.traces[side];
        let frame = &trace.frames[index];
        let elapsed = frame.frame_clock()?.elapsed(self.onset[side])?;
        let counts = baseline_particles(frame, &self.baseline, index + 1 == trace.frames.len())?;
        let mut result = json!({"combat_tick":elapsed.combat, "presentation_tick":elapsed.presentation,
            "baseline_particles":counts});
        // Omitted optional model lists compare exactly like empty observations.
        for field in ["secondary_models", "partial_models"] {
            let rows = frame
                .get(field)
                .map(|_| frame.rows(field))
                .transpose()?
                .unwrap_or_default();
            ensure!(
                rows.iter().all(Value::is_object),
                "invalid {field} observation"
            );
            result[field] = Value::Array(rows.to_vec());
        }
        let mut actors = frame.rows("actors")?.to_vec();
        for actor in &mut actors {
            self.actor(side, index, actor, elapsed)?;
        }
        result["actors"] = Value::Array(actors);
        let mut models = frame.rows("models")?.to_vec();
        for model in &mut models {
            let other = model["actor"] != self.traces[0].setup["owner"];
            let hide_clip = model["actor"].as_u64().is_some_and(|id| {
                self.hidden.contains(&id) || other && self.reactions.permits(index, id)
            });
            // Ignore unrelated idle phase, only drop clips for proved hidden bodies
            // and independently checked contact reactions.
            model
                .as_object_mut()
                .context("invalid model")?
                .retain(|key, _| match key.as_str() {
                    "world" => false,
                    "frame" => !other,
                    "clip" => !hide_clip,
                    _ => true,
                });
        }
        result["models"] = Value::Array(models);
        result["projectiles"] = self.projectiles(frame)?;
        result["effect_models"] = self.effects(side, index, frame)?;
        Ok(result)
    }

    fn actor(&self, side: usize, index: usize, actor: &mut Value, elapsed: Clock) -> Result<()> {
        self.recoil.canonicalize(side, index, actor);
        // Accumulated HP depends on random draws, checked against each damage envelope.
        actor.as_object_mut().context("invalid actor")?.remove("hp");
        if actor["actor"]
            .as_u64()
            .is_some_and(|id| self.reactions.permits_height(index, id))
        {
            actor["position"][1] = 0.into();
        }
        // Every TP change remains observable except a validated drain already received.
        let drained = self.traces[side]
            .events_of("tp_drained")
            .filter(|e| {
                e["target"] == actor["actor"]
                    && e.event_clock().is_ok_and(|(combat, presentation)| {
                        combat <= elapsed.combat && presentation <= elapsed.presentation
                    })
            })
            .try_fold(0i64, |sum, e| {
                sum.checked_add(e.signed("amount")?)
                    .context("TP drain overflow")
            })?;
        if drained != 0 {
            actor["tp"] = (actor.signed("tp")? - drained).into();
        }
        Ok(())
    }

    fn projectiles(&self, frame: &Value) -> Result<Value> {
        let mut rows = Vec::new();
        for shot in frame.rows("projectiles")? {
            let id = shot["id"].as_u64();
            if id.is_some_and(|id| self.shots.boundary_retirements.contains(&id)) {
                continue;
            }
            let mut shot = shot.clone();
            projectile_random::canonicalize_stored_target(&mut shot, &self.stationary);
            let random = id.filter(|id| self.shots.ids.contains(id));
            shot.as_object_mut()
                .context("invalid projectile")?
                .retain(|key, _| match key.as_str() {
                    // These counters describe different update phases.
                    "age" | "contact_active" => false,
                    "position" | "velocity" => random.is_none(),
                    "disarmed" => !random.is_some_and(|id| self.shots.ricochets.contains(&id)),
                    _ => true,
                });
            rows.push(shot);
        }
        Ok(Value::Array(rows))
    }

    fn effects(&self, side: usize, index: usize, frame: &Value) -> Result<Value> {
        let source = self.traces[0];
        let follow = source.setup.get("projectile_follow_models");
        let mut rows = Vec::new();
        for observed in effect_models(frame)? {
            if observed["attachment"]["projectile"]
                .as_u64()
                .is_some_and(|id| self.shots.model_lifetimes.contains(&id))
            {
                continue;
            }
            let mut model = observed.clone();
            if let Some(world) =
                projectile_random::canonical_world(follow, frame, &model, &self.shots)?
            {
                model["model"]["world"] = world;
            }
            self.shots
                .canonicalize_trail_model(side, frame, &mut model)?;
            attached_effects::canonicalize(source, index, side == 0, &mut model)?;
            let ordinal = self.attached[side].get(&effect_key(&model)?);
            effect_pitch::canonicalize(&mut model, &self.rotations[side], index)?;
            ballistic_particles::canonicalize(&mut model, &self.ballistic[side], index)?;
            if let Some(&ordinal) = ordinal {
                model["ordinal"] = ordinal.into();
            }
            rows.push(model);
        }
        // The observers enumerate different containers. Instance identity is stable.
        rows.sort_by_cached_key(|model| {
            (
                model["owner"].as_u64(),
                model["bank"].as_str().map(str::to_owned),
                model["member"].as_u64(),
                model["attachment"].to_string(),
                model["ordinal"].as_u64(),
            )
        });
        Ok(Value::Array(rows))
    }
}

fn registered_emitters(source: &Trace) -> Result<Vec<Baseline>> {
    let baseline: Vec<Baseline> = source.setup.list("effect_baseline")?;
    for entry in &baseline {
        ensure!(
            entry.lifetime > 0
                && entry.interval > 0
                && (entry.observed_starts.len() >= 3
                    || (entry.observed_starts.len() >= 2
                        && registered_baseline(entry, &source.setup)))
                && entry
                    .observed_starts
                    .windows(2)
                    .all(|pair| pair[1].checked_sub(pair[0]) == Some(entry.interval))
                && entry.bank.len() == 64
                && entry.bank.bytes().all(|byte| byte.is_ascii_hexdigit()),
            "periodic baseline lacks independent finite recurrence observations"
        );
        ensure!(
            source
                .program_starts(entry.owner, &entry.bank, entry.program)
                .next()
                .is_some()
                || baseline_active_at_start(entry, source),
            "periodic baseline lacks a compared program emission"
        );
        if let Some(scenery) = &entry.scenery {
            let ready = source.setup.required("ready_ambient_effect")?;
            ensure!(
                entry.owner == 0
                    && observes!(
                        ready,
                        bank = entry.bank,
                        program = entry.program,
                        interval = entry.interval,
                        program_end = scenery.program_end
                    )
                    && scenery.program_end > 0
                    && !scenery.spawn_offsets.is_empty()
                    && scenery
                        .spawn_offsets
                        .iter()
                        .all(|&at| at <= scenery.program_end)
                    && scenery
                        .spawn_offsets
                        .windows(2)
                        .all(|pair| pair[0] <= pair[1]),
                "scenery baseline differs from its finite ready declaration"
            );
        }
    }
    Ok(baseline)
}

fn hidden_fixture_actors(source: &Trace, native: &Trace) -> BTreeSet<u64> {
    source.setup["ready_models"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|model| {
            let actor = model["actor"].as_u64()?;
            if source.setup["owner"] == actor || model["defeated_hidden"] != true {
                return None;
            }
            let proof = source.setup["ready_model_observations"]
                .as_array()?
                .iter()
                .find(|proof| proof["actor"] == actor)?;
            let initial = source.setup["initial_battle"]["actors"]
                .as_array()?
                .get(actor as usize)?;
            if proof["status"].as_u64()? & 4 == 0
                || proof["source_slot"] != initial["slot"]
                || initial["hp"] != 0
                || initial["side"] != 1
                || initial["action"][0] != 18
                || initial["action"][4] != 16
                || !native.setup["ready_models"]
                    .as_array()?
                    .iter()
                    .any(|model| observes!(model, actor, defeated_hidden = true))
            {
                return None;
            }
            // Revival clears the native fixture visibility override. Do not infer
            // later visibility from an old admission observation after a revival.
            [source, native]
                .iter()
                .all(|trace| {
                    trace.frames.iter().all(|frame| {
                        frame["actors"].as_array().is_some_and(|actors| {
                            let mut matches = select!(actors, actor);
                            matches.next().is_some_and(|value| value["hp"] == 0)
                                && matches.next().is_none()
                        })
                    })
                })
                .then_some(actor)
        })
        .collect()
}

pub(super) fn effect_models(frame: &Value) -> Result<&[Value]> {
    frame.rows("effect_models")
}

pub(super) fn particle_matches(particle: &Value, model: &Value) -> bool {
    particle.agrees(model, &["owner", "bank", "member", "model"])
}

pub(super) type EffectKey = (u64, String, u64, u64);

pub(super) fn effect_key(model: &Value) -> Result<EffectKey> {
    Ok((
        model.uint("owner")?,
        model.text("bank")?.into(),
        model.uint("member")?,
        model.uint("ordinal")?,
    ))
}

/// Actor-attached effects are numbered within their recipient, independently of
/// how different actors' emissions were interleaved. Bind once for the entire
/// lifetime; changing attachments or reusing an identity cannot repair a mismatch.
fn attached_effect_ordinals(trace: &Trace) -> Result<BTreeMap<EffectKey, u64>> {
    let mut instances: BTreeMap<EffectKey, (Value, usize)> = BTreeMap::new();
    for (frame, observation) in trace.frames.iter().enumerate() {
        for model in effect_models(observation)? {
            let key = effect_key(model)?;
            if let Some((attachment, previous_frame)) = instances.get_mut(&key) {
                ensure!(
                    *attachment == model["attachment"] && *previous_frame + 1 == frame,
                    "attached effect identity changed, duplicated or reappeared"
                );
                *previous_frame = frame;
            } else if matches!(
                model["attachment"]["kind"].as_str(),
                Some("actor" | "center")
            ) {
                instances.insert(key, (model["attachment"].clone(), frame));
            }
        }
    }
    let mut ordinals = BTreeMap::new();
    Ok(instances
        .into_iter()
        .map(|(key, (attachment, _))| {
            let ordinal = ordinals
                .entry((key.0, key.1.clone(), key.2, attachment.to_string()))
                .or_insert(0);
            *ordinal += 1;
            (key, *ordinal)
        })
        .collect())
}

fn canonical_events(events: &[Value]) -> Result<Vec<Value>> {
    let mut ordered = events
        .iter()
        .cloned()
        .map(|event| {
            let identity = event_identity(&event)?;
            let key = (event.event_clock()?, serde_json::to_string(&identity)?);
            Ok((key, event))
        })
        .collect::<Result<Vec<_>>>()?;
    ordered.sort_by(|a, b| a.0.cmp(&b.0));
    Ok(ordered.into_iter().map(|(_, event)| event).collect())
}

// Include earlier contacts when their reactions or projectiles survive admission.
// Only vitals are needed here; selected-action geometry keeps its original scope.
fn contact_history(trace: &Trace) -> Result<Option<Trace>> {
    let Some(history) = trace.setup.get("chain_history") else {
        return Ok(None);
    };
    let mut frames = history.rows("frames")?.to_vec();
    ensure!(!frames.is_empty(), "empty chain vital history");
    let start = trace.onset()?;
    let first = frames[0].frame_clock()?;
    ensure!(
        first.presentation < start.presentation && first.combat < start.combat,
        "chain history does not precede admission"
    );
    frames.extend(trace.frames.iter().map(|frame| {
        serde_json::json!({
            "presentation_tick":frame["presentation_tick"], "combat_tick":frame["combat_tick"],
            "actors":frame["actors"],
        })
    }));
    let mut events = history.rows("events")?.to_vec();
    events.extend_from_slice(&trace.events);
    let columns = start.elapsed(first)?.event_columns();
    for event in &mut events {
        for (_, clock, offset) in columns {
            if let Some(value) = event.get_mut(clock) {
                let value_at = value
                    .as_i64()
                    .context("invalid historical event clock")?
                    .checked_add(i64::try_from(offset)?)
                    .context("historical clock overflow")?;
                ensure!(value_at >= 0, "contact precedes retained history");
                *value = value_at.into();
            }
        }
    }
    Ok(Some(Trace {
        case: trace.case.clone(),
        setup: trace.setup.clone(),
        frames,
        events,
        assessment: Value::Null,
        incomplete_observations: Vec::new(),
    }))
}

// Validate each random damage branch before comparing deterministic events. Only
// the critical feedback justified by those actual outcomes may differ.
fn contact_events(source: &Trace, native: &Trace) -> Result<(Vec<Value>, Vec<Value>)> {
    contact_events_with_projectiles(source, native, &projectile_random::Validated::default())
}

fn contact_events_with_projectiles(
    source: &Trace,
    native: &Trace,
    projectiles: &projectile_random::Validated,
) -> Result<(Vec<Value>, Vec<Value>)> {
    let histories = [contact_history(source)?, contact_history(native)?];
    ensure!(
        histories[0].is_some() == histories[1].is_some(),
        "chain history scope differs"
    );
    if histories[0].is_some() {
        let vitals = |trace: &Trace| -> Result<Value> {
            let onset = trace.onset()?;
            Ok(Value::Array(trace.setup["chain_history"]["frames"].as_array().unwrap().iter().map(|frame| {
                let mut actors = frame["actors"].clone();
                for actor in actors.as_array_mut().unwrap() {
                    actor.as_object_mut().unwrap().remove("hp");
                }
                serde_json::json!({
                    "clock":frame["combat_tick"].as_i64().unwrap() - onset.combat as i64,
                    "presentation_clock":frame["presentation_tick"].as_i64().unwrap() - onset.presentation as i64,
                    "actors":actors,
                })
            }).collect()))
        };
        equal(&vitals(source)?, &vitals(native)?, "chain prelude vitals")?;
    }
    let source = histories[0].as_ref().unwrap_or(source);
    let native = histories[1].as_ref().unwrap_or(native);
    let native_damage_observed = native.setup["contact_damage_observations"] == true;
    ensure!(
        !native_damage_observed || native.setup["contact_damage_normalized"] == true,
        "native contact inputs lack independent envelope normalization"
    );
    let recipient_input = source.setup.get("recipient_input");
    ensure!(
        recipient_input == native.setup.get("recipient_input"),
        "recipient input differs"
    );
    let mut events = [
        canonical_events(&source.events)?,
        canonical_events(&native.events)?,
    ];
    super::acid_rain::retain_gameplay(source, native, &mut events)?;
    ensure!(
        source.setup["catalogue"] == native.setup["catalogue"],
        "condition catalogue differs"
    );
    for (trace, rows) in [source, native].into_iter().zip(&mut events) {
        validate_contact_outcomes(trace, rows)?;
        validate_poison_pulses(trace, rows)?;
        optional_enemy_conditions(trace, rows)?;
    }
    optional_seal_conditions(source, native, &mut events)?;
    if let Some(programs) = source.setup.get("immediate_end_programs") {
        for program in programs
            .as_array()
            .context("invalid immediate-END programs")?
        {
            let bank = program.required("bank")?;
            let member = program.required("program")?;
            ensure!(
                bank.as_str()
                    .is_some_and(|bank| bank.len() == 64
                        && bank.bytes().all(|byte| byte.is_ascii_hexdigit()))
                    && member.is_u64()
                    && program.required("first_command")?
                        == &serde_json::json!([0, 0, 254, 0, 0, 0]),
                "program lacks an exact immediate-END instruction"
            );
            let allocation = |event: &Value| {
                event["kind"] == "program_started"
                    && &event["bank"] == bank
                    && &event["program"] == member
            };
            ensure!(
                source.events.iter().any(allocation),
                "immediate-END program has no observed start"
            );
            // Source bytes prove this allocation has no operation. Keep all
            // emissions, actor state, timing and complete-retirement checks.
            for events in &mut events {
                events.retain(|event| !allocation(event));
            }
        }
    }
    let qualified = |event: &Value| {
        histories[0].is_none()
            && event["kind"] == "hit"
            && event["projectile"]
                .as_u64()
                .is_some_and(|id| projectiles.contact_timings.contains(&id))
    };
    let hits = events.each_ref().map(|rows| {
        let mut hits = select!(rows, kind = "hit").collect::<Vec<_>>();
        hits.sort_by_cached_key(|hit| {
            let time = (hit["clock"].as_u64(), hit["presentation_clock"].as_u64());
            // Only projectiles with independently proved trajectories can
            // shift contacts. Pair these by identity before comparing clocks.
            let identity = qualified(hit)
                .then(|| ["owner", "projectile", "target"].map(|field| hit[field].as_u64()));
            (identity, time)
        });
        hits
    });
    ensure!(
        hits[0].len() == hits[1].len(),
        "attributed contact count differs"
    );
    let key = |event: &Value| -> Result<_> { Ok((event.uint("owner")?, event.event_clock()?)) };
    // Each simultaneous critical hit emits one feedback event. Group by
    // source attacker and time after pairing independently timed native hits.
    #[derive(Default)]
    struct Feedback {
        expected: [usize; 2],
        observed: [usize; 2],
        uncertain: bool,
    }
    let mut feedback = BTreeMap::<_, Feedback>::new();
    let mut native_keys = BTreeMap::new();
    let actors = source.setup.rows("actors")?;
    for (&source, &native) in hits[0].iter().zip(&hits[1]) {
        if let Some(input) = recipient_input {
            let mode = input.text("mode")?;
            let guard = source.required("guard")?;
            let permitted = guard.is_null()
                || match mode {
                    "normal" => matches!(guard.as_str(), Some("normal" | "broken")),
                    "special" => matches!(guard.as_str(), Some("normal" | "special" | "broken")),
                    _ => false,
                };
            ensure!(
                matches!(mode, "none" | "normal" | "special" | "attack" | "stick")
                    && permitted
                    && source.required("target")? == input.required("actor")?,
                "contact did not observe the requested recipient guard"
            );
        } else {
            ensure!(
                source.get("guard").is_none(),
                "guard contact lacks its input fixture"
            );
        }
        let guarded = matches!(
            source["guard"].as_str(),
            Some("normal" | "special" | "broken")
        );
        let bounds = Bounds::observe(source)?;
        let protected = source.get("protection").is_some();
        if protected {
            ensure!(
                matches!(
                    source["protection"].as_str(),
                    Some("recovery" | "down_window_closed")
                ) && native["protection"] == source["protection"]
                    && actors.iter().any(|actor| observes!(
                        actor,
                        actor = source["target"],
                        side = 0
                    ))
                    && !guarded
                    && source["critical"] == false
                    && native["critical"] == false,
                "protected contact lacks matched observed protection and exact zero damage bounds"
            );
        }
        let inferred = bounds.infer(-source.number("hp_change")?, protected)?;
        let observed: Option<bool> = source.read("critical")?;
        ensure!(
            observed == if guarded { Some(false) } else { inferred },
            "source critical feedback disagrees with its contact outcome"
        );
        // New traces carry independent contact-time stun, protection, guard,
        // strength and HP bounds. Older traces keep the conservative source bounds.
        let bounds = if native_damage_observed {
            native.required("damage_inputs")?;
            Bounds::observe(native)?
        } else {
            bounds
        };
        let native_critical = native.read::<bool>("critical")?;
        let actual = bounds.infer(-native.number("hp_change")?, protected)?;
        ensure!(
            if guarded {
                !native_critical
            } else {
                actual.is_none_or(|value| value == native_critical)
            },
            "native damage disagrees with its critical or guard outcome"
        );
        let mut identities = [event_identity(source)?, event_identity(native)?];
        if qualified(source) && qualified(native) {
            for identity in &mut identities {
                let object = identity.as_object_mut().unwrap();
                object.remove("clock");
                object.remove("presentation_clock");
            }
        }
        equal(&identities[0], &identities[1], "attributed contact")?;
        let source_key = key(source)?;
        ensure!(
            native_keys
                .insert(key(native)?, source_key)
                .is_none_or(|old| old == source_key),
            "ambiguous randomized contact feedback pairing"
        );
        let group = feedback.entry(source_key).or_default();
        group.expected[0] += usize::from(observed == Some(true));
        group.expected[1] += usize::from(native_critical);
        group.uncertain |= observed.is_none();
    }
    if !feedback.is_empty() {
        let common = source.setup.required("common_effect_bank")?;
        ensure!(
            common.as_str().is_some_and(|bank| !bank.is_empty()),
            "unknown common effect bank"
        );
        equal(
            common,
            native.setup.required("common_effect_bank")?,
            "common effect bank",
        )?;
        for (side, rows) in events.iter_mut().enumerate() {
            for event in std::mem::take(rows) {
                if observes!(
                    event,
                    kind = "program_started",
                    bank = *common,
                    program = 16
                ) {
                    let mut contact = key(&event)?;
                    if side == 1 {
                        contact = *native_keys
                            .get(&contact)
                            .context("native critical feedback has no contact at its own clock")?;
                    }
                    let group = feedback
                        .get_mut(&contact)
                        .context("critical feedback has no matching attacker/contact clock")?;
                    group.observed[side] += 1;
                    // Unknown source damage outcomes remain in the exact
                    // comparison, even though native counts are still checked.
                    if !group.uncertain {
                        continue;
                    }
                }
                rows.push(event);
            }
        }
        for (contact, group) in feedback {
            ensure!(
                group.observed[1] == group.expected[1]
                    && (group.uncertain || group.observed[0] == group.expected[0]),
                "critical feedback count disagrees with observed contact outcome at {contact:?}"
            );
        }
    }
    let [source, native] = events.map(|events| {
        events
            .iter()
            // Matched recipient multiplicities and every other contact identity
            // were retained above; each own clock was validated before pairing.
            .filter(|event| !qualified(event))
            .map(event_identity)
            .collect::<Result<Vec<_>>>()
    });
    Ok((source?, native?))
}

fn event_identity(event: &Value) -> Result<Value> {
    let mut identity = event.clone();
    let object = identity.as_object_mut().context("invalid semantic event")?;
    if event["kind"] == "hit" {
        for field in [
            "hp_change",
            "damage_range",
            "critical",
            "damage_branches",
            "damage_inputs",
        ] {
            object.remove(field);
        }
    } else if matches!(
        event["kind"].as_str(),
        Some("knockdown_impact" | "hp_drained" | "tp_drained" | "poison_pulse")
    ) {
        object.remove("amount");
    }
    Ok(identity)
}

fn actor_observation<'a>(frame: &'a Value, id: &Value) -> Option<&'a Value> {
    frame["actors"]
        .as_array()?
        .iter()
        .find(|actor| actor["actor"] == *id)
}

fn vital(frame: &Value, id: &Value, field: &str) -> Option<i64> {
    actor_observation(frame, id)?[field].as_i64()
}

/// Only adjacent samples on both observed clocks can witness a change.
fn vital_transition(
    trace: &Trace,
    target: &Value,
    field: &str,
    (combat, presentation): (u64, u64),
) -> Result<(i64, i64)> {
    let index = trace
        .at((combat, presentation))
        .filter(|&index| index > 0)
        .context("missing adjacent observations")?;
    let read = |index: usize| {
        vital(&trace.frames[index], target, field)
            .with_context(|| format!("missing actor {target} {field} at frame {index}"))
    };
    Ok((read(index - 1)?, read(index)?))
}

fn concurrent_damage(events: &[Value], target: &Value, at: (u64, u64), hp: i64) -> Result<i64> {
    select!(events, kind = "hit", target = *target)
        .filter(|event| event.event_clock().ok() == Some(at))
        .try_fold(hp, |hp, hit| {
            let change = hit
                .required("hp_change")?
                .as_i64()
                .filter(|value| *value < 0)
                .context("invalid concurrent contact damage")?;
            hp.checked_add(change)
                .context("concurrent contact damage overflow")
        })
}

fn validate_contact_outcomes(trace: &Trace, events: &[Value]) -> Result<()> {
    for (index, outcome) in events.iter().enumerate().filter(|(_, event)| {
        matches!(
            event["kind"].as_str(),
            Some("knockdown_impact" | "hp_drained" | "tp_drained")
        )
    }) {
        let tp_drain = outcome["kind"] == "tp_drained";
        let drain = outcome["kind"] == "hp_drained" || tp_drain;
        ensure!(
            if drain {
                trace.case
                    == if tp_drain {
                        "party:5:136"
                    } else {
                        "party:5:135"
                    }
                    && observes!(
                        outcome,
                        target = outcome["owner"],
                        owner = trace.setup["owner"]
                    )
            } else {
                trace.setup["knockdown_impacts"] == true
            },
            "contact outcome lacks its supported observation"
        );
        let contact = events[..index]
            .iter()
            .rev()
            .find(|event| {
                if drain {
                    event["owner"] == outcome["owner"]
                        && matches!(
                            event["kind"].as_str(),
                            Some("hit" | "hp_drained" | "tp_drained")
                        )
                } else {
                    event["target"] == outcome["target"]
                        && matches!(event["kind"].as_str(), Some("hit" | "knockdown_impact"))
                }
            })
            .context("outcome has no preceding contact")?;
        let cause = (
            outcome.uint("contact_clock")?,
            outcome.uint("contact_presentation_clock")?,
        );
        let clock = outcome.event_clock()?;
        ensure!(
            observes!(
                contact,
                kind = "hit",
                owner = outcome["owner"],
                action = outcome["action"]
            ) && contact.get("invocation") == outcome.get("invocation")
                && contact.event_clock()? == cause
                && cause < clock,
            "outcome does not follow its latest attributed contact"
        );
        ensure!(
            select!(events, kind = "hit")
                .filter(|event| (!drain || event["owner"] == contact["owner"])
                    && event["target"] == contact["target"]
                    && event.event_clock().ok() == Some(cause))
                .count()
                == 1,
            "outcome contact is ambiguous"
        );
        let damage = contact
            .required("hp_change")?
            .as_i64()
            .and_then(i64::checked_neg)
            .context("invalid outcome contact damage")?;
        let amount = outcome.signed("amount")?;
        let target = &outcome["target"];
        let field = if tp_drain { "tp" } else { "hp" };
        let (before, observed) = vital_transition(trace, target, field, clock)
            .context("outcome vital transition was not observed")?;
        let expected = if drain {
            let maximum = vital(
                &trace.setup,
                target,
                if tp_drain { "max_tp" } else { "max_hp" },
            )
            .context("missing drain capacity")?;
            (damage * if tp_drain { 3 } else { 10 } / 100)
                .max(1)
                .min(maximum - before)
        } else {
            damage / 4
        };
        ensure!(
            damage > 0 && amount > 0 && amount == expected,
            "contact outcome amount differs from its own damage"
        );
        let after = if drain {
            before + amount
        } else {
            // Landing precedes collision processing; another contact can consume
            // HP during the same observed update.
            concurrent_damage(
                &events[index + 1..],
                target,
                clock,
                (before - amount).max(1),
            )?
        };
        ensure!(
            before >= i64::from(!tp_drain) && observed == after,
            "contact outcome differs from its observed vital transition"
        );
    }
    Ok(())
}

fn validate_poison_pulses(trace: &Trace, events: &[Value]) -> Result<()> {
    for pulse in select!(events, kind = "poison_pulse") {
        let at = pulse.event_clock()?;
        let condition = pulse.text("condition")?;
        let percent = match condition {
            "poison_mild" => 1,
            "poison_severe" => 2,
            _ => anyhow::bail!("invalid poison kind"),
        };
        let applied = select!(events, kind = "condition_changed", target = pulse["target"])
            .filter(|event| {
                event.event_clock().is_ok_and(|value| value < at)
                    && event["before"]
                        .as_array()
                        .zip(event["after"].as_array())
                        .is_none_or(|(before, after)| {
                            before.iter().any(|value| value == condition)
                                != after.iter().any(|value| value == condition)
                        })
            })
            .max_by_key(|event| event.event_clock().ok())
            .context("poison pulse lacks its application")?;
        ensure!(
            observes!(applied, owner = pulse["owner"], action = pulse["action"])
                && applied["after"]
                    .as_array()
                    .is_some_and(|values| values.iter().any(|value| value == condition))
                && applied["before"]
                    .as_array()
                    .is_some_and(|values| values.iter().all(|value| value != condition)),
            "poison pulse is not bound to its condition application"
        );
        ensure!(
            select!(
                events,
                kind = "program_started",
                owner = pulse["target"],
                bank = trace.setup["common_effect_bank"],
                program = 44
            )
            .filter(|event| event.event_clock().ok() == Some(at))
            .count()
                == 1,
            "poison pulse lacks its independent feedback emission"
        );
        let target = &pulse["target"];
        let (before, observed) = vital_transition(trace, target, "hp", at)
            .context("poison pulse lacks adjacent HP observations")?;
        let maximum = vital(&trace.setup, target, "max_hp").context("missing poison maximum HP")?;
        let amount = pulse.signed("amount")?;
        ensure!(
            maximum > 0
                && maximum <= i64::from(i32::MAX)
                && before > 1
                && amount > 0
                && amount == (maximum * percent / 100).max(1).min(before - 1),
            "poison amount differs from its percentage and nonlethal HP cap"
        );
        let after = concurrent_damage(events, target, at, before - amount)
            .context("invalid concurrent poison contact")?;
        ensure!(
            observed == after,
            "poison pulse differs from its observed HP transition"
        );
    }
    Ok(())
}

// The source observer registers only optional seal callbacks in chance_effects.
// These recipes are identified by the original techniques bank, not case IDs.
const SEAL_BANK: &str = "2a0b8378be586933a7a3e4d59eda0e1a073c59b9cbc6f2169f300edebe09c059";

fn optional_seal_conditions(
    source: &Trace,
    native: &Trace,
    events: &mut [Vec<Value>; 2],
) -> Result<()> {
    let Some(bindings) = source.setup["chance_effects"]
        .as_array()
        .filter(|bindings| !bindings.is_empty())
    else {
        return Ok(());
    };
    if source.setup.get("random_inputs").is_some()
        || native.setup.get("random_inputs").is_some()
        || !source.case.starts_with("party:")
    {
        return Ok(());
    }
    ensure!(
        source.setup["chance_effects"] == native.setup["chance_effects"],
        "seal callback witnesses differ"
    );
    // Strike-route seals are guaranteed. A registration cannot turn them into
    // optional outcomes, even if a malformed fixture supplies one.
    let index: u16 = source.case.rsplit(':').next().unwrap().parse()?;
    let definition = super::content_evidence::technique(source, index)?;
    if definition["learning"]["route"] == "strike" || definition["capabilities"]["spell"] != false {
        return Ok(());
    }
    ensure!(
        bindings.len() == 1,
        "overlapping seal recipes need separate attribution"
    );
    let binding = &bindings[0];
    ensure!(
        observes!(binding, owner = source.setup["owner"], bank = SEAL_BANK),
        "seal callback has the wrong owner or authored bank"
    );
    let (condition, recipe): (Condition, &[(u64, u64, u64)]) = match binding["program"].as_u64() {
        Some(134) => (
            Condition::DefenseDown,
            &[(0, 141, 25), (4, 141, 25), (8, 141, 25)],
        ),
        Some(135) => (
            Condition::AccuracyDown,
            &[(0, 141, 25), (4, 141, 25), (8, 141, 25)],
        ),
        Some(59) => (
            Condition::EvasionDown,
            &[
                (0, 103, 41),
                (0, 104, 51),
                (3, 104, 51),
                (5, 103, 41),
                (6, 104, 51),
                (8, 104, 51),
            ],
        ),
        _ => return Ok(()),
    };
    let recipe = recipe
        .iter()
        .map(|&(clock, member, lifetime)| -> Result<_> {
            Ok((
                clock,
                super::content_evidence::template_member(source, SEAL_BANK, member as usize)?,
                lifetime,
            ))
        })
        .collect::<Result<Vec<_>>>()?;
    let owner = source.setup.uint("owner")? as usize;
    let character = &source.setup["party"][owner];
    let luck = source.setup["party_members"]
        .as_array()
        .and_then(|members| select!(members, character = *character).next())
        .and_then(|member| member["luck"].as_u64())
        .context("missing seal chance input")?;
    if 25 + luck / 10 >= 100 {
        return Ok(());
    }
    for (side, trace) in [source, native].into_iter().enumerate() {
        validate_seal_callbacks(
            trace,
            binding,
            condition,
            &recipe,
            side == 0,
            &mut events[side],
        )?;
    }
    Ok(())
}

fn validate_seal_callbacks(
    trace: &Trace,
    binding: &Value,
    condition: Condition,
    recipe: &[(u64, u64, u64)],
    source: bool,
    events: &mut Vec<Value>,
) -> Result<()> {
    let attempts = binding["attempts"]
        .as_array()
        .filter(|attempts| !attempts.is_empty())
        .context("missing seal callback attempts")?;
    let is_program = |event: &Value| {
        event["kind"] == "program_started" && event.agrees(binding, &["owner", "bank", "program"])
    };
    let is_declaration = |event: &Value| {
        event["kind"] == "declaration_started"
            && event.agrees(binding, &["owner", "bank"])
            && recipe
                .iter()
                .any(|&(_, member, _)| event["member"] == member)
    };
    let mut programs = BTreeSet::new();
    for program in events.iter().filter(|e| is_program(e)) {
        ensure!(
            programs.insert(program.event_clock()?),
            "duplicate seal success program"
        );
    }
    let actor = |id: &Value| actor_observation(&trace.setup, id);
    let owner = actor(&binding["owner"]).context("missing seal actor")?;
    let mut removed = Vec::new();
    let mut births = BTreeMap::<(u64, u64, u64), (usize, u64)>::new();
    let mut seen = BTreeSet::new();
    for attempt in attempts {
        let clock = attempt.event_clock()?;
        ensure!(seen.insert(clock), "duplicate seal callback attempt");
        let target = actor(&attempt["target"]).context("missing seal victim")?;
        ensure!(
            target["side"] != owner["side"],
            "seal callback targets an ally"
        );
        let hit = select!(
            events,
            kind = "hit",
            owner = binding["owner"],
            target = attempt["target"],
            clock = attempt["contact_clock"]
        )
        .filter(|event| event["hp_change"].as_i64().is_some_and(|amount| amount < 0))
        .only()
        .context("seal callback lacks its unique damaging contact")?;
        let contact = hit.event_clock()?;
        let melee = hit["projectile"].is_null();
        ensure!(
            contact.0 < clock.0
                && contact.1 < clock.1
                && (melee || clock == (contact.0 + 1, contact.1 + 1)),
            "seal callback has the wrong contact phase"
        );
        ensure!(
            events.iter().any(|event| observes!(
                event,
                kind = "started",
                owner = binding["owner"],
                action = hit["action"],
                clock = 0
            )),
            "seal callback lacks its action admission"
        );
        let emitted = programs.remove(&clock);
        ensure!(
            !source || attempt["emitted"].as_bool() == Some(emitted),
            "seal source success differs from its callback witness"
        );
        let changes = || {
            select!(
                events,
                kind = "condition_changed",
                target = attempt["target"]
            )
        };
        let before = changes()
            .filter(|event| event.event_clock().is_ok_and(|at| at < clock))
            .max_by_key(|event| event.event_clock().ok())
            .map_or(&target["conditions"], |event| &event["after"]);
        let before = ConditionSet::deserialize(before)?;
        let after = if emitted {
            before.union(ConditionSet::of(&[condition]))
        } else {
            before
        };
        if let Some(change) = changes()
            .filter(|event| event.event_clock().ok() == Some(clock))
            .observed_when(before != after)
            .context("seal condition and success program disagree")?
        {
            ensure!(
                observes!(change, owner = binding["owner"], action = hit["action"])
                    && change.read::<ConditionSet>("before")? == before
                    && change.read::<ConditionSet>("after")? == after,
                "seal changed the wrong condition or attribution"
            );
            removed.push(change.clone());
        }
        if emitted {
            // InitializedEffect executes the melee callback's first scheduler
            // visit immediately; projectile callbacks queue an ordinary Effect.
            for &(at, member, lifetime) in recipe {
                let offset = at.saturating_sub(u64::from(melee));
                let count = births
                    .entry((clock.0 + offset, clock.1 + offset, member))
                    .or_insert((0, lifetime));
                count.0 += 1;
            }
        }
    }
    ensure!(
        programs.is_empty(),
        "seal program has no witnessed callback"
    );
    validate_seal_feedback(trace, binding, recipe, &births)?;
    // Declaration observations coalesce simultaneous particles to one per
    // member and clock. Consume each expected declaration exactly once.
    for event in events.iter().filter(|e| is_declaration(e)) {
        let (combat, presentation) = event.event_clock()?;
        ensure!(
            births
                .remove(&(combat, presentation, event.uint("member")?))
                .is_some(),
            "seal feedback declaration has no success-program birth"
        );
    }
    ensure!(
        births.is_empty(),
        "seal feedback declaration is missing or duplicated"
    );
    events.retain(|event| !is_program(event) && !is_declaration(event) && !removed.contains(event));
    Ok(())
}

fn validate_seal_feedback(
    trace: &Trace,
    binding: &Value,
    recipe: &[(u64, u64, u64)],
    expected: &BTreeMap<(u64, u64, u64), (usize, u64)>,
) -> Result<()> {
    let onset = trace.onset()?;
    let mut lives = BTreeMap::<u64, Vec<((u64, u64), &Value)>>::new();
    for frame in &trace.frames {
        let clock = (
            frame.uint("combat_tick")? - onset.combat,
            frame.uint("presentation_tick")? - onset.presentation,
        );
        for particle in frame.rows("particles")? {
            if observes!(particle, owner = binding["owner"], bank = binding["bank"])
                && recipe
                    .iter()
                    .any(|&(_, member, _)| particle["member"] == member)
            {
                lives
                    .entry(particle.uint("id")?)
                    .or_default()
                    .push((clock, particle));
            }
        }
    }
    let mut actual = BTreeMap::<(u64, u64, u64), usize>::new();
    for life in lives.values() {
        let initialized = life
            .iter()
            .position(|(_, particle)| particle["initialized"] == true)
            .context("seal feedback never initializes")?;
        ensure!(
            initialized <= 1,
            "seal feedback has repeated uninitialized visits"
        );
        let (clock, first) = life[initialized];
        let member = first.uint("member")?;
        let key = (clock.0, clock.1, member);
        let &(_, lifetime) = expected
            .get(&key)
            .context("seal feedback has no success-program birth")?;
        if initialized == 1 {
            ensure!(
                life[0].0 == (clock.0 - 1, clock.1 - 1) && life[0].1["age"] == 0,
                "seal feedback has an unbound allocation phase"
            );
        }
        let live = &life[initialized..];
        ensure!(
            live.len() as u64 == lifetime,
            "seal feedback has the wrong finite lifetime"
        );
        for (index, (at, particle)) in live.iter().enumerate() {
            let age = index as u64 + 1;
            ensure!(
                *at == (clock.0 + age - 1, clock.1 + age - 1)
                    && observes!(particle, age, initialized = true, member)
                    && particle["model"].is_null(),
                "seal feedback identity, age or model changed"
            );
            equal(
                &first["origin"],
                &particle["origin"],
                "detached seal feedback origin",
            )?;
        }
        *actual.entry(key).or_default() += 1;
    }
    ensure!(
        actual
            == expected
                .iter()
                .map(|(&key, &(count, _))| (key, count))
                .collect(),
        "seal feedback births differ from its success programs"
    );
    Ok(())
}

#[test]
fn optional_seals_keep_contacts_and_validate_each_feedback_lifetime() {
    let binding = json!({"owner":0,"bank":SEAL_BANK,"program":134,"attempts":[
        {"clock":2,"presentation_clock":2,"target":1,"contact_clock":1,"emitted":true}]});
    let recipe = [(0, 141, 25), (4, 141, 25), (8, 141, 25)];
    let trace = Trace {
        case: "test".into(), setup: json!({"owner":0,"actors":[
            {"actor":0,"side":0,"conditions":[]},{"actor":1,"side":1,"conditions":[]}]}),
        frames: (0..=34).map(|clock| json!({"combat_tick":clock,"presentation_tick":clock,
            "particles":([2,5,9].into_iter().enumerate().filter(|(_,birth)| clock >= *birth && clock < *birth + 25)
                .map(|(id,birth)| json!({"id":id,"owner":0,"bank":SEAL_BANK,"member":141,
                    "initialized":true,"age":clock-birth+1,"origin":[1.,2.,3.],"model":null})).collect::<Vec<_>>())})).collect(),
        events: vec![
            json!({"kind":"started","owner":0,"action":1,"clock":0,"presentation_clock":0}),
            json!({"kind":"hit","owner":0,"target":1,"action":1,"projectile":null,"hp_change":-10,"clock":1,"presentation_clock":1}),
            json!({"kind":"condition_changed","owner":0,"target":1,"action":1,"before":[],"after":["defense_down"],"clock":2,"presentation_clock":2}),
            json!({"kind":"program_started","owner":0,"bank":SEAL_BANK,"program":134,"clock":2,"presentation_clock":2}),
            json!({"kind":"declaration_started","owner":0,"bank":SEAL_BANK,"member":141,"clock":2,"presentation_clock":2}),
            json!({"kind":"declaration_started","owner":0,"bank":SEAL_BANK,"member":141,"clock":5,"presentation_clock":5}),
            json!({"kind":"declaration_started","owner":0,"bank":SEAL_BANK,"member":141,"clock":9,"presentation_clock":9}),
            json!({"kind":"returned","owner":0,"clock":34,"presentation_clock":34}),
        ], assessment: json!({}), incomplete_observations: vec![],
    };
    let validate = |trace: &Trace, events: &mut Vec<Value>| {
        validate_seal_callbacks(
            trace,
            &binding,
            Condition::DefenseDown,
            &recipe,
            true,
            events,
        )
    };
    let mut accepted = trace.events.clone();
    validate(&trace, &mut accepted).unwrap();
    assert_eq!(
        accepted,
        vec![
            trace.events[0].clone(),
            trace.events[1].clone(),
            trace.events[7].clone()
        ]
    );
    for (index, field, value) in [
        (1, "hp_change", json!(0)),
        (2, "target", json!(0)),
        (2, "after", json!(["attack_down"])),
        (3, "clock", json!(3)),
        (5, "clock", json!(6)),
    ] {
        let mut events = trace.events.clone();
        events[index][field] = value;
        assert!(validate(&trace, &mut events).is_err());
    }
    let mut duplicate = trace.events.clone();
    duplicate.push(trace.events[3].clone());
    assert!(validate(&trace, &mut duplicate).is_err());
    let mut wrong: Trace = trace.clone();
    wrong.frames[10]["particles"][0]["age"] = json!(99);
    assert!(validate(&wrong, &mut trace.events.clone()).is_err());
    wrong = trace.clone();
    wrong.frames[33]["particles"]
        .as_array_mut()
        .unwrap()
        .clear();
    assert!(validate(&wrong, &mut trace.events.clone()).is_err());
    // Without an optional callback registration, a guaranteed condition remains
    // an exact event comparison. Recorded random inputs remain exact as well.
    let mut pair = [trace.events.clone(), trace.events.clone()];
    optional_seal_conditions(&trace, &trace, &mut pair).unwrap();
    assert_eq!(pair[0], trace.events);
    wrong.setup["chance_effects"] = json!([binding]);
    wrong.case = "party:5:126".into();
    wrong.setup["random_inputs"] = json!({});
    optional_seal_conditions(&wrong, &wrong, &mut pair).unwrap();
    assert_eq!(pair[0], trace.events);
}

/// Compare a chance-bearing contact's deterministic mechanics, while checking
/// each independently rolled condition and its poison consequences in its own run.
fn optional_enemy_conditions(trace: &Trace, events: &mut Vec<Value>) -> Result<()> {
    if !trace.case.starts_with("enemy:")
        || trace.setup["catalogue"].is_null()
        || trace.setup.get("random_inputs").is_some()
    {
        return Ok(());
    }
    let row: usize = trace.case.rsplit(':').next().unwrap().parse()?;
    let enemy = super::content_evidence::selected_enemy(trace)?;
    let Some(super::EnemyExecution::Attack(attack)) = enemy.track(row)? else {
        return Ok(());
    };
    let authored = attack
        .events
        .iter()
        .map(serde_json::to_value)
        .collect::<Result<Vec<_>, _>>()?;
    optional_contact_conditions(trace, &authored, events)
}

fn optional_contact_conditions(
    trace: &Trace,
    authored: &[Value],
    events: &mut Vec<Value>,
) -> Result<()> {
    let owner = &trace.setup["owner"];
    let side = |actor: &Value| {
        trace.setup["actors"].as_array().and_then(|actors| {
            select!(actors, actor = *actor)
                .next()
                .map(|entry| &entry["side"])
        })
    };
    let mut applications = Vec::new();
    for change in select!(events, kind = "condition_changed").filter(|event| {
        &event["owner"] == owner
            && events.iter().any(|start| {
                observes!(
                    start,
                    kind = "started",
                    owner = *owner,
                    action = event["action"],
                    clock = 0
                )
            })
    }) {
        let before: ConditionSet = serde_json::from_value(change["before"].clone())?;
        let after: ConditionSet = serde_json::from_value(change["after"].clone())?;
        if !before.without(after).is_empty() {
            continue;
        }
        let added = serde_json::to_value(after.without(before))?;
        let Some(added) = added.as_array().filter(|conditions| conditions.len() == 1) else {
            continue;
        };
        let permitted = select!(events, kind = "hit")
            .filter(|hit| {
                ["owner", "target", "action", "clock", "presentation_clock"]
                    .iter()
                    .all(|key| hit[key] == change[key])
                    && hit["hp_change"].as_i64().is_some_and(|amount| amount < 0)
                    && side(&hit["owner"])
                        .zip(side(&hit["target"]))
                        .is_some_and(|(owner, target)| owner != target)
            })
            .any(|hit| {
                authored.iter().any(|entry| {
                    let Some(at) = entry[0].as_u64() else {
                        return false;
                    };
                    let projectile = !hit["projectile"].is_null();
                    let definition = &entry[1][if projectile { "projectile" } else { "contact" }];
                    let condition = &definition["hit"]["condition"];
                    condition["condition"] == added[0]
                        && condition["chance"]
                            .as_u64()
                            .is_some_and(|chance| (1..100).contains(&chance))
                        && if projectile {
                            events.iter().any(|birth| {
                                birth["kind"] == "projectile_started"
                                    && ["owner", "action", "projectile"]
                                        .iter()
                                        .all(|key| birth[key] == hit[key])
                                    && birth["clock"] == at
                            })
                        } else {
                            hit["clock"]
                                .as_u64()
                                .zip(definition["duration"].as_u64())
                                .is_some_and(|(clock, duration)| {
                                    clock >= at && clock < at + duration
                                })
                        }
                })
            });
        if permitted {
            ensure!(
                !applications.contains(change),
                "optional condition transition is duplicated"
            );
            applications.push(change.clone());
        }
    }
    applications.extend(authored_condition_groups(trace, authored, events)?);
    // Pauses, cures and poison rearming need their own observed clock contract.
    // Keep these intervals strict rather than extrapolating the first cycle.
    applications.retain(|change| {
        let poison = change["after"]
            .as_array()
            .unwrap()
            .iter()
            .any(|value| value == "poison_mild" || value == "poison_severe");
        !poison
            || trace
                .frames
                .first()
                .zip(trace.frames.last())
                .is_some_and(|(first, last)| {
                    last["combat_tick"]
                        .as_u64()
                        .zip(first["combat_tick"].as_u64())
                        .zip(change["clock"].as_u64())
                        .is_some_and(|((end, onset), applied)| {
                            end.checked_sub(onset + applied)
                                .is_some_and(|elapsed| elapsed <= 301)
                        })
                })
                && trace.frames.windows(2).all(|pair| {
                    pair[0]["combat_tick"]
                        .as_u64()
                        .and_then(|at| at.checked_add(1))
                        == pair[1]["combat_tick"].as_u64()
                })
                && trace.frames.iter().all(|frame| {
                    frame["actors"].as_array().is_some_and(|actors| {
                        actors
                            .iter()
                            .all(|actor| actor["time_stop"].as_u64().unwrap_or(0) == 0)
                    })
                })
                && !events.iter().any(|later| {
                    observes!(later, kind = "condition_changed", target = change["target"])
                        && later["clock"].as_u64() > change["clock"].as_u64()
                        && change["after"].as_array().unwrap().iter().any(|condition| {
                            (condition == "poison_mild" || condition == "poison_severe")
                                && later["after"]
                                    .as_array()
                                    .is_some_and(|values| !values.contains(condition))
                        })
                })
    });
    let pulses: Vec<_> = select!(events, kind = "poison_pulse")
        .filter(|pulse| {
            applications.iter().any(|change| {
                ["owner", "target", "action"]
                    .iter()
                    .all(|key| pulse[key] == change[key])
                    && change["before"]
                        .as_array()
                        .is_some_and(|values| !values.contains(&pulse["condition"]))
                    && change["after"]
                        .as_array()
                        .is_some_and(|values| values.contains(&pulse["condition"]))
            })
        })
        .cloned()
        .collect();
    validate_optional_poison_cadence(trace, events, &applications, &pulses)?;
    let poison_member = if pulses.is_empty() {
        None
    } else {
        Some(super::content_evidence::template_member(
            trace,
            trace.setup.text("common_effect_bank")?,
            73,
        )?)
    };
    for pulse in &pulses {
        ensure!(
            select!(
                events,
                kind = "declaration_started",
                owner = pulse["target"],
                bank = trace.setup["common_effect_bank"]
            )
            .filter(|event| event["member"].as_u64() == poison_member
                && ["clock", "presentation_clock"]
                    .iter()
                    .all(|key| event[key] == pulse[key]))
            .count()
                == 1,
            "poison pulse lacks its single feedback declaration"
        );
    }
    events.retain(|event| {
        !applications.contains(event)
            && !pulses.contains(event)
            && !pulses.iter().any(|pulse| {
                observes!(
                    event,
                    owner = pulse["target"],
                    bank = trace.setup["common_effect_bank"]
                ) && ["clock", "presentation_clock"]
                    .iter()
                    .all(|key| event[key] == pulse[key])
                    && (observes!(event, kind = "program_started", program = 44)
                        || event["kind"] == "declaration_started"
                            && event["member"].as_u64() == poison_member)
            })
    });
    Ok(())
}

// A grouped affliction is mandatory: each clean, living opponent receives one
// choice from every authored group. Only the choices are independently random.
fn authored_condition_groups(
    trace: &Trace,
    authored: &[Value],
    events: &[Value],
) -> Result<Vec<Value>> {
    let mut applications = Vec::new();
    for entry in authored
        .iter()
        .filter(|entry| entry[1].get("afflict_opponents").is_some())
    {
        let groups = entry[1]["afflict_opponents"].rows("groups")?;
        let actors = trace.setup.rows("actors")?;
        let owner = &trace.setup["owner"];
        let side = &select!(actors, actor = *owner)
            .next()
            .context("missing affliction owner")?["side"];
        let opponents: Vec<_> = actors
            .iter()
            .filter(|actor| &actor["side"] != side)
            .collect();
        // Existing ailments, immunity and pauses need their own state contract;
        // don't infer a missing group choice from an unobserved rejection/cure.
        if opponents.iter().any(|actor| {
            !actor["conditions"].as_array().is_some_and(Vec::is_empty)
                || !actor["actor"].as_u64().is_some_and(|id| {
                    trace.setup["damage_context"][id as usize]["blocked"]
                        .as_array()
                        .is_some_and(Vec::is_empty)
                })
        }) || trace.frames.windows(2).any(|pair| {
            ["combat_tick", "presentation_tick"].iter().any(|key| {
                pair[0][key].as_u64().and_then(|at| at.checked_add(1)) != pair[1][key].as_u64()
            })
        }) {
            continue;
        }
        let at = entry[0].as_u64().context("missing affliction clock")?;
        let Some(first) = trace.frames.first() else {
            continue;
        };
        let onset = first.uint("combat_tick")?;
        let Some(frame) = trace
            .frames
            .iter()
            .position(|frame| frame["combat_tick"] == onset + at)
        else {
            continue;
        };
        ensure!(frame > 0, "affliction lacks preceding recipient state");
        let start = select!(events, kind = "started", owner = *owner, clock = 0)
            .next()
            .context("affliction lacks action admission")?;
        for target in opponents {
            let hp = |frame: &Value| vital(frame, &target["actor"], "hp");
            let before = hp(&trace.frames[frame - 1]).context("missing affliction recipient HP")?;
            let after = hp(&trace.frames[frame]).context("missing affliction recipient HP")?;
            if before == 0 && after == 0 {
                continue;
            }
            ensure!(
                before > 0 && before == after,
                "affliction recipient lacks unchanged living HP"
            );
            let change = select!(
                events,
                kind = "condition_changed",
                owner = *owner,
                target = target["actor"],
                action = start["action"],
                clock = at
            )
            .filter(|event| {
                event["presentation_clock"].as_u64()
                    == trace.frames[frame]["presentation_tick"]
                        .as_u64()
                        .zip(first["presentation_tick"].as_u64())
                        .map(|(now, start)| now - start)
            })
            .only()
            .context("required grouped affliction is missing or duplicated")?;
            let choices = change.rows("after")?;
            ensure!(
                change["before"].as_array().is_some_and(Vec::is_empty)
                    && choices.len() == groups.len()
                    && groups
                        .iter()
                        .all(|group| group.as_array().is_some_and(|group| {
                            choices
                                .iter()
                                .filter(|choice| group.contains(choice))
                                .count()
                                == 1
                        }))
                    && choices.iter().all(|choice| groups
                        .iter()
                        .filter(|group| group
                            .as_array()
                            .is_some_and(|group| group.contains(choice)))
                        .count()
                        == 1),
                "affliction does not select exactly one condition from each authored group"
            );
            applications.push(change.clone());
        }
    }
    Ok(applications)
}

fn validate_optional_poison_cadence(
    trace: &Trace,
    events: &[Value],
    applications: &[Value],
    pulses: &[Value],
) -> Result<()> {
    let Some(first) = trace.frames.first() else {
        return Ok(());
    };
    let onset = first.uint("combat_tick")?;
    let end = trace.frames.last().unwrap()["combat_tick"]
        .as_u64()
        .context("missing poison end")?
        - onset;
    let active = |target: &Value, condition: &str, clock: u64| {
        select!(events, kind = "condition_changed", target = *target)
            .filter(|event| event["clock"].as_u64().is_some_and(|at| at <= clock))
            .max_by_key(|event| event["clock"].as_u64())
            .and_then(|event| event["after"].as_array())
            .is_some_and(|values| {
                values.iter().any(|value| value == condition)
                    && (condition == "poison_severe"
                        || !values.iter().any(|value| value == "poison_severe"))
            })
    };
    for change in applications {
        for condition in ["poison_mild", "poison_severe"] {
            if !change["after"]
                .as_array()
                .is_some_and(|values| values.iter().any(|value| value == condition))
                || change["before"]
                    .as_array()
                    .is_some_and(|values| values.iter().any(|value| value == condition))
            {
                continue;
            }
            let applied = change.uint("clock")?;
            for pulse in select!(pulses, target = change["target"], condition) {
                let elapsed = pulse
                    .uint("clock")?
                    .checked_sub(applied)
                    .context("poison precedes application")?;
                ensure!(
                    elapsed >= 31
                        && (elapsed - 31) % 30 == 0
                        && active(&pulse["target"], condition, applied + elapsed),
                    "poison pulse cadence or severity differs from its application"
                );
            }
            for clock in (applied + 31..=end).step_by(30) {
                if active(&change["target"], condition, clock) {
                    let hp = trace
                        .frames
                        .iter()
                        .find(|frame| frame["combat_tick"] == onset + clock - 1)
                        .and_then(|frame| vital(frame, &change["target"], "hp"))
                        .context("scheduled poison lacks its recipient HP observation")?;
                    if hp <= 1 {
                        continue;
                    }
                    ensure!(
                        select!(pulses, target = change["target"], condition, clock).count() == 1,
                        "active poison is missing its scheduled pulse"
                    );
                }
            }
        }
    }
    Ok(())
}

#[test]
fn optional_contact_conditions_keep_contacts_and_reject_unbound_changes() {
    let trace = Trace {
        case: "test".into(),
        setup: json!({"owner":0,"actors":[{"actor":0,"side":0},{"actor":1,"side":1}]}),
        frames: vec![],
        events: vec![],
        assessment: json!({}),
        incomplete_observations: vec![],
    };
    let authored =
        vec![json!([18,{"projectile":{"hit":{"condition":{"condition":"heavy","chance":50}}}}])];
    let events = vec![
        json!({"kind":"started","owner":0,"action":1,"clock":0}),
        json!({"kind":"projectile_started","owner":0,"action":1,"projectile":1,"clock":18}),
        json!({"kind":"hit","owner":0,"target":1,"action":1,"projectile":1,"clock":19,"presentation_clock":19,"hp_change":-10}),
        json!({"kind":"condition_changed","owner":0,"target":1,"action":1,"clock":19,"presentation_clock":19,"before":[],"after":["heavy"]}),
    ];
    let mut accepted = events.clone();
    optional_contact_conditions(&trace, &authored, &mut accepted).unwrap();
    assert_eq!(accepted, events[..3]);
    for (index, field, value) in [
        (1, "clock", json!(17)),
        (2, "hp_change", json!(0)),
        (3, "target", json!(0)),
        (3, "clock", json!(20)),
        (3, "after", json!(["weak"])),
        (3, "after", json!(["heavy", "weak"])),
    ] {
        let mut wrong = events.clone();
        wrong[index][field] = value;
        let before = wrong.clone();
        optional_contact_conditions(&trace, &authored, &mut wrong).unwrap();
        assert_eq!(wrong, before);
    }
    for chance in [0, 100] {
        let mut definition = authored.clone();
        definition[0][1]["projectile"]["hit"]["condition"]["chance"] = json!(chance);
        let mut strict = events.clone();
        optional_contact_conditions(&trace, &definition, &mut strict).unwrap();
        assert_eq!(strict, events);
    }
    let mut duplicate = events.clone();
    duplicate.push(events[3].clone());
    assert!(optional_contact_conditions(&trace, &authored, &mut duplicate).is_err());
}

#[test]
fn authored_condition_groups_require_each_recipient_and_choice() {
    let trace = Trace {
        case: "test".into(),
        setup: json!({"owner":0,"actors":[
            {"actor":0,"side":0,"conditions":[]},
            {"actor":1,"side":1,"conditions":[]}],
            "damage_context":[{"blocked":[]},{"blocked":[]}]}),
        frames: (0..=2)
            .map(|clock| {
                json!({"combat_tick":clock,"presentation_tick":clock,
            "actors":[{"actor":1,"hp":100}]})
            })
            .collect(),
        events: vec![],
        assessment: json!({}),
        incomplete_observations: vec![],
    };
    let authored = vec![json!([1,{"afflict_opponents":{"groups":[
        ["weak","heavy"],["attack_down","defense_down"]],"dispel":true}}])];
    let events = vec![
        json!({"kind":"started","owner":0,"action":1,"clock":0}),
        json!({"kind":"condition_changed","owner":0,"target":1,"action":1,
            "clock":1,"presentation_clock":1,"before":[],"after":["weak","attack_down"]}),
        json!({"kind":"program_started","owner":0,"program":7,"clock":1}),
    ];
    let mut accepted = events.clone();
    optional_contact_conditions(&trace, &authored, &mut accepted).unwrap();
    assert_eq!(accepted, vec![events[0].clone(), events[2].clone()]);
    for (field, value) in [
        ("target", json!(0)),
        ("owner", json!(1)),
        ("clock", json!(2)),
        ("after", json!(["weak"])),
        ("after", json!(["weak", "heavy"])),
        ("after", json!(["weak", "unknown"])),
    ] {
        let mut wrong = events.clone();
        wrong[1][field] = value;
        assert!(optional_contact_conditions(&trace, &authored, &mut wrong).is_err());
    }
    let mut missing = vec![events[0].clone(), events[2].clone()];
    assert!(optional_contact_conditions(&trace, &authored, &mut missing).is_err());
    let mut duplicate = events.clone();
    duplicate.push(events[1].clone());
    assert!(optional_contact_conditions(&trace, &authored, &mut duplicate).is_err());
}

#[test]
fn optional_poison_requires_every_scheduled_pulse() {
    let trace = Trace {
        case: "test".into(),
        setup: json!({}),
        frames: (0..=80)
            .map(|clock| json!({"combat_tick":clock,"actors":[{"actor":1,"hp":100}]}))
            .collect(),
        events: vec![],
        assessment: json!({}),
        incomplete_observations: vec![],
    };
    let applications = vec![
        json!({"kind":"condition_changed","owner":0,"target":1,"action":1,"clock":19,"before":[],"after":["poison_mild"]}),
    ];
    let pulses = vec![
        json!({"target":1,"condition":"poison_mild","clock":50}),
        json!({"target":1,"condition":"poison_mild","clock":80}),
    ];
    assert!(
        validate_optional_poison_cadence(&trace, &applications, &applications, &pulses).is_ok()
    );
    assert!(
        validate_optional_poison_cadence(&trace, &applications, &applications, &pulses[..1])
            .is_err()
    );
    let mut delayed = pulses.clone();
    delayed[0]["clock"] = json!(51);
    assert!(
        validate_optional_poison_cadence(&trace, &applications, &applications, &delayed).is_err()
    );
    let mut severe = applications.clone();
    severe[0]["after"] = json!(["poison_mild", "poison_severe"]);
    assert!(validate_optional_poison_cadence(&trace, &severe, &applications, &pulses).is_err());
}

fn validate_execution(trace: &Trace) -> Result<()> {
    ensure!(
        !trace.events.iter().any(|event| matches!(
            event["kind"].as_str(),
            Some("unattributed_hp_loss" | "unattributed_hp_gain")
        )),
        "unattributed HP change cannot establish a matched fixture"
    );
    for (case, kind) in [("party:5:135", "hp_drained"), ("party:5:136", "tp_drained")] {
        ensure!(
            trace.case != case || trace.events.iter().any(|event| event["kind"] == kind),
            "seal drain was not observed"
        );
    }
    let owner = trace.setup.uint("owner")?;
    let target = trace.setup.uint("target")?;
    let outcome = trace.assessment.text("outcome")?;
    let support_observation: Option<support::Observation> = trace.setup.optional("support")?;
    let stop = support_observation.is_some_and(|o| o.time_stop);
    let actors = trace.setup.rows("actors")?;
    for actor in actors {
        actor.rows("conditions")?;
        if stop {
            ensure!(
                actor["time_stop"] == 0,
                "time stop already active at admission"
            );
        }
    }
    let bindings = trace.setup["secondary_bodies"]
        .as_array()
        .map_or(&[][..], Vec::as_slice);
    let mut capture_observed = false;
    let last = trace.frames.last().context("missing admission frame")?;
    let owner_side = &trace.setup.actor(owner).context("missing support owner")?["side"];
    trace
        .setup
        .actor(target)
        .context("missing initial target")?;
    for (index, frame) in trace.frames.iter().enumerate() {
        let final_frame = index + 1 == trace.frames.len();
        frame.actor(owner).context("frame lost owner")?;
        let recipient = frame.actor(target).context("frame lost target")?;
        if outcome == "capture" {
            let capture = recipient.required("capture")?;
            if !capture.is_null() {
                ensure!(
                    capture.as_array().is_some_and(|link| link.len() == 2
                        && link[0] == owner
                        && link[1].is_boolean()),
                    "invalid capture ownership"
                );
                ensure!(!final_frame, "captured recipient was not released");
                capture_observed = true;
            }
        }
        for actor in frame.rows("actors")? {
            for field in ["actor", "side", "hp", "tp", "position", "heading"] {
                ensure!(!actor[field].is_null(), "unknown actor {field}");
            }
            if stop {
                let ticks = actor.uint("time_stop")?;
                ensure!(
                    ticks <= u64::from(u16::MAX) && (!final_frame || ticks == 0),
                    "time stop lacks observed countdown or complete thaw"
                );
            }
        }
        let models = frame.rows("models")?;
        ensure!(!models.is_empty(), "empty model observations");
        for model in models {
            model.number("actor")?;
            model.number("clip")?;
            if model["actor"] == owner {
                model.number("frame")?;
            }
        }
        let secondary = frame["secondary_models"]
            .as_array()
            .map_or(&[][..], Vec::as_slice);
        ensure!(
            secondary.len() == bindings.len(),
            "secondary controller count differs from its ready registration"
        );
        for (model, binding) in secondary.iter().zip(bindings) {
            ensure!(
                model["actor"] == binding["actor"],
                "secondary controller identity differs"
            );
            model.number("clip")?;
            model.number("frame")?;
            model.read::<bool>("visible")?;
        }
        frame.rows("projectiles")?;
        for effect in frame.rows("effect_models")? {
            effect_key(effect)?;
            effect.required("attachment")?;
            let world = effect["model"].rows("world")?;
            ensure!(
                world.len() == 12 && world.iter().all(Value::is_number),
                "missing effect model transform"
            );
        }
    }
    ensure!(
        outcome != "capture" || capture_observed,
        "selected action did not capture its recipient"
    );
    let started = trace
        .events_of("started")
        .find(|e| e["owner"] == owner)
        .context("no attributed action admission")?;
    let action = started.required("action")?;
    ensure!(!action.is_null(), "unknown admitted action");
    let scripted_defeat = trace.setup.get("self_defeat").is_some();
    let self_defeated = scripted_defeat
        || support_observation
            .is_some_and(|observation| observation.terminal == support::Terminal::SelfDefeated);
    if self_defeated {
        ensure!(
            outcome == "support" || scripted_defeat && outcome == "attack",
            "self-defeat terminal requires an authored attack or support action"
        );
        ensure!(
            trace
                .events_of("self_defeated")
                .any(|event| event["owner"] == owner && &event["action"] == action),
            "action did not reach its observed self-defeated terminal"
        );
        ensure!(
            scripted_defeat
                || trace.events_of("self_cost").any(|event| observes!(
                    event,
                    owner,
                    target = owner
                ) && &event["action"] == action
                    && event["amount"].as_u64().is_some_and(|amount| amount > 0)),
            "self-defeated support action lacks an attributed caster cost"
        );
        ensure!(
            last.rows("actors")?
                .iter()
                .any(|actor| actor["actor"] == owner
                    && if scripted_defeat {
                        actor["defeated"] == true
                    } else {
                        actor["hp"] == 0
                    }),
            "self-defeated actor did not remain defeated through cleanup"
        );
    } else if outcome != "departure" {
        ensure!(
            trace
                .events_of("recovery_started")
                .any(|event| &event["action"] == action),
            "admitted action never recovered"
        );
        ensure!(
            trace
                .events_of("returned")
                .any(|event| event["owner"] == owner),
            "actor never returned after recovery"
        );
    }
    let mut observed_outcome = capture_observed
        || (scripted_defeat && trace.setup["self_defeat"]["terminal_only"] == true)
        || (outcome == "movement" && moved_during_action(trace)?)
        || (outcome == "presentation" && presented_during_action(trace)?);
    for event in &trace.events {
        event.event_clock()?;
        match event["kind"].as_str() {
            Some(kind @ ("program_started" | "declaration_started")) => {
                ensure!(!event.text("bank")?.is_empty(), "empty bank for {kind}");
                event.uint(if kind == "program_started" {
                    "program"
                } else {
                    "member"
                })?;
            }
            Some("projectile_started") => {
                let id = event.required("projectile")?;
                ensure!(
                    trace
                        .events_of("projectile_expired")
                        .any(|end| &end["projectile"] == id),
                    "gameplay projectile never retired"
                );
            }
            _ => {}
        }
        let support_recipient = support_observation.is_some()
            && actors
                .iter()
                .any(|actor| actor["actor"] == event["target"] && &actor["side"] == owner_side);
        let stopped_opponent = stop
            && event["kind"] == "time_stop_started"
            && actors
                .iter()
                .any(|actor| actor["actor"] == event["target"] && &actor["side"] != owner_side);
        let attributed = event["owner"] == owner
            && (outcome == "departure"
                || support_recipient
                || stopped_opponent
                || event["target"] == target)
            && &event["action"] == action
            && event.get("invocation") == started.get("invocation");
        observed_outcome |= attributed
            && match outcome {
                "attack" | "aerial" => {
                    event["kind"] == "hit" && event["hp_change"].as_i64().is_some_and(|hp| hp < 0)
                        || owned_harmful_condition(event, &trace.setup, action)?
                }
                "support" => support::beneficial(event)?,
                "revival" => event["kind"] == "revived",
                "counter" => event["kind"] == "countered" || event["kind"] == "guarded",
                "departure" => event["kind"] == "departed",
                _ => false,
            };
    }
    ensure!(
        observed_outcome,
        "intended {outcome} outcome was not observed"
    );
    Ok(())
}

pub(super) fn presented_during_action(trace: &Trace) -> Result<bool> {
    let expected = trace.setup.required("presentation")?;
    let poses = expected.rows("poses")?;
    let effects = expected.rows("effects")?;
    ensure!(
        !poses.is_empty() || !effects.is_empty() || expected["retained_pose"] == true,
        "empty authored presentation"
    );
    let owner = trace.setup.required("owner")?;
    if expected["retained_pose"] == true {
        let ready = trace
            .setup
            .rows("ready_models")?
            .iter()
            .find(|model| &model["actor"] == owner)
            .context("missing retained ready motion")?;
        let mut first = None;
        let mut advanced = false;
        for frame in trace
            .frames
            .iter()
            .filter(|frame| frame["action_age"].is_u64())
        {
            let model = frame
                .rows("models")?
                .iter()
                .find(|model| &model["actor"] == owner)
                .context("missing retained body motion")?;
            if model["clip"] != ready["clip"] {
                return Ok(false);
            }
            let value = model.number("frame")?;
            advanced |= first.is_some_and(|prior| prior != value);
            first.get_or_insert(value);
        }
        if !advanced {
            return Ok(false);
        }
    }
    for pose in poses {
        let field = if pose["first_bone"].is_null() {
            "models"
        } else {
            "partial_models"
        };
        let mut first = None;
        let mut advanced = false;
        for frame in &trace.frames {
            if !frame["action_age"].is_u64() {
                continue;
            }
            for model in frame.rows(field)? {
                if &model["actor"] == owner
                    && observes!(model, clip = pose["clip"], first_bone = pose["first_bone"])
                {
                    let value = model.number("frame")?;
                    advanced |= first.is_some_and(|prior| prior != value);
                    first.get_or_insert(value);
                }
            }
        }
        if !advanced {
            return Ok(false);
        }
    }
    Ok(effects.iter().all(|effect| {
        trace.events.iter().any(|event| {
            event["kind"] == "program_started"
                && &event["owner"] == owner
                && &event["program"] == effect
        })
    }))
}

pub(super) fn moved_during_action(trace: &Trace) -> Result<bool> {
    let owner: usize = serde_json::from_value(trace.setup["owner"].clone())?;
    let initial: [f32; 3] =
        serde_json::from_value(trace.setup["actors"][owner]["position"].clone())?;
    for frame in &trace.frames {
        if frame["action_age"].as_u64().is_some() {
            let position: [f32; 3] =
                serde_json::from_value(frame["actors"][owner]["position"].clone())?;
            if position != initial {
                return Ok(true);
            }
        }
    }
    Ok(false)
}

pub(super) fn owned_harmful_condition(
    event: &Value,
    setup: &Value,
    action: &Value,
) -> Result<bool> {
    let owner = setup["owner"].as_u64();
    let target = setup["target"].as_u64();
    if event["kind"] != "condition_changed"
        || owner.is_none()
        || target.is_none()
        || event["owner"].as_u64() != owner
        || event["target"].as_u64() != target
        || !action.is_u64()
        || &event["action"] != action
    {
        return Ok(false);
    }
    let actors = setup.rows("actors")?;
    let side = |id| {
        actors
            .iter()
            .find(|actor| actor["actor"].as_u64() == id)
            .and_then(|actor| actor["side"].as_u64())
    };
    if !side(owner)
        .zip(side(target))
        .is_some_and(|(owner, target)| owner != target)
    {
        return Ok(false);
    }
    let before: ConditionSet = serde_json::from_value(event["before"].clone())?;
    let after: ConditionSet = serde_json::from_value(event["after"].clone())?;
    Ok(after.without(before).intersects(
        PHYSICAL_AILMENTS
            .union(MAGICAL_AILMENTS)
            .union(ConditionSet::of(&[Condition::RecoveryDown])),
    ))
}

pub(super) fn equal(source: &Value, native: &Value, path: &str) -> Result<()> {
    let heading = path == "heading" || path.ends_with(".heading");
    let actor_position = path.contains(".actors[")
        && [".position[0]", ".position[1]", ".position[2]"]
            .iter()
            .any(|suffix| path.ends_with(suffix));
    match (source, native) {
        (Value::Object(source), Value::Object(native)) => {
            ensure!(
                source.keys().eq(native.keys()),
                "{path}: observation fields differ"
            );
            for (key, value) in source {
                equal(value, &native[key], &format!("{path}.{key}"))?;
            }
        }
        (Value::Array(source), Value::Array(native)) => {
            ensure!(
                source.len() == native.len(),
                "{path}: count differs {} / {}",
                source.len(),
                native.len()
            );
            for (index, (source, native)) in source.iter().zip(native).enumerate() {
                equal(source, native, &format!("{path}[{index}]"))?;
            }
        }
        (Value::Number(source), Value::Number(native))
            if source.is_f64() || native.is_f64() || heading =>
        {
            // Portable direction arithmetic can accumulate sub-unit recoil drift.
            // Keep animation, heading, contact clocks and other quantities strict.
            let mut difference = (source.as_f64().context("invalid source number")?
                - native.as_f64().context("invalid native number")?)
            .abs();
            if heading {
                // Heading is a direction in degrees, independent of complete turns.
                difference = difference.rem_euclid(360.);
                difference = difference.min(360. - difference);
            }
            let tolerance = if actor_position { 0.25 } else { 0.01 };
            ensure!(difference <= tolerance, "{path}: {source} != {native}");
        }
        _ => ensure!(source == native, "{path}: {source} != {native}"),
    }
    Ok(())
}

fn sample_attack() -> Trace {
    Trace {
        case: "party:2:35".into(),
        setup: json!({"formation":2,"arena":13,"owner":0,"target":1,"common_effect_bank":"common","actors":[{"actor":0,"side":0,"conditions":[]},{"actor":1,"side":1,"conditions":[]}]}),
        frames: vec![
            json!({"presentation_tick":10,"combat_tick":4,"action_age":0,
            "actors":[{"actor":0,"side":0,"hp":50,"tp":10,"position":[0.,0.,0.],"heading":90.},
                {"actor":1,"side":1,"hp":40,"tp":10,"position":[100.,0.,0.],"heading":270.}],
            "models":[{"actor":0,"clip":1,"frame":0.,"world":[1.,0.,0.,0.,0.,1.,0.,0.,0.,0.,1.,0.]}],
            "effect_models":[{"owner":0,"bank":"techniques","member":47,"ordinal":1,
                "model":{"clip":null,"frame":null,"world":[1.,0.,0.,0.,0.,1.,0.,0.,0.,0.,1.,0.]},"attachment":null}],
            "projectiles":[],"particles":[]}),
        ],
        events: vec![
            json!({"kind":"started","owner":0,"action":1,"clock":0,"presentation_clock":0}),
            json!({"kind":"program_started","owner":0,"bank":"techniques","program":30,"clock":0,"presentation_clock":0}),
            json!({"kind":"declaration_started","owner":0,"bank":"techniques","member":47,"clock":0,"presentation_clock":0}),
            json!({"kind":"hit","owner":0,"target":1,"projectile":null,"action":1,"hp_change":-10,"damage_range":[8,18],"damage_branches":{"ordinary":[8,12],"critical":[15,18]},"critical":false,"clock":0,"presentation_clock":0}),
            json!({"kind":"recovery_started","owner":0,"action":1,"clock":0,"presentation_clock":0}),
            json!({"kind":"returned","owner":0,"clock":0,"presentation_clock":0}),
        ],
        assessment: json!({"outcome":"attack"}),
        incomplete_observations: vec![],
    }
}

/// Update both independently reported copies of the transform. This tests
/// the trajectory comparison, avoiding an earlier particle identity failure.
fn set_transform(frame: &mut Value, model: usize, cell: usize, number: f64) {
    frame["effect_models"][model]["model"]["world"][cell] = json!(number);
    frame["particles"][model]["model"] = frame["effect_models"][model]["model"].clone();
}

fn scale_column(model: &mut Value, column: usize, factor: f64) {
    for row in 0..3 {
        let value = &mut model["model"]["world"][row * 4 + column];
        *value = json!(value.as_f64().unwrap() * factor);
    }
}

fn effect_frame(tick: usize) -> Value {
    let mut frame = sample_attack().frames.remove(0);
    frame["combat_tick"] = json!(4 + tick);
    frame["presentation_tick"] = json!(10 + tick);
    frame["effect_models"] = json!([]);
    frame
}

#[test]
fn incomplete_empty_and_wrong_effect_observations_cannot_pass() {
    let fixture = sample_attack();
    equivalent(&fixture, &fixture).unwrap();
    rejects!(
        fixture,
        source,
        equivalent(&source, &fixture),
        source
            .incomplete_observations
            .push("effect identity unavailable".into()),
        source.frames.clear(),
    );
    rejects!(
        fixture,
        invalid,
        equivalent(&invalid, &invalid),
        invalid.events.truncate(1),
        invalid.frames[0]["actors"] = json!([]),
    );
    rejects!(
        fixture,
        native,
        equivalent(&fixture, &native),
        native.events[2]["member"] = json!(46),
        native.events.remove(2),
        native.frames[0]["actors"][0]["position"][0] = json!(6.0),
        native.frames[0]["models"][0]["clip"] = json!(2),
    );
    let mut secondary = sample_attack();
    secondary.setup["secondary_bodies"] = json!([{"actor":1}]);
    secondary.frames[0]["secondary_models"] =
        json!([{"actor":1,"clip":36,"frame":13.,"visible":true}]);
    assert!(equivalent(&secondary, &secondary).is_ok());
    rejects!(
        secondary,
        native,
        equivalent(&secondary, &native),
        native.frames[0]["secondary_models"][0]["clip"] = json!(37),
        native.frames[0]["secondary_models"][0]["frame"] = json!(14.),
        native.frames[0]["secondary_models"][0]["visible"] = json!(false),
    );
    secondary.frames[0]["secondary_models"] = json!([]);
    assert!(equivalent(&secondary, &secondary).is_err());
    let mut lingering = sample_attack();
    lingering.frames[0]["particles"] = json!([{"member":30}]);
    assert!(equivalent(&sample_attack(), &lingering).is_err());
    assert!(equivalent(&lingering, &lingering).is_err());
    let mut hidden = sample_attack();
    hidden.setup["ready_models"] = json!([{"actor":2,"defeated_hidden":true}]);
    hidden.setup["ready_model_observations"] = json!([{"actor":2,"source_slot":5,"status":6}]);
    hidden.setup["initial_battle"] = json!({"actors":[{}, {},
        {"slot":5,"side":1,"hp":0,"action":[18,0,0,0,16,0,0,0]}]});
    hidden.frames[0]["actors"]
        .as_array_mut()
        .unwrap()
        .push(json!({"actor":2,"side":1,"hp":0,"tp":0,"position":[200.,0.,0.],"heading":0.}));
    hidden.frames[0]["models"].as_array_mut().unwrap().push(
        json!({"actor":2,"clip":0,"frame":2.5,"world":[1.,0.,0.,200.,0.,1.,0.,0.,0.,0.,1.,0.]}),
    );
    let mut hidden_native: Trace = hidden.clone();
    hidden_native.frames[0]["models"][1]["clip"] = json!(3);
    equivalent(&hidden, &hidden_native).expect("proved invisible defeated fixture pose");
    hidden.setup["ready_model_observations"][0]["status"] = json!(2);
    assert!(equivalent(&hidden, &hidden_native).is_err());
    hidden.setup["ready_model_observations"][0]["status"] = json!(6);
    rejects!(
        hidden_native,
        wrong,
        equivalent(&hidden, &wrong),
        wrong.frames[0]["actors"][2]["hp"] = json!(1),
        wrong.frames[0]["actors"][2]["position"][0] = json!(210.),
        wrong.frames[0]["models"].as_array_mut().unwrap().pop(),
    );
    for failure in [
        "execution_or_cleanup_not_completed_within_source_window",
        "selected_action_did_not_damage_an_opponent",
        "departure_prerequisite_not_reproduced",
        "observed_cast_replacement_not_reproduced",
    ] {
        let mut failed = sample_attack();
        failed.assessment["execution_failures"] = json!([failure]);
        assert!(failed.incomplete_observations.is_empty());
        let error = equivalent(&sample_attack(), &failed)
            .unwrap_err()
            .to_string();
        assert!(error.contains("native execution differs") && error.contains(failure));
        assert!(equivalent(&failed, &failed).is_err());
    }
}

#[test]
fn retained_poses_time_stops_and_defeats_require_observed_transitions() {
    let mut retained = sample_attack();
    retained.setup["presentation"] = json!({"poses":[],"effects":[],"retained_pose":true});
    retained.setup["ready_models"] = json!([{"actor":0,"clip":1}]);
    assert!(!presented_during_action(&retained).unwrap());
    let mut advanced = retained.frames[0].clone();
    advanced["models"][0]["frame"] = json!(1.);
    retained.frames.push(advanced);
    assert!(presented_during_action(&retained).unwrap());
    retained.frames[1]["models"][0]["clip"] = json!(2);
    assert!(!presented_during_action(&retained).unwrap());
    let mut stopped = sample_attack();
    stopped.assessment["outcome"] = json!("support");
    stopped.setup["support"] = json!({"terminal":"returned","time_stop":true});
    for actor in stopped.setup["actors"].as_array_mut().unwrap() {
        actor["time_stop"] = json!(0);
    }
    for actor in stopped.frames[0]["actors"].as_array_mut().unwrap() {
        actor["time_stop"] = json!(0);
    }
    let mut thawed = stopped.frames[0].clone();
    thawed["presentation_tick"] = json!(11);
    thawed["combat_tick"] = json!(5);
    stopped.frames[0]["actors"][1]["time_stop"] = json!(1);
    stopped.frames.push(thawed);
    stopped.events.retain(|event| event["kind"] != "hit");
    stopped
        .events
        .push(json!({"kind":"time_stop_started","owner":0,"target":1,
        "action":1,"ticks":1,"clock":0,"presentation_clock":0}));
    assert!(equivalent(&stopped, &stopped).is_ok());
    let thawed = stopped.frames.pop().unwrap();
    assert!(equivalent(&stopped, &stopped).is_err());
    stopped.frames.push(thawed);
    let mut wrong_countdown: Trace = stopped.clone();
    wrong_countdown.frames[0]["actors"][1]["time_stop"] = json!(2);
    assert!(equivalent(&stopped, &wrong_countdown).is_err());
    let mut defeated = sample_attack();
    defeated.setup["self_defeat"] = json!({"retain_body":false});
    defeated.frames[0]["actors"][0]["defeated"] = json!(true);
    defeated
        .events
        .retain(|event| event["kind"] != "returned" && event["kind"] != "recovery_started");
    defeated.events.push(
        json!({"kind":"self_defeated","owner":0,"action":1,"clock":0,"presentation_clock":0}),
    );
    assert!(equivalent(&defeated, &defeated).is_ok());
    defeated.events.retain(|event| event["kind"] != "hit");
    assert!(equivalent(&defeated, &defeated).is_err());
    defeated.setup["self_defeat"]["terminal_only"] = json!(true);
    assert!(equivalent(&defeated, &defeated).is_ok());
    defeated.frames[0]["actors"][0]["defeated"] = json!(false);
    assert!(equivalent(&defeated, &defeated).is_err());
    defeated.frames[0]["actors"][0]["defeated"] = json!(true);
    defeated
        .events
        .retain(|event| event["kind"] != "self_defeated");
    assert!(equivalent(&defeated, &defeated).is_err());
    let mut attached = sample_attack();
    let first = attached.frames[0]["effect_models"][0].clone();
    attached.frames[0]["effect_models"] = json!([first, first]);
    for (index, model) in attached.frames[0]["effect_models"]
        .as_array_mut()
        .unwrap()
        .iter_mut()
        .enumerate()
    {
        model["ordinal"] = json!(index + 1);
        model["attachment"] = json!({"kind":"center", "actor":index});
        model["model"]["world"][3] = json!(index * 100);
    }
    let mut later = attached.frames[0].clone();
    later["presentation_tick"] = json!(11);
    later["combat_tick"] = json!(5);
    attached.frames.push(later);
    let mut reordered = attached.clone();
    for frame in &mut reordered.frames {
        for model in frame["effect_models"].as_array_mut().unwrap() {
            model["ordinal"] = json!(3 - model["ordinal"].as_u64().unwrap());
        }
        frame["effect_models"].as_array_mut().unwrap().reverse();
    }
    assert!(equivalent(&attached, &reordered).is_ok());
    reordered.frames[1]["effect_models"][0]["attachment"]["actor"] = json!(0);
    assert!(equivalent(&attached, &reordered).is_err());
    reordered.frames[1]["effect_models"][0]["attachment"]["actor"] = json!(1);
    reordered.frames[1]["effect_models"][0]["model"]["world"][3] = json!(101.);
    assert!(equivalent(&attached, &reordered).is_err());
    reordered.frames[1]["effect_models"]
        .as_array_mut()
        .unwrap()
        .remove(0);
    assert!(equivalent(&attached, &reordered).is_err());
}

#[test]
fn baseline_particles_obey_the_registered_scheduler() {
    let mut recurring = sample_attack();
    let bank = "0".repeat(64);
    recurring.events[1]["bank"] = json!(bank);
    recurring.setup["initial_battle"] = json!({"presentation_tick":0});
    recurring.setup["ready_ambient_effect"] =
        json!({"bank":bank,"program":30,"interval":9,"counter":0,"program_end":8});
    recurring.setup["effect_baseline"] = json!([{
        "owner":0,"bank":bank,"program":30,"member":47,"lifetime":17,"interval":9,
        "observed_starts":[1,10],"scenery":{"program_end":8,"spawn_offsets":[0]}
    }]);
    assert!(equivalent(&recurring, &recurring).is_ok());
    let baseline: Vec<Baseline> =
        serde_json::from_value(recurring.setup["effect_baseline"].clone()).unwrap();
    let mut active = sample_attack();
    active.setup["initial_battle"] = recurring.setup["initial_battle"].clone();
    active.setup["ready_passive_effects"] =
        json!([{"actor":0,"program":30,"interval":9,"counter":0}]);
    let mut active_baseline = recurring.setup["effect_baseline"][0].clone();
    active_baseline["scenery"] = Value::Null;
    active_baseline["scheduler"] =
        json!({"program_end":8,"observed_start_age":2,"spawn_offsets":[0]});
    let active_baseline: Baseline = serde_json::from_value(active_baseline).unwrap();
    active.frames[0]["presentation_tick"] = json!(14);
    active.frames[0]["programs"] = json!([{"owner":0,"bank":bank,"program":30,"age":6}]);
    assert!(baseline_active_at_start(&active_baseline, &active));
    active.frames[0]["programs"][0]["age"] = json!(5);
    assert!(!baseline_active_at_start(&active_baseline, &active));
    active.frames[0]["programs"][0]["age"] = json!(6);
    active.setup["ready_passive_effects"][0]["counter"] = json!(1);
    assert!(!baseline_active_at_start(&active_baseline, &active));
    active.setup["ready_passive_effects"][0]["counter"] = json!(0);
    active.setup["ready_ambient_effect"] = recurring.setup["ready_ambient_effect"].clone();
    active.frames[0]["programs"][0]["age"] = json!(5);
    assert!(baseline_active_at_start(&baseline[0], &active));
    active.frames[0]["programs"][0]["age"] = json!(6);
    assert!(!baseline_active_at_start(&baseline[0], &active));
    active.frames[0]["programs"] = json!([]);
    assert!(!baseline_active_at_start(&active_baseline, &active));
    let mut pending = json!({"presentation_tick":15,
        "programs":[{"owner":0,"bank":bank,"program":30,"age":1}],
        "particles":[{"owner":0,"bank":bank,"member":47,"age":0,"initialized":false}]});
    assert!(baseline_particles(&pending, &baseline, true).is_ok());
    let mut modeled = pending.clone();
    modeled["particles"][0]["initialized"] = json!(true);
    modeled["particles"][0]["model"] = recurring.frames[0]["effect_models"][0]["model"].clone();
    modeled["effect_models"] = json!([{
        "owner":0,"bank":bank,"member":47,"model":modeled["particles"][0]["model"]
    }]);
    assert!(baseline_particles(&modeled, &baseline, true).is_ok());
    modeled["effect_models"][0]["model"]["world"][3] = json!(101.);
    assert!(baseline_particles(&modeled, &baseline, true).is_err());
    modeled["effect_models"] = json!([]);
    assert!(baseline_particles(&modeled, &baseline, true).is_err());
    pending["programs"][0]["age"] = json!(2);
    assert!(baseline_particles(&pending, &baseline, true).is_err());
    pending["programs"] = json!([]);
    assert!(baseline_particles(&pending, &baseline, true).is_err());
    let mut passive = recurring.setup["effect_baseline"].clone();
    passive[0]["scenery"] = Value::Null;
    passive[0]["scheduler"] = json!({"program_end":0,"observed_start_age":0,"spawn_offsets":[0]});
    let passive: Vec<Baseline> = serde_json::from_value(passive).unwrap();
    pending["programs"] = json!([{"owner":0,"bank":bank,"program":30,"age":0}]);
    assert!(baseline_particles(&pending, &passive, true).is_ok());
    pending["programs"][0]["age"] = json!(1);
    assert!(baseline_particles(&pending, &passive, true).is_err());
    pending["programs"][0]["age"] = json!(0);
    let duplicate = pending["particles"][0].clone();
    pending["particles"].as_array_mut().unwrap().push(duplicate);
    assert!(baseline_particles(&pending, &passive, true).is_err());
    let mut finite = recurring.setup["effect_baseline"].clone();
    finite[0]["scenery"] = Value::Null;
    finite[0]["scheduler"] = json!({"program_end":2,"observed_start_age":2,
        "spawn_offsets":[0,1],"pending_ages":[1,3]});
    let finite: Vec<Baseline> = serde_json::from_value(finite).unwrap();
    pending["particles"].as_array_mut().unwrap().truncate(1);
    for age in [1, 3] {
        pending["programs"][0]["age"] = json!(age);
        assert!(baseline_particles(&pending, &finite, true).is_ok());
    }
    pending["programs"][0]["age"] = json!(2);
    assert!(baseline_particles(&pending, &finite, true).is_err());
    pending["programs"][0]["age"] = json!(1);
    let duplicate = pending["particles"][0].clone();
    pending["particles"].as_array_mut().unwrap().push(duplicate);
    assert!(baseline_particles(&pending, &finite, true).is_err());
    for (field, value) in [("counter", json!(1)), ("interval", json!(8))] {
        let before = recurring.setup["ready_ambient_effect"][field].clone();
        recurring.setup["ready_ambient_effect"][field] = value;
        assert!(equivalent(&recurring, &recurring).is_err());
        recurring.setup["ready_ambient_effect"][field] = before;
    }
    recurring.setup["effect_baseline"][0]["observed_starts"] = json!([10]);
    assert!(equivalent(&recurring, &recurring).is_err());
    recurring.setup["effect_baseline"][0]["observed_starts"] = json!([1, 10]);
    recurring.setup["ready_ambient_effect"]["program_end"] = json!(18);
    recurring.setup["effect_baseline"][0]["scenery"] =
        json!({"program_end":18,"spawn_offsets":[0,0,10]});
    assert!(equivalent(&recurring, &recurring).is_ok());
    recurring.setup["effect_baseline"][0]["scenery"]["spawn_offsets"] = json!([0, 19]);
    assert!(equivalent(&recurring, &recurring).is_err());
    recurring.setup["effect_baseline"][0]["scenery"] = Value::Null;
    assert!(equivalent(&recurring, &recurring).is_err());
}

#[test]
fn direction_tolerance_and_immediate_programs_are_selective() {
    for (source_heading, native_heading) in [
        (json!(-183.0248566), json!(176.9751587)),
        (json!(-180), json!(180)),
        (json!(90.), json!(810.)),
        (json!(359.996), json!(0.004)),
    ] {
        let mut source = sample_attack();
        let mut native = sample_attack();
        source.frames[0]["actors"][0]["heading"] = source_heading;
        native.frames[0]["actors"][0]["heading"] = native_heading.clone();
        assert!(equivalent(&source, &native).is_ok());
        assert!(equivalent(&native, &source).is_ok());
        native.frames[0]["actors"][0]["heading"] = json!(native_heading.as_f64().unwrap() + 0.02);
        assert!(equivalent(&source, &native).is_err());
    }
    let mut wrong_position = sample_attack();
    wrong_position.frames[0]["actors"][0]["position"][0] = json!(0.2);
    assert!(equivalent(&sample_attack(), &wrong_position).is_ok());
    wrong_position.frames[0]["actors"][0]["position"][0] = json!(1.);
    assert!(equivalent(&sample_attack(), &wrong_position).is_err());
    wrong_position.frames[0]["actors"][0]["position"][0] = json!(360.);
    assert!(equivalent(&sample_attack(), &wrong_position).is_err());
    let mut wrong_world = sample_attack();
    wrong_world.frames[0]["effect_models"][0]["model"]["world"][0] = json!(361.);
    assert!(equivalent(&sample_attack(), &wrong_world).is_err());
    let mut empty_program = sample_attack();
    let empty_bank = "a".repeat(64);
    empty_program
        .events
        .push(json!({"kind":"program_started","owner":0,
        "bank":empty_bank,"program":1,"clock":0,"presentation_clock":0}));
    assert!(equivalent(&empty_program, &sample_attack()).is_err());
    empty_program.setup["immediate_end_programs"] = json!([{
        "bank":empty_bank,"program":1,"first_command":[0,0,254,0,0,0]
    }]);
    assert!(equivalent(&empty_program, &sample_attack()).is_ok());
    assert!(equivalent(&empty_program, &empty_program).is_ok());
    for (field, value) in [
        ("bank", json!("unknown")),
        ("program", json!(2)),
        ("program", json!("1")),
        ("first_command", json!([0, 1, 254, 0, 0, 0])),
        ("first_command", json!([0, 0, 0, 0, 0, 0])),
        ("first_command", Value::Null),
    ] {
        let mut malformed = empty_program.clone();
        malformed.setup["immediate_end_programs"][0][field] = value;
        assert!(equivalent(&malformed, &sample_attack()).is_err());
    }
    let mut emission = sample_attack();
    emission
        .events
        .push(json!({"kind":"declaration_started","owner":0,
        "bank":empty_bank,"program":1,"member":1,"clock":0,"presentation_clock":0}));
    assert!(equivalent(&empty_program, &emission).is_err());
}

#[test]
fn recorded_draws_require_exact_source_identity_and_distribution() {
    use super::random_inputs::qualify;
    let mut observed_inputs = sample_attack();
    observed_inputs.setup["contact_stun"] = json!([{"clock":8,"target":1,"stunned":true}]);
    observed_inputs.events.extend([
        json!({"kind":"projectile_started","owner":0,"target":1,"action":1,"projectile":1,"presentation_clock":7}),
        json!({"kind":"hit","owner":0,"target":1,"action":1,"projectile":1,"presentation_clock":8}),
    ]);
    let mut proof = json!({
        "input_types":{"scatter_return":"signed_i16_remainder","stun_return":"unsigned_u16_modulo_100",
            "scatter":{"position_range":4,"position_step":35.,"lateral_range":40,"lateral_step":0.1}},
        "launches":[{"clock":7,"owner":0,"target":1,"action":1,"projectile":1,"values":[55693,23658,13173]}],
        "contacts":[{"clock":8,"owner":0,"target":1,"action":1,"projectile":1,"stun_value":3403}],
        "contact_stun":observed_inputs.setup["contact_stun"]
    });
    proof["launches"][0]["matching_source_triples"] = json!(1);
    proof["launches"][0]["signed_remainders"] = json!([-3, 2, 13]);
    proof["contacts"][0]["effective_chance"] = json!(10);
    proof["contacts"][0]["stun_remainder"] = json!(3);
    assert!(qualify(&observed_inputs, &proof).is_ok());
    // Change one field at a time so each check rejects its own counterexample.
    let check = |proof: Value, rows: &str, invalid: Value| {
        qualify(&observed_inputs, &proof).unwrap();
        for (field, value) in invalid.as_object().unwrap() {
            let mut wrong = proof.clone();
            wrong[rows][0][field] = value.clone();
            assert!(qualify(&observed_inputs, &wrong).is_err(), "{rows}.{field}");
        }
    };
    let mut critical_proof = proof.clone();
    critical_proof["input_types"]["critical_chance_return"] = json!("unsigned_u16_modulo_4");
    critical_proof["input_types"]["critical_return"] = json!("unsigned_u16_modulo_100");
    critical_proof["critical_draws"] = json!([{
        "clock":8,"owner":0,"target":1,"action":1,"projectile":1,
        "chance_value":58405,"value":3204
    }]);
    check(
        critical_proof,
        "critical_draws",
        json!({
            "clock":7, "target":0, "chance_value":65536, "value":null
        }),
    );
    let mut ailment_proof = proof.clone();
    ailment_proof["input_types"]["ailment_return"] = json!("unsigned_u16_modulo_100");
    ailment_proof["ailment_draws"] = json!([{
        "clock":8,"owner":0,"target":1,"action":1,"projectile":1,
        "condition":{"condition":"curse","chance":50,"value":0},
        "resistance":false,"value":4343,"remainder":43
    }]);
    check(
        ailment_proof,
        "ailment_draws",
        json!({
            "clock":7, "remainder":42, "resistance":"false", "value":65536
        }),
    );
    let mut seal_proof = proof.clone();
    seal_proof["input_types"]["seal_return"] = json!("unsigned_u16_reverse_percentile");
    seal_proof["seal_draws"] = json!([{
        "clock":9,"contact_clock":8,"owner":0,"target":1,"action":1,"projectile":1,
        "condition":"defense_down","chance_percent":27,"value":6488,"remainder":88,"percentile":11
    }]);
    check(
        seal_proof,
        "seal_draws",
        json!({
            "clock":10, "contact_clock":7, "percentile":12, "target":0
        }),
    );
    let mut ring_proof = proof.clone();
    ring_proof["launches"] = json!([]);
    ring_proof["input_types"]["hammer_ring_return"] = json!("signed_i16_remainder");
    ring_proof["hammer_ring_launches"] = json!([{
        "clock":7,"owner":0,"target":1,"action":1,"projectile":1,"ring_index":2,
        "values":[44012,6446,53151],"signed_remainders":[-24,46,-35],"matching_source_triples":1,
        "distribution":{"count":10,"angle_step":0.6,"speed":4.,"speed_jitter":0.05,
            "lift":7.,"lift_jitter":0.1,"jitter_range":50}
    }]);
    check(
        ring_proof,
        "hammer_ring_launches",
        json!({
            "ring_index":10, "values":[44012,6446,65536],
            "signed_remainders":[-24,46,35], "clock":8
        }),
    );
    let mut velocity_proof = proof.clone();
    velocity_proof["launches"] = json!([]);
    velocity_proof["input_types"]["velocity_jitter_return"] = json!("signed_i16_remainder");
    velocity_proof["velocity_launches"] = json!([{
        "clock":7,"owner":0,"target":1,"action":1,"projectile":1,
        "axis":1,"amplitude":2.,"value":33995,"steps":20,"scale":0.1,
        "signed_remainder":-1,"matching_source_values":1
    }]);
    check(
        velocity_proof,
        "velocity_launches",
        json!({
            "axis":3, "value":65536, "amplitude":0.5, "steps":19, "clock":8
        }),
    );
    for (kind, field) in [
        ("launches", "values"),
        ("contacts", "stun_value"),
        ("contacts", "clock"),
        ("contacts", "target"),
    ] {
        let mut wrong = proof.clone();
        wrong[kind][0][field] = json!(99);
        assert!(qualify(&observed_inputs, &wrong).is_err());
    }
    rejects!(
        proof,
        invalid,
        qualify(&observed_inputs, &invalid),
        invalid["contacts"][0]["stun_value"] = json!(65536),
        invalid["input_types"]["scatter"]["position_range"] = json!(5),
        invalid["contacts"].as_array_mut().unwrap().clear(),
    );
    let mut protected = observed_inputs.clone();
    protected.setup["contact_stun"]
        .as_array_mut()
        .unwrap()
        .push(json!({"clock":0,"target":1,"stunned":false}));
    let mut protected_proof = proof.clone();
    protected_proof["contact_stun"] = protected.setup["contact_stun"].clone();
    protected_proof["protected_contacts"] = json!([
        {"clock":0,"owner":0,"target":1,"action":1,"projectile":null}
    ]);
    assert!(qualify(&protected, &protected_proof).is_ok());
    protected_proof["protected_contacts"][0]["clock"] = json!(7);
    assert!(qualify(&protected, &protected_proof).is_err());
    let mut attached = sample_attack();
    attached.setup["contact_stun"] = json!([{"clock":0,"target":1,"stunned":true}]);
    let mut attached_proof = proof.clone();
    attached_proof["input_types"] = json!({"stun_return":"unsigned_u16_modulo_100"});
    attached_proof["launches"] = json!([]);
    attached_proof["contacts"][0]["clock"] = json!(0);
    attached_proof["contacts"][0]["projectile"] = Value::Null;
    attached_proof["contacts"][0]["contact_source"] = json!("attached");
    attached_proof["contact_stun"] = attached.setup["contact_stun"].clone();
    assert!(qualify(&attached, &attached_proof).is_ok());
    for identity in [Value::Null, json!("weapon"), json!("projectile")] {
        let mut wrong = attached_proof.clone();
        wrong["contacts"][0]["contact_source"] = identity;
        assert!(qualify(&attached, &wrong).is_err());
    }
    attached.events.push(attached.events[3].clone());
    assert!(qualify(&attached, &attached_proof).is_err());
}

#[test]
fn harmful_conditions_require_an_opponent_and_a_matching_action() {
    let mut debuffed = sample_attack();
    debuffed.events[3] = json!({"kind":"condition_changed","owner":0,"target":1,"action":1,
        "clock":0,"presentation_clock":0,"before":[],"after":["recovery_down"]});
    assert!(equivalent(&debuffed, &debuffed).is_ok());
    assert!(owned_harmful_condition(&debuffed.events[3], &debuffed.setup, &json!(1)).unwrap());
    for field in ["owner", "target", "action"] {
        let mut wrong = debuffed.clone();
        wrong.events[3][field] = json!(99);
        assert!(equivalent(&wrong, &wrong).is_err());
        assert!(
            !owned_harmful_condition(&wrong.events[3], &wrong.setup, &json!(1)).unwrap_or(false)
        );
    }
    for (before, after) in [
        (json!(["recovery_down"]), json!(["recovery_down"])),
        (json!(["recovery_down"]), json!([])),
        (json!([]), json!(["attack_up"])),
        (json!([]), json!(["unknown"])),
        (Value::Null, json!(["recovery_down"])),
    ] {
        let mut wrong = debuffed.clone();
        wrong.events[3]["before"] = before;
        wrong.events[3]["after"] = after;
        assert!(equivalent(&wrong, &wrong).is_err());
        assert!(
            !owned_harmful_condition(&wrong.events[3], &wrong.setup, &json!(1)).unwrap_or(false)
        );
    }
    let mut ally = debuffed.clone();
    ally.setup["actors"][1]["side"] = json!(0);
    assert!(equivalent(&ally, &ally).is_err());
    assert!(!owned_harmful_condition(&ally.events[3], &ally.setup, &json!(1)).unwrap());
    let condition = json!({"kind":"condition_changed","owner":0,"target":1,"action":1,
        "clock":0,"presentation_clock":0,"before":[],"after":["curse"]});
    let attempts = [
        json!({"owner":0,"target":1,"condition":"curse","chance_percent":50,
        "clock":0,"presentation_clock":0,"applied":true}),
    ];
    let mut afflicted = sample_attack();
    afflicted.events.push(condition);
    assert_eq!(
        super::tests::condition_branch(&afflicted, &attempts),
        [true]
    );
    assert_eq!(
        super::tests::condition_branch(&sample_attack(), &attempts),
        [false]
    );
    assert!(equivalent(&afflicted, &sample_attack()).is_err());
    for field in ["owner", "target", "clock", "presentation_clock"] {
        let mut wrong = afflicted.clone();
        wrong.events.last_mut().unwrap()[field] = json!(99);
        assert_eq!(super::tests::condition_branch(&wrong, &attempts), [false]);
    }
    let mut drift = afflicted.clone();
    drift.frames[0]["models"][0]["clip"] = json!(99);
    assert_eq!(super::tests::condition_branch(&drift, &attempts), [true]);
    assert!(equivalent(&afflicted, &drift).is_err());
}

#[test]
fn random_yaw_preserves_later_transforms_and_identity() {
    // A draw changes the initial yaw only. Simultaneous births retain the same
    // one-to-one identity after their distinct deterministic origins are matched.
    let mut yaw_source = sample_attack();
    let bank = "a".repeat(64);
    yaw_source.setup["effect_random_yaw"] =
        json!((1..=2).map(|ordinal| json!({
        "owner":0,"bank":bank,"member":47,"ordinal":ordinal,"birth_clock":0,
        "program_clock":0,"first_step":5.,"template":{"path":"source.bank","sha256":bank,
        "member":47,"program":30,"modifier_words":[11,92,1800,0,65535]}
    })).collect::<Vec<_>>());
    for event in &mut yaw_source.events[1..=2] {
        event["bank"] = json!(bank);
    }
    let mut yaw_native = yaw_source.clone();
    let yaw_model = |ordinal: u64, angle: f64, scale: f64, x: f64| {
        let (sine, cosine) = angle.to_radians().sin_cos();
        json!({"owner":0,"bank":bank,"member":47,"ordinal":ordinal,"attachment":null,
            "model":{"clip":null,"frame":null,"world":[cosine*scale,-sine*scale,0.,x,
                0.,0.,scale,35.,-sine*scale,-cosine*scale,0.,-15.]}})
    };
    for index in 0..2 {
        let mut source_frame = effect_frame(index);
        let step = index as f64 * 5.;
        let scale = 1.25 + index as f64 * 0.25;
        let mut native_frame = source_frame.clone();
        source_frame["effect_models"] = json!([
            yaw_model(1, 35. + step, scale, 0.),
            yaw_model(2, -45. + step, scale, 12.)
        ]);
        native_frame["effect_models"] = json!([
            yaw_model(1, 175. + step, scale, 12.),
            yaw_model(2, -75. + step, scale, 0.)
        ]);
        if index == 0 {
            yaw_source.frames.clear();
            yaw_native.frames.clear();
        }
        yaw_source.frames.push(source_frame);
        yaw_native.frames.push(native_frame);
    }
    assert!(equivalent(&yaw_source, &yaw_native).is_ok());
    let mut anisotropic_source: Trace = yaw_source.clone();
    let mut anisotropic_native: Trace = yaw_native.clone();
    for trace in [&mut anisotropic_source, &mut anisotropic_native] {
        for frame in &mut trace.frames {
            for model in frame["effect_models"].as_array_mut().unwrap() {
                for (column, factor) in [1.5, 0.75, 0.5].into_iter().enumerate() {
                    scale_column(model, column, factor);
                }
            }
        }
    }
    equivalent(&anisotropic_source, &anisotropic_native)
        .expect("random yaw retains independent authored scale axes");
    scale_column(
        &mut anisotropic_native.frames[1]["effect_models"][0],
        2,
        1.25,
    );
    assert!(equivalent(&anisotropic_source, &anisotropic_native).is_err());
    let world =
        |ordinal, yaw, scale, x| yaw_model(ordinal, yaw, scale, x)["model"]["world"].clone();
    rejects!(
        yaw_native,
        other,
        equivalent(&yaw_source, &other),
        other.frames[1]["effect_models"][0]["model"]["world"][3] = json!(13.),
        other.frames[1]["effect_models"][0]["model"]["world"] = world(1, 179., 1.5, 12.),
        other.frames[0]["effect_models"][1]["model"]["world"] = world(2, -75., 1.25, 12.),
        other.frames[0]["effect_models"][1]["model"]["world"] = world(2, -75.05, 1.25, 0.),
        other.frames[1]["effect_models"]
            .as_array_mut()
            .unwrap()
            .pop(),
    );
    let mut absent = yaw_native.frames[1].clone();
    absent["effect_models"] = json!([]);
    yaw_native.frames.insert(1, absent);
    assert!(effect_pitch::validate(&yaw_native, &yaw_native).is_err());
    yaw_source.frames[0]["effect_models"][1]["model"]["world"][3] = json!(0.);
    assert!(effect_pitch::validate(&yaw_source, &yaw_source).is_err());
}

fn random_births() -> (Trace, Trace) {
    let bank = "a".repeat(64);
    let mut choice_source = sample_attack();
    let angle_range = json!({"min":-179.9,"max":179.9,"step":0.1});
    let offset_range = json!({"min":-89.9,"max":89.9,"step":0.1});
    choice_source.setup["effect_random_births"] = json!([{
        "owner":0,"bank":bank,"member":25,"ordinal":1,"birth_clock":0,"program_clock":0,
        "heading":90.,"origin":[99.,0.,0.],"first_step":[4.,5.,6.],"first_offset":[0.,0.,0.],
        "offsets":[offset_range,null,offset_range],
        "angles":[angle_range,null,angle_range],"model":{"min":3.,"max":4.,"step":1.},"lifetime":2,
        "template":{"path":"source.bank","sha256":bank,"member":25,"program":21,
            "modifier_words":[11,52,900,0,11,60,900,0,11,88,1800,0,11,96,1800,0,2,32764,2,0,12,212,32764,0,65535]}
    }]);
    choice_source.events[1]["bank"] = json!(bank);
    choice_source.events[1]["program"] = json!(21);
    choice_source.events[2]["bank"] = json!(bank);
    choice_source.events[2]["member"] = json!(25);
    let mut choice_native = choice_source.clone();
    for (trace, pitch, roll, offset, slot, particle_id) in [
        (&mut choice_source, -10_f32, 20_f32, [7., -9.], 3, 71),
        (&mut choice_native, 30_f32, -40_f32, [-13., 2.], 4, 29),
    ] {
        trace.frames.clear();
        for index in 0..3 {
            let mut frame = effect_frame(index);
            if index < 2 {
                let age = (index + 1) as f32;
                let angles = [pitch + 4. * age, 90. + 5. * age, roll + 6. * age];
                let [x, y, z] = angles.map(f32::to_radians);
                let position = [99. + offset[0], index as f32 * 20., offset[1]];
                let world = bevy::math::Mat4::from_scale_rotation_translation(
                    bevy::math::Vec3::new(0.4, 0.5, 0.7),
                    bevy::math::Quat::from_euler(bevy::math::EulerRot::ZYX, z, y, x),
                    bevy::math::Vec3::from_array(position),
                );
                let model = json!({"clip":null,"frame":null,"world":super::affine(world.to_cols_array_2d())});
                frame["effect_models"] = json!([{"owner":0,"bank":bank,"member":25,"ordinal":1,"attachment":null,"model":model}]);
                frame["particles"] = json!([{"id":particle_id,"owner":0,"bank":bank,"member":25,"initialized":true,
                    "origin":[99.,0.,0.],"offset":[offset[0],index as f32 * 20.,offset[1]],"angles":angles,"model_slot":slot,"model":model}]);
            }
            trace.frames.push(frame);
        }
    }
    (choice_source, choice_native)
}

#[test]
fn random_births_retain_authored_spin_and_scale() {
    let (choice_source, choice_native) = random_births();
    assert!(equivalent(&choice_source, &choice_native).is_ok());
    // Independently sampled XYZ angles with authored multi-axis spin cannot be
    // normalized by applying only one constant inverse rotation to later frames.
    let mut spinning_source: Trace = choice_source.clone();
    let mut spinning_native: Trace = choice_native.clone();
    let set_spin_angles = |frame: &mut Value, angles: [f32; 3]| {
        let [x, y, z] = angles.map(f32::to_radians);
        let position = [3, 7, 11].map(|index| {
            frame["effect_models"][0]["model"]["world"][index]
                .as_f64()
                .unwrap() as f32
        });
        let world = bevy::math::Mat4::from_scale_rotation_translation(
            bevy::math::Vec3::new(0.4, 0.5, 0.7),
            bevy::math::Quat::from_euler(bevy::math::EulerRot::ZYX, z, y, x),
            bevy::math::Vec3::from_array(position),
        );
        frame["effect_models"][0]["model"]["world"] =
            json!(super::affine(world.to_cols_array_2d()));
        frame["particles"][0]["model"] = frame["effect_models"][0]["model"].clone();
        frame["particles"][0]["angles"] = json!(angles);
    };
    for (trace, yaw) in [(&mut spinning_source, -70.), (&mut spinning_native, 40.)] {
        trace.setup["effect_random_births"][0]["angles"][1] =
            trace.setup["effect_random_births"][0]["angles"][0].clone();
        trace.setup["effect_random_births"][0]["angular_velocity"] = json!([4., 5., 6.]);
        trace.setup["effect_random_births"][0]["template"]["modifier_words"] = json!([
            11, 52, 900, 0, 11, 60, 900, 0, 11, 88, 1800, 0, 11, 92, 1800, 0, 11, 96, 1800, 0, 2,
            32764, 2, 0, 12, 212, 32764, 0, 65535
        ]);
        for (index, frame) in trace.frames[..2].iter_mut().enumerate() {
            let age = index + 1;
            let mut angles: [f32; 3] =
                serde_json::from_value(frame["particles"][0]["angles"].clone()).unwrap();
            angles[1] = yaw + 5. * age as f32;
            set_spin_angles(frame, angles);
            frame["particles"][0]["age"] = json!(age);
        }
    }
    equivalent(&spinning_source, &spinning_native)
        .expect("independent XYZ draws retain authored spin");
    for failure in ["spin", "age", "slot", "scale", "translation"] {
        let mut wrong: Trace = spinning_native.clone();
        match failure {
            "spin" => {
                let mut angles: [f32; 3] =
                    serde_json::from_value(wrong.frames[1]["particles"][0]["angles"].clone())
                        .unwrap();
                angles[1] += 1.;
                set_spin_angles(&mut wrong.frames[1], angles);
            }
            "age" => wrong.frames[1]["particles"][0]["age"] = json!(3),
            "slot" => wrong.frames[1]["particles"][0]["model_slot"] = json!(3),
            "scale" | "translation" => {
                let index = if failure == "scale" { 0 } else { 7 };
                let value = wrong.frames[1]["effect_models"][0]["model"]["world"][index]
                    .as_f64()
                    .unwrap();
                wrong.frames[1]["effect_models"][0]["model"]["world"][index] = json!(value + 1.);
                wrong.frames[1]["particles"][0]["model"] =
                    wrong.frames[1]["effect_models"][0]["model"].clone();
            }
            _ => unreachable!(),
        }
        assert!(
            equivalent(&spinning_source, &wrong).is_err(),
            "XYZ {failure} must remain checked"
        );
    }
    for field in ["angles", "model_slot"] {
        let mut missing: Trace = spinning_source.clone();
        missing.frames[0]["particles"][0]
            .as_object_mut()
            .unwrap()
            .remove(field);
        assert!(
            equivalent(&missing, &spinning_native).is_err(),
            "missing actual XYZ {field}"
        );
    }
    for factor in [0., -1., 1.5] {
        let mut scaled: Trace = choice_native.clone();
        scale_column(&mut scaled.frames[1]["effect_models"][0], 1, factor);
        scaled.frames[1]["particles"][0]["model"] =
            scaled.frames[1]["effect_models"][0]["model"].clone();
        assert!(equivalent(&choice_source, &scaled).is_err());
        if factor <= 0. {
            assert!(effect_pitch::validate(&scaled, &scaled).is_err());
        }
    }
}

#[test]
fn birth_modifiers_require_the_witnessed_mesh_and_draws() {
    let (mut choice_source, mut choice_native) = random_births();
    let mut zero_choice: Trace = choice_source.clone();
    let words = zero_choice.setup["effect_random_births"][0]["template"]["modifier_words"]
        .as_array_mut()
        .unwrap();
    let start = words.len() - 1;
    words.splice(
        start..start,
        [
            11, 32760, 1, 0, 8, 176, 0, 0, 32760, 0, 8, 180, 0, 0, 32760, 0, 8, 184, 0, 0, 32760, 0,
        ]
        .map(Value::from),
    );
    assert!(equivalent(&zero_choice, &choice_native).is_ok());
    for (offset, value) in [(2, 2), (4, 10), (5, 212), (6, 1), (8, 32764)] {
        let words = &mut zero_choice.setup["effect_random_births"][0]["template"]["modifier_words"];
        let original = words[start + offset].clone();
        words[start + offset] = json!(value);
        assert!(equivalent(&zero_choice, &choice_native).is_err());
        zero_choice.setup["effect_random_births"][0]["template"]["modifier_words"]
            [start + offset] = original;
    }
    set_transform(&mut zero_choice.frames[1], 0, 0, 1.);
    assert!(equivalent(&zero_choice, &choice_native).is_err());
    let mut added_choice: Trace = choice_source.clone();
    let mut fixed_native: Trace = choice_native.clone();
    added_choice.setup["effect_random_births"][0]["model"] = json!({"min":3.,"max":3.});
    added_choice.setup["effect_random_births"][0]["template"]["modifier_words"] = json!([
        11, 52, 900, 0, 11, 60, 900, 0, 11, 32760, 1800, 0, 8, 88, 0, 0, 32760, 0, 11, 96, 1800, 0,
        0, 32764, 3, 0, 10, 212, 32764, 0, 65535
    ]);
    for frame in &mut fixed_native.frames[..2] {
        frame["particles"][0]["model_slot"] = json!(3);
    }
    assert!(equivalent(&added_choice, &fixed_native).is_ok());
    added_choice.setup["effect_random_births"][0]["template"]["modifier_words"][16] = json!(32764);
    assert!(equivalent(&added_choice, &fixed_native).is_err());
    added_choice.setup["effect_random_births"][0]["template"]["modifier_words"][16] = json!(32760);
    fixed_native.frames[1]["particles"][0]["model_slot"] = json!(4);
    assert!(equivalent(&added_choice, &fixed_native).is_err());
    let mut assigned_choice: Trace = choice_source.clone();
    let mut assigned_native: Trace = choice_native.clone();
    assigned_choice.setup["effect_random_births"][0]["model"] =
        json!({"min":0.,"max":1.,"step":1.});
    assigned_choice.setup["effect_random_births"][0]["template"]["modifier_words"][20] = json!(10);
    for frame in &mut assigned_choice.frames[..2] {
        frame["particles"][0]["model_slot"] = json!(0);
    }
    for frame in &mut assigned_native.frames[..2] {
        frame["particles"][0]["model_slot"] = json!(1);
    }
    assert!(equivalent(&assigned_choice, &assigned_native).is_ok());
    assigned_choice.setup["effect_random_births"][0]["model"] =
        json!({"min":1.,"max":2.,"step":1.});
    assert!(equivalent(&assigned_choice, &assigned_native).is_err());
    rejects!(
        choice_native,
        wrong,
        equivalent(&choice_source, &wrong),
        wrong.frames[1]["particles"][0]["model_slot"] = json!(3),
        wrong.frames[1]["particles"][0]["id"] = json!(30),
        wrong.frames[0]["particles"][0]["angles"][0] = json!(34.05),
        set_transform(&mut wrong.frames[1], 0, 7, 21.),
    );
    rejects!(
        choice_source,
        wrong,
        equivalent(&wrong, &choice_native),
        wrong.setup["effect_random_births"][0]["angles"][0]["draw"] = json!(0),
        wrong.setup["effect_random_births"][0]["unknown_modifier"] = json!(true),
    );
    // Independent modifier blocks may be authored in another order. Retained
    // raw angles distinguish full-turn draws without relaxing the matrix checks.
    choice_source.setup["effect_random_births"][0]["angles"][0] =
        json!({"min":-359.9,"max":359.9,"step":0.1});
    choice_source.setup["effect_random_births"][0]["template"]["modifier_words"] = json!([
        2, 32764, 2, 0, 12, 212, 32764, 0, 11, 96, 1800, 0, 11, 88, 3600, 0, 11, 60, 900, 0, 11,
        52, 900, 0, 65535
    ]);
    for frame in &mut choice_source.frames[..2] {
        let angle = frame["particles"][0]["angles"][0].as_f64().unwrap();
        frame["particles"][0]["angles"][0] = json!(angle + 360.);
    }
    assert!(equivalent(&choice_source, &choice_native).is_ok());
    choice_source.frames[0]["particles"][0]["angles"][0] = json!(364.);
    assert!(equivalent(&choice_source, &choice_native).is_err());
    choice_source.frames[0]["particles"][0]["angles"][0] = json!(354.);
    let reordered =
        choice_source.setup["effect_random_births"][0]["template"]["modifier_words"].clone();
    choice_source.setup["effect_random_births"][0]["template"]["modifier_words"][9] = json!(88);
    assert!(equivalent(&choice_source, &choice_native).is_err());
    choice_source.setup["effect_random_births"][0]["template"]["modifier_words"] = reordered;
    set_transform(&mut choice_native.frames[1], 0, 0, 0.7);
    assert!(equivalent(&choice_source, &choice_native).is_err());
}

#[test]
fn simultaneous_births_match_once_for_the_entire_lifetime() {
    let (choice_source, choice_native) = random_births();
    // Simultaneous births may have identical contracts and different container
    // order. Match complete histories; identical per-frame multisets alone do
    // not permit switching identity midway through a lifetime.
    let mut simultaneous = choice_source.clone();
    let mut descriptor = choice_source.setup["effect_random_births"][0].clone();
    descriptor["lifetime"] = json!(3);
    let mut second = descriptor.clone();
    second["ordinal"] = json!(2);
    simultaneous.setup["effect_random_births"] = json!([descriptor, second]);
    simultaneous.frames.clear();
    for index in 0..4 {
        let mut frame = effect_frame(index);
        if index < 3 {
            for (instance, prototype) in [&choice_source, &choice_native].into_iter().enumerate() {
                let mut model = prototype.frames[index.min(1)]["effect_models"][0].clone();
                let mut particle = prototype.frames[index.min(1)]["particles"][0].clone();
                let height = if index == 0 {
                    0
                } else {
                    index * 30 + instance * 20
                };
                model["ordinal"] = json!(instance + 1);
                model["model"]["world"][7] = json!(height);
                particle["id"] = json!(instance + 1);
                particle["offset"][1] = json!(height);
                particle["model"] = model["model"].clone();
                frame["effect_models"].as_array_mut().unwrap().push(model);
                frame["particles"].as_array_mut().unwrap().push(particle);
            }
        }
        simultaneous.frames.push(frame);
    }
    let mut permuted: Trace = simultaneous.clone();
    for frame in &mut permuted.frames[..3] {
        for model in frame["effect_models"].as_array_mut().unwrap() {
            model["ordinal"] = json!(3 - model["ordinal"].as_u64().unwrap());
        }
        for particle in frame["particles"].as_array_mut().unwrap() {
            particle["id"] = json!(10 + particle["id"].as_u64().unwrap());
        }
        frame["effect_models"].as_array_mut().unwrap().reverse();
        frame["particles"].as_array_mut().unwrap().reverse();
    }
    equivalent(&simultaneous, &permuted).expect("simultaneous whole-lifetime permutation");
    let mut exact_source: Trace = simultaneous.clone();
    let mut exact_native: Trace = permuted.clone();
    exact_source
        .setup
        .as_object_mut()
        .unwrap()
        .remove("effect_random_births");
    equivalent(&exact_source, &exact_native)
        .expect("exact detached lifetime permutation without random metadata");
    // Preserve the per-frame multiset while exchanging identity midway: this
    // must still fail when no random birth normalization has been admitted.
    for (instance, height) in [60, 80].into_iter().enumerate() {
        exact_native.frames[2]["effect_models"][instance]["model"]["world"][7] = json!(height);
    }
    assert!(equivalent(&exact_source, &exact_native).is_err());
    exact_native.frames = permuted.frames.clone();
    exact_native.frames[1]["effect_models"]
        .as_array_mut()
        .unwrap()
        .pop();
    assert!(equivalent(&exact_source, &exact_native).is_err());
    exact_native.frames = permuted.frames.clone();
    exact_native.frames[2]["effect_models"][0]["model"]["world"][0] = json!(0.7);
    assert!(equivalent(&exact_source, &exact_native).is_err());
    let mut identical: Trace = simultaneous.clone();
    let mut identical_permuted: Trace = permuted.clone();
    for trace in [&mut identical, &mut identical_permuted] {
        for (index, frame) in trace.frames[..3].iter_mut().enumerate() {
            for instance in 0..2 {
                frame["effect_models"][instance]["model"]["world"][7] = json!(index * 30);
                frame["particles"][instance]["offset"][1] = json!(index * 30);
                frame["particles"][instance]["model"] =
                    frame["effect_models"][instance]["model"].clone();
            }
        }
    }
    equivalent(&identical, &identical_permuted).expect("interchangeable complete histories");
    let accepted_permutation = permuted.frames.clone();
    for (instance, height) in [60, 80].into_iter().enumerate() {
        permuted.frames[2]["effect_models"][instance]["model"]["world"][7] = json!(height);
        permuted.frames[2]["particles"][instance]["offset"][1] = json!(height);
        permuted.frames[2]["particles"][instance]["model"] =
            permuted.frames[2]["effect_models"][instance]["model"].clone();
    }
    assert!(equivalent(&simultaneous, &permuted).is_err());
    permuted.frames = accepted_permutation;
    permuted.frames[1]["effect_models"]
        .as_array_mut()
        .unwrap()
        .pop();
    permuted.frames[1]["particles"]
        .as_array_mut()
        .unwrap()
        .pop();
    assert!(equivalent(&simultaneous, &permuted).is_err());
}

#[test]
fn vertical_birth_motion_preserves_age_and_static_binding() {
    let (choice_source, _) = random_births();
    let bank = "a".repeat(64);
    let motion_trace = |velocity: f32| {
        let mut trace = choice_source.clone();
        trace.setup["effect_random_births"] = json!((0..2).map(|index| {
            let yaw = index as f32 * 120.;
            json!({"owner":0,"bank":bank,"member":25,"ordinal":index+1,
                "birth_clock":0,"program_clock":0,"heading":0.,"origin":[0.,0.,0.],
                "first_step":[-90.,yaw,0.],"first_offset":[0.,0.,0.],
                "offsets":[null,null,null],"angles":[null,null,null],
                "angle_additions":if index == 1 { Some([0.,120.,0.]) } else { None },
                "vertical_velocity":if index == 1 { Some(json!({"min":-0.1,"max":0.1,"step":0.1})) } else { None },
                "model":{"min":0.,"max":0.},"lifetime":3,
                "template":{"path":"source.bank","sha256":bank,"member":25,"program":21,
                    "modifier_words":if index == 1 { vec![8,92,17136,0,0,0,11,32760,2,0,8,68,0,0,32760,0,65535] } else { vec![65535] }}})
        }).collect::<Vec<_>>());
        trace.frames.clear();
        for (index, age) in [1, 1, 2].into_iter().enumerate() {
            let mut frame = effect_frame(index);
            let mut models = Vec::new();
            let mut particles = Vec::new();
            for ordinal in 1..=2 {
                let angles = [-90_f32, (ordinal - 1) as f32 * 120., 0.];
                let offset = [
                    0.,
                    if ordinal == 2 {
                        velocity * age as f32
                    } else {
                        0.
                    },
                    0.,
                ];
                let [x, y, z] = angles.map(f32::to_radians);
                let world = bevy::math::Mat4::from_rotation_translation(
                    bevy::math::Quat::from_euler(bevy::math::EulerRot::ZYX, z, y, x),
                    bevy::math::Vec3::from_array(offset),
                );
                let model = json!({"clip":null,"frame":null,"world":super::affine(world.to_cols_array_2d())});
                models.push(json!({"owner":0,"bank":bank,"member":25,"ordinal":ordinal,"attachment":null,"model":model}));
                particles.push(json!({"id":ordinal,"owner":0,"bank":bank,"member":25,"initialized":true,
                    "origin":[0.,0.,0.],"offset":offset,"angles":angles,"age":age,"model_slot":0,"model":model}));
            }
            frame["effect_models"] = json!(models);
            frame["particles"] = json!(particles);
            trace.frames.push(frame);
        }
        trace.frames.push(effect_frame(3));
        trace
    };
    let moving_source = motion_trace(0.1);
    let mut moving_native = motion_trace(-0.1);
    equivalent(&moving_source, &moving_native).expect("qualified vertical birth motion");
    let mut retained_source = motion_trace(0.1);
    for (index, choice) in retained_source.setup["effect_random_births"]
        .as_array_mut()
        .unwrap()
        .iter_mut()
        .enumerate()
    {
        choice["static_binding"] = json!({"angles":[-90.,index as f32 * 120.,0.],"model":0});
    }
    for frame in &mut retained_source.frames {
        for particle in frame["particles"].as_array_mut().unwrap() {
            particle.as_object_mut().unwrap().remove("angles");
            particle.as_object_mut().unwrap().remove("model_slot");
        }
    }
    let mut observed_native = motion_trace(-0.1);
    observed_native.setup = retained_source.setup.clone();
    equivalent(&retained_source, &observed_native).expect("deterministic source binding");
    observed_native.frames[0]["particles"][0]
        .as_object_mut()
        .unwrap()
        .remove("model_slot");
    assert!(equivalent(&retained_source, &observed_native).is_err());
    set_transform(&mut retained_source.frames[1], 0, 0, 2.);
    assert!(equivalent(&retained_source, &motion_trace(-0.1)).is_err());
    moving_native.frames[1]["particles"][1]["age"] = json!(2);
    assert!(equivalent(&moving_source, &moving_native).is_err());
    moving_native = motion_trace(-0.1);
    moving_native.frames[2]["particles"][1]["offset"][1] = json!(-0.22);
    set_transform(&mut moving_native.frames[2], 1, 7, -0.22);
    assert!(equivalent(&moving_source, &moving_native).is_err());
    assert!(equivalent(&moving_source, &motion_trace(0.05)).is_err());
}

#[test]
fn random_projectile_pitch_preserves_trajectory_and_retirement() {
    let bank = "a".repeat(64);
    // Each flight owns its random launch and ground pitch; neither may excuse
    // an incorrect later position, disarm state, or model transform.
    let flight = |shifted: bool| {
        let mut trace = sample_attack();
        trace.setup["projectile_launches"] = json!([{
            "projectile":1,"template":{"kind":"projectiles","content":projectile_random::test_evidence("battle/projectiles.json", &bank),"index":0},
            "origin":[0.,3.,0.],"heading":0.,"velocity":[0.,-2.,1.],"acceleration":[0.,0.,0.],
            "motion":{"face_velocity":true,"velocity_jitter":[1.,1.,1.],
                "response":{"bounce":false,"ricochet":true,"ground_ricochet":true,"restitution":0.75}},
            "clamp_ground":false,"lifetime":2,"survives_contact":true,
            "model":{"bank":bank,"member":2,"template":{"kind":"effects","content":projectile_random::test_evidence("effects.json", &bank),"index":2}}
        }]);
        trace.events[1]["bank"] = json!(bank);
        trace.events[2]["bank"] = json!(bank);
        trace.events[2]["member"] = json!(2);
        trace.events.push(json!({"kind":"projectile_started","projectile":1,"owner":0,"target":1,"action":1,"clock":0,"presentation_clock":0}));
        trace.events.push(
            json!({"kind":"projectile_expired","projectile":1,"clock":3,"presentation_clock":3}),
        );
        let samples = if shifted {
            [
                ([0.1, 1., 1.], [0.1, -2., 1.]),
                ([0.2, -1., 2.], [0.199007438, 9., 1.99007438]),
                (
                    [0.399007438, 8., 3.99007438],
                    [0.199007438, 8.7, 1.99007438],
                ),
            ]
        } else {
            [
                ([0., 1., 1.], [0., -2., 1.]),
                ([0., -1., 2.], [0., 9., 2.]),
                ([0., 8., 4.], [0., 8.7, 2.]),
            ]
        };
        trace.frames.clear();
        for tick in 0..4 {
            let mut frame = effect_frame(tick);
            if let Some(sample) = samples.get(tick) {
                let (position, velocity): ([f64; 3], [f64; 3]) = *sample;
                let yaw = if shifted { 0.1_f64.atan() } else { 0. };
                let pitch = if tick == 0 {
                    (-90.
                        - velocity[1]
                            .atan2(velocity[0].hypot(velocity[2]))
                            .to_degrees())
                    .to_radians()
                } else {
                    ((if shifted { 270. } else { 120. }) - 6. * tick as f64).to_radians()
                };
                let world = bevy::math::Mat4::from_rotation_translation(
                    bevy::math::Quat::from_euler(
                        bevy::math::EulerRot::YXZ,
                        yaw as f32,
                        pitch as f32,
                        0.,
                    ),
                    bevy::math::Vec3::from_array(position.map(|value| value as f32)),
                );
                frame["projectiles"] = json!([{"id":1,"owner":0,"target":1,"age":tick+1,
                    "position":position,"velocity":velocity,"disarmed":tick>0,"contact_active":tick==0}]);
                frame["effect_models"] = json!([{"owner":0,"bank":bank,"member":2,"ordinal":1,
                    "attachment":{"kind":"projectile","projectile":1},
                    "model":{"clip":null,"frame":null,"world":super::affine(world.to_cols_array_2d())}}]);
            }
            trace.frames.push(frame);
        }
        trace
    };
    assert!(equivalent(&flight(false), &flight(true)).is_ok());
    let pitch = 264.05_f64.to_radians();
    rejects!(
        flight(true),
        wrong,
        projectile_random::validate(&wrong, &wrong),
        wrong.frames[1]["projectiles"][0]["disarmed"] = json!(false),
        wrong.frames[1]["projectiles"][0]["position"] = json!([0.2, 0., 2.]),
        wrong.frames[2]["effect_models"][0]["model"]["world"][3] = json!(3.),
        {
            wrong.frames[1]["effect_models"][0]["model"]["world"][5] = json!(pitch.cos());
            wrong.frames[1]["effect_models"][0]["model"]["world"][6] = json!(-pitch.sin());
        },
        wrong.events.push(
            json!({"kind":"hit","projectile":1,"owner":0,"target":1,"hp_change":-1,"clock":1})
        ),
    );
    // A missed shot may retire at the first arena exit, but neither before
    // crossing that boundary nor after publishing an additional live sample.
    let mut boundary = flight(false);
    boundary.setup["projectile_launches"][0]["origin"] = json!([0., -30., 0.]);
    boundary.setup["projectile_launches"][0]["velocity"] = json!([0., -10., 1.]);
    boundary.setup["projectile_launches"][0]["motion"] = json!({"velocity_jitter":[1.,1.,1.]});
    boundary.setup["projectile_launches"][0]["lifetime"] = json!(10);
    boundary.setup["projectile_launches"][0]["model"] = Value::Null;
    let retirement = boundary
        .events
        .iter()
        .position(|event| event["kind"] == "projectile_expired")
        .unwrap();
    boundary.events[retirement]["clock"] = json!(2);
    for (tick, frame) in boundary.frames.iter_mut().enumerate() {
        frame["effect_models"] = json!([]);
        frame["projectiles"] = if tick < 2 {
            json!([{"id":1,"owner":0,"target":1,"age":tick+1,
                "position":[0.,-40.-10.*tick as f64,1.+tick as f64],
                "velocity":[0.,-10.,1.],"disarmed":false}])
        } else {
            json!([])
        };
    }
    assert!(projectile_random::validate(&boundary, &boundary).is_ok());
    let mut premature: Trace = boundary.clone();
    premature.events[retirement]["clock"] = json!(1);
    premature.frames[1]["projectiles"] = json!([]);
    assert!(projectile_random::validate(&premature, &premature).is_err());
    let mut late = boundary;
    late.events[retirement]["clock"] = json!(3);
    late.frames[2]["projectiles"] = json!([{"id":1,"owner":0,"target":1,"age":3,
        "position":[0.,-60.,3.],"velocity":[0.,-10.,1.],"disarmed":false}]);
    assert!(projectile_random::validate(&late, &late).is_err());
}

#[test]
fn variable_damage_retains_stun_protection_and_impact_checks() {
    let mut random = sample_attack();
    random.frames[0]["particles"] = json!([]);
    random.frames[0]["actors"][1]["hp"] = json!(39);
    random.events[3]["hp_change"] = json!(-11);
    random.events[3]
        .as_object_mut()
        .unwrap()
        .remove("damage_range");
    assert!(equivalent(&sample_attack(), &random).is_ok());
    random.events[3]["hp_change"] = json!(-13);
    assert!(equivalent(&sample_attack(), &random).is_err());
    let mut unstunned = sample_attack();
    unstunned.events[3]["hp_change"] = json!(-43);
    unstunned.events[3]["damage_range"] = json!([42, 68]);
    unstunned.events[3]["damage_branches"] = json!({"ordinary":[42,45],"critical":[63,68]});
    let mut stunned = sample_attack();
    stunned.setup["contact_damage_observations"] = json!(true);
    stunned.setup["contact_damage_normalized"] = json!(true);
    stunned.events[3]["damage_inputs"] = json!({"context":{"target_accuracy_override":true}});
    stunned.events[3]["hp_change"] = json!(-52);
    stunned.events[3]["damage_range"] = json!([48, 79]);
    stunned.events[3]["damage_branches"] = json!({"ordinary":[48,52],"critical":[73,79]});
    assert!(contact_events(&unstunned, &stunned).is_ok());
    for damage in [-47, -53, -72] {
        let mut wrong = stunned.clone();
        wrong.events[3]["hp_change"] = json!(damage);
        assert!(contact_events(&unstunned, &wrong).is_err());
    }
    stunned.events[3]["critical"] = json!(true);
    assert!(contact_events(&unstunned, &stunned).is_err());
    stunned.events[3]["critical"] = json!(false);
    stunned.setup["contact_damage_normalized"] = json!(false);
    assert!(contact_events(&unstunned, &stunned).is_err());
    let mut protected = sample_attack();
    protected.setup["actors"][1]["side"] = json!(0);
    protected
        .events
        .push(json!({"kind":"hit","owner":0,"target":1,"projectile":null,
        "action":1,"hp_change":0,"protection":"recovery","damage_range":[0,0],
        "damage_branches":{"ordinary":[0,0],"critical":null},"critical":false,
        "clock":0,"presentation_clock":0}));
    assert!(contact_events(&protected, &protected).is_ok());
    for (field, value) in [
        ("protection", Value::Null),
        ("protection", json!("down")),
        ("hp_change", json!(-1)),
        ("damage_range", json!([0, 1])),
        ("damage_branches", json!({"ordinary":[0,1],"critical":null})),
        (
            "damage_branches",
            json!({"ordinary":[0,0],"critical":[0,0]}),
        ),
        ("critical", json!(true)),
    ] {
        let mut wrong = protected.clone();
        wrong.events.last_mut().unwrap()[field] = value;
        assert!(contact_events(&wrong, &protected).is_err());
        if matches!(field, "protection" | "hp_change" | "critical") {
            assert!(contact_events(&protected, &wrong).is_err());
        }
    }
    protected.setup["actors"][1]["side"] = json!(1);
    assert!(contact_events(&protected, &protected).is_err());
    protected.setup["actors"][1]["side"] = json!(0);
    protected
        .events
        .last_mut()
        .unwrap()
        .as_object_mut()
        .unwrap()
        .remove("protection");
    assert!(contact_events(&protected, &protected).is_err());
    let mut impact = sample_attack();
    impact.setup["knockdown_impacts"] = json!(true);
    for tick in 1..=2 {
        let mut frame = impact.frames[0].clone();
        frame["combat_tick"] = json!(4 + tick);
        frame["presentation_tick"] = json!(10 + tick);
        frame["actors"][1]["hp"] = json!(if tick == 2 { 38 } else { 40 });
        impact.frames.push(frame);
    }
    impact.events.push(json!({"kind":"knockdown_impact","owner":0,"target":1,"action":1,
        "amount":2,"contact_clock":0,"contact_presentation_clock":0,"clock":2,"presentation_clock":2}));
    let mut own_damage = impact.clone();
    own_damage.events[3]["hp_change"] = json!(-12);
    own_damage.events.last_mut().unwrap()["amount"] = json!(3);
    for (index, frame) in own_damage.frames.iter_mut().enumerate() {
        frame["actors"][1]["hp"] = json!(if index == 2 { 35 } else { 38 });
    }
    assert!(equivalent(&impact, &own_damage).is_ok());
    own_damage.events.last_mut().unwrap()["amount"] = json!(4);
    assert!(equivalent(&impact, &own_damage).is_err());
    own_damage.events.last_mut().unwrap()["amount"] = json!(3);
    own_damage.frames[2]["actors"][1]["hp"] = json!(34);
    assert!(equivalent(&impact, &own_damage).is_err());
    let mut simultaneous = impact.events.clone();
    let mut hit = simultaneous[3].clone();
    hit["clock"] = json!(2);
    hit["presentation_clock"] = json!(2);
    simultaneous.push(hit);
    impact.frames[2]["actors"][1]["hp"] = json!(28);
    assert!(validate_contact_outcomes(&impact, &simultaneous).is_ok());
    impact.frames[2]["actors"][1]["hp"] = json!(27);
    assert!(validate_contact_outcomes(&impact, &simultaneous).is_err());
    impact.frames[2]["actors"][1]["hp"] = json!(28);
    simultaneous.last_mut().unwrap()["clock"] = json!(3);
    assert!(validate_contact_outcomes(&impact, &simultaneous).is_err());
}

#[test]
fn poison_pulses_require_active_conditions_damage_and_feedback() {
    let mut poison = sample_attack();
    poison.setup["actors"][1]["max_hp"] = json!(100);
    poison.setup["common_effect_bank"] = json!("poison-bank");
    let mut after = poison.frames[0].clone();
    after["combat_tick"] = json!(5);
    after["presentation_tick"] = json!(11);
    after["actors"][1]["hp"] = json!(39);
    poison.frames.push(after);
    poison.frames[0]["actors"][1]["hp"] = json!(40);
    poison.events.extend([
        json!({"kind":"condition_changed", "owner":0, "target":1, "action":1,
            "before":[], "after":["poison_mild"], "clock":0, "presentation_clock":0}),
        json!({"kind":"program_started", "owner":1, "bank":"poison-bank", "program":44,
            "clock":1, "presentation_clock":1}),
        json!({"kind":"poison_pulse", "owner":0, "target":1, "action":1,
            "condition":"poison_mild", "amount":1, "clock":1, "presentation_clock":1}),
    ]);
    assert!(validate_poison_pulses(&poison, &poison.events).is_ok());
    let application = poison.events.len() - 3;
    let unrelated = json!({"kind":"condition_changed", "owner":0, "target":1, "action":1,
        "before":["poison_mild"], "after":["poison_mild","paralysis"],
        "clock":0, "presentation_clock":1});
    poison.events.insert(application + 1, unrelated);
    assert!(validate_poison_pulses(&poison, &poison.events).is_ok());
    let feedback = poison.events.len() - 2;
    rejects!(
        poison,
        changed,
        validate_poison_pulses(&changed, &changed.events),
        changed.events[application + 1]["after"] = json!(["paralysis"]),
        changed.events[application + 1]["after"] = Value::Null,
        {
            changed.events[application]["clock"] = json!(2);
            changed.events[application]["presentation_clock"] = json!(2);
        },
        changed.events.last_mut().unwrap()["amount"] = json!(2),
        changed.frames[1]["actors"][1]["hp"] = json!(38),
        changed.events.remove(feedback),
    );
}

#[test]
fn drains_are_bound_to_actual_damage_and_capped_by_the_recipient() {
    let mut drain = sample_attack();
    drain.case = "party:5:135".into();
    drain.setup["actors"][0]["max_hp"] = json!(60);
    drain.events[3]["damage_range"] = json!([1, 28]);
    drain.events[3]["damage_branches"] = json!({"ordinary":[1,28],"critical":null});
    let mut after = drain.frames[0].clone();
    after["combat_tick"] = json!(5);
    after["presentation_tick"] = json!(11);
    after["actors"][0]["hp"] = json!(51);
    drain.frames.push(after);
    drain.events.push(json!({"kind":"hp_drained","owner":0,"target":0,"action":1,
        "amount":1,"contact_clock":0,"contact_presentation_clock":0,"clock":1,"presentation_clock":1}));
    let mut own_drain = drain.clone();
    own_drain.events[3]["hp_change"] = json!(-20);
    own_drain.events.last_mut().unwrap()["amount"] = json!(2);
    for frame in &mut own_drain.frames {
        frame["actors"][1]["hp"] = json!(30);
    }
    own_drain.frames[1]["actors"][0]["hp"] = json!(52);
    assert!(equivalent(&drain, &own_drain).is_ok());
    own_drain.events.last_mut().unwrap()["amount"] = json!(1);
    assert!(equivalent(&drain, &own_drain).is_err());
    drain.setup["actors"][0]["max_hp"] = json!(51);
    own_drain.setup = drain.setup.clone();
    own_drain.frames[1]["actors"][0]["hp"] = json!(51);
    assert!(equivalent(&drain, &own_drain).is_ok());
    own_drain.events[3]["hp_change"] = json!(-1);
    for frame in &mut own_drain.frames {
        frame["actors"][1]["hp"] = json!(49);
    }
    assert!(equivalent(&drain, &own_drain).is_ok());
    own_drain.events.last_mut().unwrap()["contact_clock"] = json!(1);
    assert!(equivalent(&drain, &own_drain).is_err());
    own_drain.events.last_mut().unwrap()["contact_clock"] = json!(0);
    own_drain.events.last_mut().unwrap()["kind"] = json!("unattributed_hp_gain");
    assert!(equivalent(&drain, &own_drain).is_err());
    let mut tp_drain = sample_attack();
    tp_drain.case = "party:5:136".into();
    tp_drain.setup["actors"][0]["max_tp"] = json!(999);
    tp_drain.events[3]["hp_change"] = json!(-50);
    tp_drain.events[3]["damage_range"] = json!([47, 75]);
    tp_drain.events[3]["damage_branches"] = json!({"ordinary":[47,51],"critical":[70,75]});
    tp_drain.frames[0]["actors"][0]["tp"] = json!(984);
    tp_drain.frames[0]["actors"][1]["hp"] = json!(29950);
    for tick in 1..=2 {
        let mut frame = tp_drain.frames[0].clone();
        frame["combat_tick"] = json!(4 + tick);
        frame["presentation_tick"] = json!(10 + tick);
        frame["actors"][0]["tp"] = json!(985);
        tp_drain.frames.push(frame);
    }
    tp_drain.events.push(json!({"kind":"tp_drained","owner":0,"target":0,"action":1,
        "amount":1,"contact_clock":0,"contact_presentation_clock":0,"clock":1,"presentation_clock":1}));
    let mut own_tp = tp_drain.clone();
    own_tp.events[3]["hp_change"] = json!(-70);
    own_tp.events[3]["critical"] = json!(true);
    own_tp.events.last_mut().unwrap()["amount"] = json!(2);
    own_tp
        .events
        .push(json!({"kind":"program_started","owner":0,"bank":"common",
        "program":16,"clock":0,"presentation_clock":0}));
    for (index, frame) in own_tp.frames.iter_mut().enumerate() {
        frame["actors"][1]["hp"] = json!(29930);
        if index > 0 {
            frame["actors"][0]["tp"] = json!(986);
        }
    }
    assert!(equivalent(&tp_drain, &own_tp).is_ok());
    own_tp.frames[1]["actors"][0]["tp"] = json!(985);
    assert!(equivalent(&tp_drain, &own_tp).is_err());
    own_tp.frames[1]["actors"][0]["tp"] = json!(986);
    own_tp.frames[2]["actors"][0]["tp"] = json!(987);
    assert!(equivalent(&tp_drain, &own_tp).is_err());
    own_tp.frames[2]["actors"][0]["tp"] = json!(986);
    own_tp.frames[2]["actors"][1]["tp"] = json!(11);
    assert!(equivalent(&tp_drain, &own_tp).is_err());
    own_tp.frames[2]["actors"][1]["tp"] = json!(10);
    for (field, value) in [
        ("owner", json!(1)),
        ("target", json!(1)),
        ("contact_clock", json!(1)),
        ("amount", json!(7)),
    ] {
        let before = own_tp.events[6][field].clone();
        own_tp.events[6][field] = value;
        assert!(equivalent(&tp_drain, &own_tp).is_err());
        own_tp.events[6][field] = before;
    }
    own_tp.events[6]["amount"] = json!(7);
    for frame in &mut own_tp.frames[1..] {
        frame["actors"][0]["tp"] = json!(991);
    }
    assert!(equivalent(&tp_drain, &own_tp).is_err());
    own_tp.events[6]["amount"] = json!(2);
    for frame in &mut own_tp.frames[1..] {
        frame["actors"][0]["tp"] = json!(986);
    }
    own_tp.events.push(own_tp.events[6].clone());
    assert!(equivalent(&tp_drain, &own_tp).is_err());
    own_tp.events.pop();
    assert!(equivalent(&tp_drain, &own_tp).is_ok());
}

#[test]
fn critical_feedback_and_guard_outcomes_are_attributed_to_each_hit() {
    let mut missing_range = sample_attack();
    missing_range.events[3]
        .as_object_mut()
        .unwrap()
        .remove("damage_range");
    assert!(equivalent(&missing_range, &missing_range).is_err());
    let mut critical = sample_attack();
    critical.events[3]["hp_change"] = json!(-16);
    critical.events[3]["critical"] = json!(true);
    let flash = json!({"kind":"program_started","owner":0,"bank":"common","program":16,"clock":0,"presentation_clock":0});
    critical.events.push(flash.clone());
    assert!(equivalent(&critical, &sample_attack()).is_ok());
    assert!(equivalent(&sample_attack(), &critical).is_ok());
    let mut missing = critical.clone();
    missing.events.pop();
    assert!(equivalent(&missing, &sample_attack()).is_err());
    let mut spurious = sample_attack();
    spurious.events.push(flash);
    assert!(equivalent(&sample_attack(), &spurious).is_err());
    for field in ["owner", "clock", "presentation_clock", "program", "bank"] {
        let mut misplaced = critical.clone();
        misplaced.events.last_mut().unwrap()[field] = json!(99);
        assert!(equivalent(&misplaced, &sample_attack()).is_err());
    }
    let mut ambiguous = sample_attack();
    ambiguous.events[3]["damage_branches"]["critical"] = json!([8, 12]);
    ambiguous.events[3]["critical"] = Value::Null;
    let mut native_critical = critical;
    native_critical.events[3]["hp_change"] = json!(-10);
    assert!(equivalent(&ambiguous, &sample_attack()).is_ok());
    assert!(equivalent(&ambiguous, &native_critical).is_err());
    for (mode, outcome) in [
        ("normal", "normal"),
        ("special", "special"),
        ("normal", "broken"),
    ] {
        let mut guarded = sample_attack();
        guarded.setup["recipient_input"] = json!({"actor":1,"mode":mode});
        guarded.events[3]["guard"] = json!(outcome);
        let mut guarded_critical = guarded.clone();
        guarded_critical.events[3]["hp_change"] = json!(-16);
        assert!(equivalent(&guarded, &guarded_critical).is_ok());
        assert!(equivalent(&guarded_critical, &guarded).is_ok());
        guarded_critical.events[3]["hp_change"] = json!(-13);
        assert!(equivalent(&guarded, &guarded_critical).is_err());
        guarded_critical.events[3]["hp_change"] = json!(-16);
        guarded_critical.events[3]["critical"] = json!(true);
        assert!(equivalent(&guarded, &guarded_critical).is_err());
        guarded_critical.events[3]["critical"] = json!(false);
        guarded_critical.events[3]["guard"] = Value::Null;
        assert!(equivalent(&guarded, &guarded_critical).is_err());
    }
    for outcome in [json!("broken"), Value::Null] {
        let mut source = sample_attack();
        source.setup["recipient_input"] = json!({"actor":1,"mode":"normal"});
        source.events[3]["guard"] = outcome.clone();
        let mut native = source.clone();
        assert!(equivalent(&source, &native).is_ok());
        native.events[3]["guard"] = json!("normal");
        assert!(equivalent(&source, &native).is_err());
        for mode in ["attack", "stick"] {
            source.setup["recipient_input"]["mode"] = json!(mode);
            native = source.clone();
            assert_eq!(equivalent(&source, &native).is_ok(), outcome.is_null());
        }
    }
}
