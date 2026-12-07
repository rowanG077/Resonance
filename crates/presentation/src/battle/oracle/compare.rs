use super::{
    Observation, Trace, Witness, attached_effects, ballistic_particles,
    contact_damage::Bounds,
    effect_pitch,
    observation::{Clock, TraceIndex},
    projectile_random, reaction, recoil, support,
};
use anyhow::{Context as ContextExt, Result, ensure};
use resonance_battle::conditions::{Condition, ConditionSet, MAGICAL_AILMENTS, PHYSICAL_AILMENTS};
use resonance_content::battle_action::HitCondition;
use resonance_content::observe;
use resonance_content::requirements;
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

impl Baseline {
    fn ages<'a>(&'a self, frame: &'a Value) -> impl Iterator<Item = u64> + 'a {
        frame["programs"]
            .as_array()
            .into_iter()
            .flatten()
            .filter(|row| {
                observes!(
                    row,
                    owner = self.owner,
                    bank = self.bank,
                    program = self.program
                )
            })
            .filter_map(|row| row["age"].as_u64())
    }

    // Only programs still active at the observed clock can explain an
    // uninitialized particle. Repeated delays represent independent births.
    fn pending(&self, age: u64) -> usize {
        if let Some(scenery) = &self.scenery {
            return usize::from(age == 1 && scenery.spawn_offsets.contains(&0));
        }
        let Some(scheduler) = &self.scheduler else {
            return 0;
        };
        if scheduler.pending_ages.is_empty() {
            return usize::from(
                age == 0
                    && scheduler.program_end == 0
                    && scheduler.observed_start_age == 0
                    && scheduler.spawn_offsets == [0],
            );
        }
        if age == 0 || age > scheduler.program_end.saturating_add(1) {
            return 0;
        }
        scheduler
            .pending_ages
            .iter()
            .filter(|&&at| at == age)
            .count()
    }

    fn active_at_start(&self, trace: &Trace) -> bool {
        let (end, age) = match (&self.scheduler, &self.scenery) {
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
        let start = self
            .observed_starts
            .iter()
            .copied()
            .filter(|&at| at <= tick)
            .max();
        let age = start.and_then(|start| (tick - start).checked_add(age));
        registered_baseline(self, &trace.setup)
            && age.is_some_and(|age| age <= end && self.ages(frame).any(|at| at == age))
    }
}

fn baseline_particles(frame: &Value, baseline: &[Baseline], final_frame: bool) -> Result<Vec<u64>> {
    let mut counts = vec![0; baseline.len()];
    let mut pending = vec![0; baseline.len()];
    for particle in frame.rows("particles")? {
        let Some((index, entry)) = baseline.iter().enumerate().find(|(_, entry)| {
            observes!(
                particle,
                owner = entry.owner,
                bank = entry.bank,
                member = entry.member
            )
        }) else {
            ensure!(
                !final_frame,
                "visible particle cleanup not observed outside the proven baseline"
            );
            continue;
        };
        if !particle["model"].is_null() {
            requirements!("baseline model lacks a matching complete effect observation" =>
                particle["model"]["world"].as_array().is_some_and(|world|
                    world.len() == 12 && world.iter().all(Value::is_number)),
                frame["effect_models"].as_array().is_some_and(|models|
                    models.iter().any(|model| particle_matches(particle, model)))
            );
        }
        if particle["initialized"] == true {
            counts[index] += 1;
        } else {
            pending[index] += 1;
            let allowance: usize = entry.ages(frame).map(|age| entry.pending(age)).sum();
            requirements!("uninitialized baseline particle is outside its proven birth phase" =>
                pending[index] <= allowance, observes!(particle, initialized = false, age = 0)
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
        requirements!("native tail lacks observed complete cleanup" =>
            cleanup["source_frames"] == source.frames.len(),
            cleanup["tail_frames"] == native.frames.len() - source.frames.len(),
            observes!(cleanup, complete = true, budget_exhausted = false),
            [
                    "remaining_projectiles",
                    "remaining_programs",
                    "remaining_particles"
                ]
                .iter()
                .all(|key| cleanup[*key] == 0)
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
    recoil: Option<recoil::QualifiedRecoil>,
    reactions: reaction::QualifiedReactions,
    hidden: BTreeSet<u64>,
    models: effect_pitch::Validated,
    ballistic: [ballistic_particles::Validated; 2],
    baseline: Vec<Baseline>,
}

impl<'a> Rules<'a> {
    fn admit(source: &'a Trace, native: &'a Trace) -> Result<Self> {
        let shots = projectile_random::validate(source, native)?;
        Ok(Self {
            traces: [source, native],
            onset: [source.onset()?, native.onset()?],
            // Incomplete recoil evidence keeps strict world-position comparison.
            recoil: recoil::validate(source, native, &shots).ok(),
            shots,
            stationary: projectile_random::stationary_area_targets(source, native)?,
            reactions: reaction::validate(source, native)?,
            hidden: hidden_fixture_actors(source, native),
            models: effect_pitch::validate(source, native)?,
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
            let rows = frame.optional_rows(field)?;
            requirements!("invalid {field} observation" => rows.iter().all(Value::is_object));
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
        if let Some(recoil) = &self.recoil {
            recoil.canonicalize(side, index, actor);
        }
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
        let mut rows = Vec::new();
        for observed in effect_models(frame)? {
            if observed["attachment"]["projectile"]
                .as_u64()
                .is_some_and(|id| self.shots.model_lifetimes.contains(&id))
            {
                continue;
            }
            let mut model = observed.clone();
            if let Some(world) = self.shots.canonical_world(frame, &model)? {
                model["model"]["world"] = json!(world);
            }
            self.shots
                .canonicalize_trail_model(side, frame, &mut model)?;
            attached_effects::canonicalize(source, index, side == 0, &mut model)?;
            let ordinal = self.models.attached[side].get(&effect_key(&model)?);
            effect_pitch::canonicalize(&mut model, &self.models.rotations[side], index)?;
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
        requirements! {
            "periodic baseline lacks independent finite recurrence observations" =>
                entry.lifetime > 0, entry.interval > 0,
                (entry.observed_starts.len() >= 3
                    || (entry.observed_starts.len() >= 2
                        && registered_baseline(entry, &source.setup))),
                entry
                    .observed_starts
                    .windows(2)
                    .all(|pair| pair[1].checked_sub(pair[0]) == Some(entry.interval)),
                entry.bank.len() == 64, entry.bank.bytes().all(|byte| byte.is_ascii_hexdigit());
            "periodic baseline lacks a compared program emission" =>
                source
                    .program_starts(entry.owner, &entry.bank, entry.program)
                    .next()
                    .is_some()
                    || entry.active_at_start(source);
        }
        if let Some(scenery) = &entry.scenery {
            let ready = source.setup.required("ready_ambient_effect")?;
            requirements!("scenery baseline differs from its finite ready declaration" =>
                entry.owner == 0,
                observes!(
                    ready,
                    bank = entry.bank,
                    program = entry.program,
                    interval = entry.interval,
                    program_end = scenery.program_end
                ),
                scenery.program_end > 0, !scenery.spawn_offsets.is_empty(),
                scenery
                    .spawn_offsets
                    .iter()
                    .all(|&at| at <= scenery.program_end),
                scenery
                    .spawn_offsets
                    .windows(2)
                    .all(|pair| pair[0] <= pair[1])
            );
        }
    }
    Ok(baseline)
}

fn hidden_fixture_actors(source: &Trace, native: &Trace) -> BTreeSet<u64> {
    let setup = &source.setup;
    let hidden = |model: &Value| {
        let actor = model["actor"].as_u64()?;
        let initial = setup["initial_battle"]["actors"]
            .as_array()?
            .get(actor as usize)?;
        let proof = select!(setup["ready_model_observations"].as_array()?, actor).next()?;
        let ready = native.setup["ready_models"].as_array()?;
        // Revival clears the native visibility override. A missing or
        // repeated observation also invalidates the initial hidden status.
        let dead = |frame: &Value| {
            frame["actors"]
                .as_array()
                .and_then(|actors| select!(actors, actor).only())
                .is_some_and(|row| row["hp"] == 0)
        };
        (setup["owner"] != actor
            && model["defeated_hidden"] == true
            && proof["status"].as_u64()? & 4 != 0
            && proof["source_slot"] == initial["slot"]
            && observes!(initial, hp = 0, side = 1)
            && initial["action"][0] == 18
            && initial["action"][4] == 16
            && select!(ready, actor, defeated_hidden = true)
                .next()
                .is_some()
            && source.frames.iter().chain(&native.frames).all(dead))
        .then_some(actor)
    };
    setup["ready_models"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(hidden)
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
fn contact_history(trace: &Trace) -> Result<Option<(Trace, Value)>> {
    let Some(history) = trace.setup.get("chain_history") else {
        return Ok(None);
    };
    let mut frames = history.rows("frames")?.to_vec();
    ensure!(!frames.is_empty(), "empty chain vital history");
    let start = trace.onset()?;
    let first = frames[0].frame_clock()?;
    requirements!("chain history does not precede admission" =>
        first.presentation < start.presentation, first.combat < start.combat
    );
    // Historical HP varies with damage rolls. The clocks, TP and every other
    // actor column still belong to the exact comparison.
    let mut vitals = Vec::new();
    for frame in &frames {
        let mut actors = frame.rows("actors")?.to_vec();
        for actor in &mut actors {
            actor
                .as_object_mut()
                .context("invalid chain actor")?
                .remove("hp");
        }
        let offset = |key, tick| -> Result<i64> {
            frame
                .signed(key)?
                .checked_sub(i64::try_from(tick)?)
                .context("chain clock overflow")
        };
        vitals.push(json!({
            "clock":offset("combat_tick", start.combat)?,
            "presentation_clock":offset("presentation_tick", start.presentation)?,
            "actors":actors
        }));
    }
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
    let extended = Trace {
        case: trace.case.clone(),
        setup: trace.setup.clone(),
        frames,
        events,
        ..Trace::default()
    };
    Ok(Some((extended, Value::Array(vitals))))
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
    let (source, native) = match &histories {
        [None, None] => (source, native),
        [Some((source, left)), Some((native, right))] => {
            equal(left, right, "chain prelude vitals")?;
            (source, native)
        }
        _ => anyhow::bail!("chain history scope differs"),
    };
    requirements!("native contact inputs lack independent envelope normalization" =>
        observes!(native.setup, contact_damage_observations=true, contact_damage_normalized=true)
    );
    let recipient_input = source.setup.get("recipient_input");
    requirements!("recipient input differs" =>
        recipient_input == native.setup.get("recipient_input")
    );
    let mut events = [
        canonical_events(&source.events)?,
        canonical_events(&native.events)?,
    ];
    super::acid_rain::retain_gameplay(source, native, &mut events)?;
    requirements!("condition catalogue differs" =>
        source.setup["catalogue"] == native.setup["catalogue"]
    );
    for (trace, rows) in [source, native].into_iter().zip(&mut events) {
        let index = trace.index();
        validate_contact_outcomes(&index, rows)?;
        validate_poison_pulses(&index, rows)?;
        optional_enemy_conditions(trace, rows)?;
    }
    optional_seal_conditions(source, native, &mut events)?;
    for program in source
        .setup
        .optional_rows("immediate_end_programs")
        .context("invalid immediate-END programs")?
    {
        let bank = program.required("bank")?;
        let member = program.required("program")?;
        requirements!("program lacks an exact immediate-END instruction" =>
            bank.as_str()
                .is_some_and(|bank| bank.len() == 64
                    && bank.bytes().all(|byte| byte.is_ascii_hexdigit())),
            member.is_u64(),
            program.required("first_command")?
                == &serde_json::json!([0, 0, 254, 0, 0, 0])
        );
        let allocation = |event: &Value| {
            event["kind"] == "program_started"
                && &event["bank"] == bank
                && &event["program"] == member
        };
        requirements!("immediate-END program has no observed start" =>
            source.events.iter().any(allocation)
        );
        // Source bytes prove this allocation has no operation. Keep all
        // emissions, actor state, timing and complete-retirement checks.
        for events in &mut events {
            events.retain(|event| !allocation(event));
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
    requirements!("attributed contact count differs" => hits[0].len() == hits[1].len());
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
            let mode: super::fixture_control::Mode = input.read("mode")?;
            requirements!("contact did not observe the requested recipient guard" =>
                input["mode"].is_string(), mode.permits(source.required("guard")?),
                source.required("target")? == input.required("actor")?
            );
        } else {
            ensure!(
                source.get("guard").is_none(),
                "guard contact lacks its input fixture"
            );
        }
        let guarded = !source["guard"].is_null();
        let protected = source.get("protection").is_some();
        if protected {
            requirements!("protected contact lacks matched observed protection and exact zero damage bounds" =>
                matches!(source["protection"].as_str(), Some("recovery" | "down_window_closed")),
                native["protection"] == source["protection"],
                select!(actors, actor=source["target"], side=0).next().is_some(),
                !guarded, source["critical"] == false, native["critical"] == false
            );
        }
        // Independent contact-time inputs are mandatory. Never judge a native
        // contact against the source envelope, even when both branches overlap.
        let branch =
            |hit: &Value| Bounds::observe(hit)?.infer(-hit.number("hp_change")?, protected);
        let inferred = branch(source)?;
        let observed: Option<bool> = source.read("critical")?;
        requirements!("source critical feedback disagrees with its contact outcome" =>
            observed == if guarded { Some(false) } else { inferred }
        );
        let actual = branch(native)?;
        let native_critical = native.read::<bool>("critical")?;
        requirements!("native damage disagrees with its critical or guard outcome" =>
            native["damage_inputs"].is_object(),
            if guarded { !native_critical } else { actual.is_none_or(|value| value == native_critical) }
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
        requirements!("ambiguous randomized contact feedback pairing" =>
            native_keys
                .insert(key(native)?, source_key)
                .is_none_or(|old| old == source_key)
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

fn vital(frame: &Value, id: &Value, field: &str) -> Option<i64> {
    frame.actor(id.clone())?[field].as_i64()
}

/// Only adjacent samples on both observed clocks can witness a change.
fn vital_transition(
    timeline: &TraceIndex,
    target: &Value,
    field: &str,
    at: (u64, u64),
) -> Result<(i64, i64)> {
    let index = timeline
        .at(at)
        .filter(|&index| index > 0)
        .context("missing adjacent observations")?;
    let read = |index: usize| {
        vital(&timeline.trace.frames[index], target, field)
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

fn validate_contact_outcomes(timeline: &TraceIndex, events: &[Value]) -> Result<()> {
    let trace = timeline.trace;
    for (index, outcome) in events.iter().enumerate().filter(|(_, event)| {
        matches!(
            event["kind"].as_str(),
            Some("knockdown_impact" | "hp_drained" | "tp_drained")
        )
    }) {
        let tp_drain = outcome["kind"] == "tp_drained";
        let drain = outcome["kind"] == "hp_drained" || tp_drain;
        requirements!("contact outcome lacks its supported observation" =>
            if drain {
                trace.drain().is_some_and(|(_, kind)| outcome["kind"] == kind)
                    && observes!(outcome, target = outcome["owner"], owner = trace.setup["owner"])
            } else {
                trace.setup["knockdown_impacts"] == true
            }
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
        requirements! {
            "outcome does not follow its latest attributed contact" =>
                observes!(
                    contact,
                    kind = "hit",
                    owner = outcome["owner"],
                    action = outcome["action"]
                ),
                contact.get("invocation") == outcome.get("invocation"),
                contact.event_clock()? == cause,
                cause < clock;
            "outcome contact is ambiguous" =>
                select!(events, kind = "hit")
                    .filter(|event| (!drain || event["owner"] == contact["owner"])
                        && event["target"] == contact["target"]
                        && event.event_clock().ok() == Some(cause))
                    .count()
                    == 1;
        }
        let damage = contact
            .required("hp_change")?
            .as_i64()
            .and_then(i64::checked_neg)
            .context("invalid outcome contact damage")?;
        let amount = outcome.signed("amount")?;
        let target = &outcome["target"];
        let field = if tp_drain { "tp" } else { "hp" };
        let (before, observed) = vital_transition(timeline, target, field, clock)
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
        requirements!("contact outcome amount differs from its own damage" =>
            damage > 0, amount > 0, amount == expected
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
        requirements!("contact outcome differs from its observed vital transition" =>
            before >= i64::from(!tp_drain), observed == after
        );
    }
    Ok(())
}

fn applies(change: &Value, pulse: &Value) -> bool {
    change.agrees(pulse, &["owner", "target", "action"])
        && change.condition_transition(&pulse["condition"]) == Some((false, true))
}

fn validate_poison_pulses(timeline: &TraceIndex, events: &[Value]) -> Result<()> {
    let trace = timeline.trace;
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
                    && event
                        .condition_transition(&pulse["condition"])
                        .is_none_or(|(before, after)| before != after)
            })
            .max_by_key(|event| event.event_clock().ok())
            .context("poison pulse lacks its application")?;
        requirements! {
            "poison pulse is not bound to its condition application" => applies(applied, pulse);
            "poison pulse lacks its independent feedback emission" =>
                select!(
                        events,
                        kind = "program_started",
                        owner = pulse["target"],
                        bank = trace.setup["common_effect_bank"],
                        program = 44
                    )
                    .filter(|event| event.event_clock().ok() == Some(at))
                    .count()
                        == 1;
        }
        let target = &pulse["target"];
        let (before, observed) = vital_transition(timeline, target, "hp", at)
            .context("poison pulse lacks adjacent HP observations")?;
        let maximum = vital(&trace.setup, target, "max_hp").context("missing poison maximum HP")?;
        let amount = pulse.signed("amount")?;
        requirements!("poison amount differs from its percentage and nonlethal HP cap" =>
            maximum > 0, maximum <= i64::from(i32::MAX),
            before > 1,
            amount > 0, amount == (maximum * percent / 100).max(1).min(before - 1)
        );
        let after = concurrent_damage(events, target, at, before - amount)
            .context("invalid concurrent poison contact")?;
        requirements!("poison pulse differs from its observed HP transition" => observed == after);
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
    requirements!("seal callback witnesses differ" =>
        source.setup["chance_effects"] == native.setup["chance_effects"]
    );
    // Strike-route seals are guaranteed. A registration cannot turn them into
    // optional outcomes, even if a malformed fixture supplies one.
    let index: u16 = source.case.rsplit(':').next().unwrap().parse()?;
    let definition = super::content_evidence::technique(source, index)?;
    if definition["learning"]["route"] == "strike" || definition["capabilities"]["spell"] != false {
        return Ok(());
    }
    requirements!("overlapping seal recipes need separate attribution" => bindings.len() == 1);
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
    let actor = |id: &Value| trace.setup.actor(id.clone());
    let owner = actor(&binding["owner"]).context("missing seal actor")?;
    let mut removed = Vec::new();
    let mut births = BTreeMap::<(u64, u64, u64), (usize, u64)>::new();
    let mut seen = BTreeSet::new();
    for attempt in attempts {
        let clock = attempt.event_clock()?;
        ensure!(seen.insert(clock), "duplicate seal callback attempt");
        let target = actor(&attempt["target"]).context("missing seal victim")?;
        requirements!("seal callback targets an ally" => target["side"] != owner["side"]);
        let hit = select!(
            events,
            kind = "hit",
            owner = binding["owner"],
            target = attempt["target"],
            clock = attempt["contact_clock"]
        )
        .filter(|event| event["hp_change"].as_i64().is_some_and(|amount| amount < 0))
        .witness("seal callback lacks its unique damaging contact")?;
        let contact = hit.event_clock()?;
        let melee = hit["projectile"].is_null();
        requirements! {
            "seal callback has the wrong contact phase" =>
                contact.0 < clock.0, contact.1 < clock.1,
                (melee || clock == (contact.0 + 1, contact.1 + 1));
            "seal callback lacks its action admission" =>
                events.iter().any(|event| observes!(
                    event,
                    kind = "started",
                    owner = binding["owner"],
                    action = hit["action"],
                    clock = 0
                ));
        }
        let emitted = programs.remove(&clock);
        requirements!("seal source success differs from its callback witness" =>
            !source || attempt["emitted"].as_bool() == Some(emitted)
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
            requirements!("seal changed the wrong condition or attribution" =>
                observes!(change, owner = binding["owner"], action = hit["action"]),
                change.read::<ConditionSet>("before")? == before,
                change.read::<ConditionSet>("after")? == after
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
    let lives = trace.particles(|particle| {
        particle.agrees(binding, &["owner", "bank"])
            && recipe
                .iter()
                .any(|&(_, member, _)| particle["member"] == member)
    })?;
    let mut actual = BTreeMap::<(u64, u64, u64), usize>::new();
    for life in lives.values() {
        let life = &life.samples;
        let initialized = life
            .iter()
            .position(|sample| sample.row["initialized"] == true)
            .context("seal feedback never initializes")?;
        requirements!("seal feedback has repeated uninitialized visits" => initialized <= 1);
        let clock = life[initialized].clock;
        let first = life[initialized].row;
        let member = first.uint("member")?;
        let key = (clock.0, clock.1, member);
        let &(_, lifetime) = expected
            .get(&key)
            .context("seal feedback has no success-program birth")?;
        if initialized == 1 {
            requirements!("seal feedback has an unbound allocation phase" =>
                life[0].clock == (clock.0 - 1, clock.1 - 1), life[0].row["age"] == 0
            );
        }
        let live = &life[initialized..];
        requirements!("seal feedback has the wrong finite lifetime" =>
            live.len() as u64 == lifetime
        );
        for (index, sample) in live.iter().enumerate() {
            let particle = sample.row;
            let age = index as u64 + 1;
            requirements!("seal feedback identity, age or model changed" =>
                sample.clock == (clock.0 + age - 1, clock.1 + age - 1),
                observes!(particle, age, initialized = true, member),
                particle["model"].is_null()
            );
            equal(
                &first["origin"],
                &particle["origin"],
                "detached seal feedback origin",
            )?;
        }
        *actual.entry(key).or_default() += 1;
    }
    requirements!("seal feedback births differ from its success programs" =>
        actual
            == expected
                .iter()
                .map(|(&key, &(count, _))| (key, count))
                .collect()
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
        ], assessment: json!({}), ..Trace::default()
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
    assert_eq!(accepted, [0, 1, 7].map(|i| trace.events[i].clone()));
    rejects!(
        trace,
        wrong,
        validate(&wrong, &mut wrong.events.clone()),
        wrong.events[1]["hp_change"] = json!(0),
        wrong.events[2]["target"] = json!(0),
        wrong.events[2]["after"] = json!(["attack_down"]),
        wrong.events[3]["clock"] = json!(3),
        wrong.events[5]["clock"] = json!(6),
        wrong.events.push(trace.events[3].clone()),
        wrong.frames[10]["particles"][0]["age"] = json!(99),
        wrong.frames[33].entries("particles").clear(),
    );
    // Without an optional callback registration, a guaranteed condition remains
    // an exact event comparison. Recorded random inputs remain exact as well.
    let mut pair = [trace.events.clone(), trace.events.clone()];
    optional_seal_conditions(&trace, &trace, &mut pair).unwrap();
    assert_eq!(pair[0], trace.events);
    let mut wrong = trace.clone();
    wrong.frames[33].entries("particles").clear();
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
    use super::{EnemyEvent::*, Op};
    let authored = attack
        .events
        .iter()
        .filter_map(|(at, event)| {
            let rule = match event {
                Contact(contact) => Affliction::Hit(contact.hit.condition?, Some(contact.duration)),
                Projectile { hit, .. } => Affliction::Hit(hit.condition?, None),
                Command(Op::AfflictOpponents { groups, .. }) => Affliction::Groups(groups),
                _ => return None,
            };
            Some((u64::from(*at), rule))
        })
        .collect::<Vec<_>>();
    optional_contact_conditions(trace, &authored, events)
}

enum Affliction<'a> {
    Hit(HitCondition, Option<u16>),
    Groups(&'a [Vec<Condition>]),
}

fn chance_hit(
    hit: &Value,
    added: Condition,
    authored: &[(u64, Affliction)],
    events: &[Value],
) -> bool {
    authored.iter().any(|&(at, ref rule)| {
        let Affliction::Hit(condition, duration) = rule else {
            return false;
        };
        if condition.condition != added || !matches!(condition.chance, 1..=99) {
            return false;
        }
        match duration {
            Some(duration) => {
                hit["projectile"].is_null()
                    && hit["clock"]
                        .as_u64()
                        .is_some_and(|clock| (at..at + u64::from(*duration)).contains(&clock))
            }
            None => {
                !hit["projectile"].is_null()
                    && select!(events, kind = "projectile_started", clock = at)
                        .any(|birth| birth.agrees(hit, &["owner", "action", "projectile"]))
            }
        }
    })
}

/// Pauses, cures and poison rearming need their own observed clock contract.
/// Only normalize an uninterrupted first cycle.
fn first_poison_cycle(trace: &Trace, events: &[Value], change: &Value) -> Option<bool> {
    let poison = || {
        change["after"]
            .as_array()
            .unwrap()
            .iter()
            .filter(|value| matches!(value.as_str(), Some("poison_mild" | "poison_severe")))
    };
    if poison().next().is_none() {
        return Some(true);
    }
    let onset = trace.frames.first()?["combat_tick"].as_u64()?;
    let end = trace.frames.last()?["combat_tick"].as_u64()?;
    let applied = change["clock"].as_u64()?;
    let elapsed = end.checked_sub(onset.checked_add(applied)?)?;
    let uninterrupted = trace.frames.windows(2).all(|pair| {
        pair[0]["combat_tick"]
            .as_u64()
            .and_then(|at| at.checked_add(1))
            == pair[1]["combat_tick"].as_u64()
    }) && trace.frames.iter().all(|frame| {
        frame["actors"].as_array().is_some_and(|actors| {
            actors
                .iter()
                .all(|actor| actor["time_stop"].as_u64().unwrap_or(0) == 0)
        })
    });
    let cured = select!(
        events,
        kind = "condition_changed",
        target = change["target"]
    )
    .filter(|later| later["clock"].as_u64() > Some(applied))
    .any(|later| {
        later["after"]
            .as_array()
            .is_some_and(|values| poison().any(|p| !values.contains(p)))
    });
    Some(elapsed <= 301 && uninterrupted && !cured)
}

fn optional_contact_conditions(
    trace: &Trace,
    authored: &[(u64, Affliction)],
    events: &mut Vec<Value>,
) -> Result<()> {
    let owner = &trace.setup["owner"];
    let side = |actor: &Value| trace.setup.actor(actor.clone()).map(|row| &row["side"]);
    let mut applications = Vec::new();
    for change in select!(events, kind = "condition_changed", owner = *owner) {
        if !select!(events, kind = "started", owner = *owner, clock = 0)
            .any(|start| start["action"] == change["action"])
        {
            continue;
        }
        let before: ConditionSet = change.read("before")?;
        let after: ConditionSet = change.read("after")?;
        let Some(added) = after
            .without(before)
            .iter()
            .only()
            .filter(|_| before.without(after).is_empty())
        else {
            continue;
        };
        let permitted = select!(events, kind = "hit").any(|hit| {
            hit.agrees(
                change,
                &["owner", "target", "action", "clock", "presentation_clock"],
            ) && hit["hp_change"].as_i64().is_some_and(|amount| amount < 0)
                && side(&hit["owner"])
                    .zip(side(&hit["target"]))
                    .is_some_and(|(a, b)| a != b)
                && chance_hit(hit, added, authored, events)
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
    applications.retain(|change| first_poison_cycle(trace, events, change) == Some(true));
    let pulses: Vec<_> = select!(events, kind = "poison_pulse")
        .filter(|pulse| applications.iter().any(|change| applies(change, pulse)))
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
    let feedback = |event: &Value, pulse: &Value| {
        event["owner"] == pulse["target"]
            && event["bank"] == trace.setup["common_effect_bank"]
            && event.agrees(pulse, &["clock", "presentation_clock"])
    };
    let declaration = |event: &Value| {
        event["kind"] == "declaration_started" && event["member"].as_u64() == poison_member
    };
    for pulse in &pulses {
        ensure!(
            events
                .iter()
                .filter(|event| declaration(event) && feedback(event, pulse))
                .only()
                .is_some(),
            "poison pulse lacks its single feedback declaration"
        );
    }
    events.retain(|event| {
        !applications.contains(event)
            && !pulses.contains(event)
            && !((observes!(event, kind = "program_started", program = 44) || declaration(event))
                && pulses.iter().any(|pulse| feedback(event, pulse)))
    });
    Ok(())
}

// A grouped affliction is mandatory: each clean, living opponent receives one
// choice from every authored group. Only the choices are independently random.
fn authored_condition_groups(
    trace: &Trace,
    authored: &[(u64, Affliction)],
    events: &[Value],
) -> Result<Vec<Value>> {
    let mut applications = Vec::new();
    for &(at, ref rule) in authored {
        let Affliction::Groups(groups) = rule else {
            continue;
        };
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
        }) || !trace.uninterrupted()
        {
            continue;
        }
        let frame = at as usize;
        if frame >= trace.frames.len() {
            continue;
        }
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
            requirements!("affliction recipient lacks unchanged living HP" =>
                before > 0, before == after
            );
            let change = select!(
                events,
                kind = "condition_changed",
                owner = *owner,
                target = target["actor"],
                action = start["action"],
                clock = at,
                presentation_clock = at
            )
            .witness("required grouped affliction is missing or duplicated")?;
            let choices: Vec<Condition> = change.read("after")?;
            // A bijection excludes both ambiguous choices and repeated groups.
            let mut selected = BTreeSet::new();
            requirements!(
                "affliction does not select exactly one condition from each authored group" =>
                change["before"].as_array().is_some_and(Vec::is_empty),
                choices.len() == groups.len(),
                choices.iter().all(|choice| groups
                    .iter()
                    .enumerate()
                    .filter(|(_, group)| group.contains(choice))
                    .only()
                    .is_some_and(|(slot, _)| selected.insert(slot)))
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
            let present = |column: &str| {
                change[column]
                    .as_array()
                    .is_some_and(|values| values.iter().any(|value| value == condition))
            };
            if !present("after") || present("before") {
                continue;
            }
            let applied = change.uint("clock")?;
            for pulse in select!(pulses, target = change["target"], condition) {
                let elapsed = pulse
                    .uint("clock")?
                    .checked_sub(applied)
                    .context("poison precedes application")?;
                requirements!("poison pulse cadence or severity differs from its application" =>
                    elapsed >= 31,
                    (elapsed - 31) % 30 == 0,
                    active(&pulse["target"], condition, applied + elapsed)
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
                    requirements!("active poison is missing its scheduled pulse" =>
                        select!(pulses, target = change["target"], condition, clock).count() == 1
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
        assessment: json!({}),
        ..Trace::default()
    };
    let projectile = |chance| {
        [(
            18,
            Affliction::Hit(
                HitCondition {
                    condition: Condition::Heavy,
                    chance,
                    value: 0,
                },
                None,
            ),
        )]
    };
    let authored = projectile(50);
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
        let definition = projectile(chance);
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
        assessment: json!({}),
        ..Trace::default()
    };
    use Condition::*;
    let groups = [vec![Weak, Heavy], vec![AttackDown, DefenseDown]];
    let authored = [(1, Affliction::Groups(&groups))];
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
        assessment: json!({}),
        ..Trace::default()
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
    requirements!("unattributed HP change cannot establish a matched fixture" =>
        !trace.events.iter().any(|event| matches!(
            event["kind"].as_str(),
            Some("unattributed_hp_loss" | "unattributed_hp_gain")
        ))
    );
    if let Some((_, kind)) = trace.drain() {
        requirements!("seal drain was not observed" => trace.events_of(kind).next().is_some());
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
            requirements!("time stop already active at admission" => actor["time_stop"] == 0);
        }
    }
    let bindings = trace.setup.optional_rows("secondary_bodies")?;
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
                requirements! {
                    "invalid capture ownership" =>
                        capture.as_array().is_some_and(|link| link.len() == 2
                            && link[0] == owner
                            && link[1].is_boolean());
                    "captured recipient was not released" => !final_frame;
                }
                capture_observed = true;
            }
        }
        for actor in frame.rows("actors")? {
            for field in ["actor", "side", "hp", "tp", "position", "heading"] {
                ensure!(!actor[field].is_null(), "unknown actor {field}");
            }
            if stop {
                let ticks = actor.uint("time_stop")?;
                requirements!("time stop lacks observed countdown or complete thaw" =>
                    ticks <= u64::from(u16::MAX), (!final_frame || ticks == 0)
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
        let secondary = frame.optional_rows("secondary_models")?;
        requirements!("secondary controller count differs from its ready registration" =>
            secondary.len() == bindings.len()
        );
        for (model, binding) in secondary.iter().zip(bindings) {
            requirements!("secondary controller identity differs" =>
                model["actor"] == binding["actor"]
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
            requirements!("missing effect model transform" =>
                world.len() == 12, world.iter().all(Value::is_number)
            );
        }
    }
    requirements!("selected action did not capture its recipient" =>
        outcome != "capture" || capture_observed
    );
    let events = &trace.events;
    let started = select!(events, kind = "started", owner)
        .next()
        .context("no attributed action admission")?;
    let action = started.required("action")?;
    ensure!(!action.is_null(), "unknown admitted action");
    let scripted_defeat = trace.setup.get("self_defeat").is_some();
    let self_defeated = scripted_defeat
        || support_observation.is_some_and(|o| o.terminal == support::Terminal::SelfDefeated);
    if self_defeated {
        requirements! {
            "self-defeat terminal requires an authored attack or support action" =>
                outcome == "support" || scripted_defeat && outcome == "attack";
            "action did not reach its observed self-defeated terminal" =>
                select!(events, kind="self_defeated",owner, action=*action).next().is_some();
            "self-defeated support action lacks an attributed caster cost" =>
                scripted_defeat || select!(events, kind="self_cost", owner, target=owner, action=*action)
                    .any(|event|event["amount"].as_u64().is_some_and(|amount| amount>0));
            "self-defeated actor did not remain defeated through cleanup" =>
                select!(last.rows("actors")?,actor=owner).any(|actor| if scripted_defeat {
                    actor["defeated"] == true
                } else {
                    actor["hp"] == 0
                });
        }
    } else if outcome != "departure" {
        requirements! {
            "admitted action never recovered" =>
                select!(events,kind="recovery_started",action=*action).next().is_some();
            "actor never returned after recovery" =>
                select!(events,kind="returned",owner).next().is_some();
        }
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
                requirements!("gameplay projectile never retired" =>
                    select!(events,kind="projectile_expired",projectile=*id).next().is_some()
                );
            }
            _ => {}
        }
        let valid_recipient = outcome == "departure"
            || event["target"] == target
            || support_observation.is_some()
                && select!(actors, actor = event["target"]).any(|actor| {
                    &actor["side"] == owner_side || stop && event["kind"] == "time_stop_started"
                });
        let attributed = valid_recipient
            && event.agrees(started, &["owner", "action"])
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
    requirements!("empty authored presentation" =>
        !poses.is_empty() || !effects.is_empty() || expected["retained_pose"] == true
    );
    let owner = trace.setup.required("owner")?;
    // A retained pose is the first body clip in every active sample. Authored
    // poses need only be present long enough for that same clip to advance.
    let retained = if expected["retained_pose"] == true {
        Some(
            select!(trace.setup.rows("ready_models")?, actor = *owner)
                .next()
                .context("missing retained ready motion")?,
        )
    } else {
        None
    };
    let required = retained
        .map(|pose| (pose, true))
        .into_iter()
        .chain(poses.iter().map(|pose| (pose, false)));
    for (pose, retained) in required {
        let field = if retained || pose["first_bone"].is_null() {
            "models"
        } else {
            "partial_models"
        };
        let mut first = None;
        let mut advanced = false;
        for frame in active_frames(trace) {
            let mut candidates = select!(frame.rows(field)?, actor = *owner).peekable();
            if retained
                && candidates.peek().context("missing retained body motion")?["clip"]
                    != pose["clip"]
            {
                return Ok(false);
            }
            for model in candidates {
                if retained || model.agrees(pose, &["clip", "first_bone"]) {
                    let value = model.number("frame")?;
                    advanced |= *first.get_or_insert(value) != value;
                }
                if retained {
                    break;
                }
            }
        }
        if !advanced {
            return Ok(false);
        }
    }
    Ok(effects.iter().all(|effect| {
        select!(
            trace.events,
            kind = "program_started",
            owner = *owner,
            program = *effect
        )
        .next()
        .is_some()
    }))
}

fn active_frames(trace: &Trace) -> impl Iterator<Item = &Value> {
    trace
        .frames
        .iter()
        .filter(|frame| frame["action_age"].is_u64())
}

pub(super) fn moved_during_action(trace: &Trace) -> Result<bool> {
    let owner: usize = trace.setup.read("owner")?;
    let position = |frame: &Value| frame["actors"][owner].read::<[f32; 3]>("position");
    let initial = position(&trace.setup)?;
    for frame in active_frames(trace) {
        if position(frame)? != initial {
            return Ok(true);
        }
    }
    Ok(false)
}

pub(super) fn owned_harmful_condition(
    event: &Value,
    setup: &Value,
    action: &Value,
) -> Result<bool> {
    let (Some(owner), Some(target)) = (setup["owner"].as_u64(), setup["target"].as_u64()) else {
        return Ok(false);
    };
    if !action.is_u64()
        || !observes!(
            event,
            kind = "condition_changed",
            owner,
            target,
            action = *action
        )
    {
        return Ok(false);
    }
    let actors = setup.rows("actors")?;
    let side = |id: u64| select!(actors, actor = id).next()?["side"].as_u64();
    if !side(owner).zip(side(target)).is_some_and(|(a, b)| a != b) {
        return Ok(false);
    }
    let before: ConditionSet = event.read("before")?;
    let after: ConditionSet = event.read("after")?;
    Ok(after.without(before).intersects(
        PHYSICAL_AILMENTS
            .union(MAGICAL_AILMENTS)
            .union(ConditionSet::of(&[Condition::RecoveryDown])),
    ))
}

/// Particle motion and geometry use the standard trace tolerance. Compare
/// coordinates directly so nonfinite arithmetic cannot serialize to null.
pub(super) fn near(actual: impl Into<f64>, expected: impl Into<f64>, label: &str) -> Result<()> {
    let (actual, expected) = (actual.into(), expected.into());
    requirements!("{label}: {actual} != {expected}" =>
        actual.is_finite(), expected.is_finite(), (actual - expected).abs() <= 0.01
    );
    Ok(())
}

pub(super) fn axes<T: Into<f64>, const N: usize>(
    actual: [T; N],
    expected: [T; N],
    label: &str,
) -> Result<()> {
    for (index, (a, b)) in actual.into_iter().zip(expected).enumerate() {
        near(a, b, label).with_context(|| format!("{label}[{index}]"))?;
    }
    Ok(())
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
        setup: json!({"formation":2,"arena":13,"owner":0,"target":1,"common_effect_bank":"common",
            "contact_damage_observations":true,"contact_damage_normalized":true,
            "actors":[{"actor":0,"side":0,"conditions":[]},{"actor":1,"side":1,"conditions":[]}]}),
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
            json!({"kind":"hit","owner":0,"target":1,"projectile":null,"action":1,"hp_change":-10,"damage_inputs":{},
            "damage_range":[8,18],"damage_branches":{"ordinary":[8,12],"critical":[15,18]},"critical":false,"clock":0,"presentation_clock":0}),
            json!({"kind":"recovery_started","owner":0,"action":1,"clock":0,"presentation_clock":0}),
            json!({"kind":"returned","owner":0,"clock":0,"presentation_clock":0}),
        ],
        assessment: json!({"outcome":"attack"}),
        ..Trace::default()
    }
}

// Only fixtures may be edited this way. The oracle itself always checks the
// separately reported particle and model observations before comparison.
trait FixtureFrame {
    fn merge(&mut self, fields: Value);
    fn omit(&mut self, field: &str);
    fn entries(&mut self, field: &str) -> &mut Vec<Value>;
    fn sync_model(&mut self, instance: usize);
    fn transform(&mut self, instance: usize, cell: usize, value: impl Into<Value>);
    fn height(&mut self, instance: usize, value: usize);
    fn spin(&mut self, yaw: f32);
}
impl FixtureFrame for Value {
    fn merge(&mut self, fields: Value) {
        self.as_object_mut()
            .expect("fixture row")
            .extend(fields.as_object().expect("fixture fields").clone());
    }
    #[track_caller]
    fn omit(&mut self, field: &str) {
        let row = self.as_object_mut().expect("fixture row");
        assert!(row.remove(field).is_some(), "fixture already lacks {field}");
    }
    fn entries(&mut self, field: &str) -> &mut Vec<Value> {
        self[field].as_array_mut().expect("fixture row list")
    }
    fn sync_model(&mut self, instance: usize) {
        self["particles"][instance]["model"] = self["effect_models"][instance]["model"].clone();
    }
    fn transform(&mut self, instance: usize, cell: usize, value: impl Into<Value>) {
        self["effect_models"][instance]["model"]["world"][cell] = value.into();
        self.sync_model(instance);
    }
    fn height(&mut self, instance: usize, value: usize) {
        self["particles"][instance]["offset"][1] = json!(value);
        self.transform(instance, 7, value);
    }
    fn spin(&mut self, yaw: f32) {
        let particle = &mut self["particles"][0];
        let mut angles: [f32; 3] = particle.read("angles").unwrap();
        angles[1] = yaw;
        particle["angles"] = json!(angles);
        let world = &mut self["effect_models"][0]["model"]["world"];
        let position = [3, 7, 11].map(|i| world[i].as_f64().unwrap() as f32);
        *world = birth_matrix(angles, position, [0.4, 0.5, 0.7]);
        self.sync_model(0);
    }
}

fn birth_matrix([pitch, yaw, roll]: [f32; 3], position: [f32; 3], scale: [f32; 3]) -> Value {
    use bevy::math::{EulerRot::ZYX, Mat4, Quat, Vec3};
    let [x, y, z] = [pitch, yaw, roll].map(f32::to_radians);
    let matrix = Mat4::from_scale_rotation_translation(
        Vec3::from_array(scale),
        Quat::from_euler(ZYX, z, y, x),
        Vec3::from_array(position),
    );
    json!(super::affine(matrix.to_cols_array_2d()))
}

impl Trace {
    // Change the allocation and enumeration order while preserving associations.
    fn reordered(&self) -> Self {
        let mut copy = self.clone();
        for frame in &mut copy.frames {
            let models = frame.entries("effect_models");
            let count = models.len() as u64;
            models.reverse();
            for model in models {
                model["ordinal"] = json!(count + 1 - model.uint("ordinal").unwrap());
            }
            let particles = frame.entries("particles");
            particles.reverse();
            for particle in particles {
                particle["id"] = json!(10 + particle.uint("id").unwrap());
            }
        }
        copy
    }

    fn birth(&mut self) -> &mut Value {
        &mut self.setup["effect_random_births"][0]
    }

    fn set_slot(&mut self, slot: u32) {
        for frame in &mut self.frames[..2] {
            frame["particles"][0]["model_slot"] = json!(slot);
        }
    }

    // Repeat the admission snapshot with both fixture clocks advanced. The
    // tests below then supply only the fields affected by the event at this tick.
    fn next_snapshot(&mut self) -> &mut Value {
        let mut frame = self.frames[0].clone();
        for clock in ["combat_tick", "presentation_tick"] {
            frame[clock] = json!(frame.uint(clock).unwrap() + self.frames.len() as u64);
        }
        self.frames.push(frame);
        self.frames.last_mut().unwrap()
    }
    fn critical(&mut self) {
        self.events[3]["critical"] = json!(true);
        self.events
            .push(json!({"kind":"program_started","owner":0,"bank":"common",
            "program":16,"clock":0,"presentation_clock":0}));
    }
    fn last_event(&mut self) -> &mut Value {
        self.events.last_mut().expect("attack event")
    }
    fn hit(mut self, damage: i32) -> Self {
        self.events[3]["hp_change"] = json!(-damage);
        for frame in &mut self.frames {
            frame["actors"][1]["hp"] = json!(50 - damage);
        }
        self
    }
    fn hit_range(&mut self, change: i32, ordinary: [u32; 2], critical: Option<[u32; 2]>) {
        let hit = &mut self.events[3];
        hit["hp_change"] = json!(change);
        hit["damage_range"] = json!([ordinary[0], critical.unwrap_or(ordinary)[1]]);
        hit["damage_branches"] = json!({"ordinary":ordinary, "critical":critical});
    }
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
    replay! {
        equivalent, sample_attack();
        source {
            source.incomplete_observations.push("effect identity unavailable".into()),
            source.frames.clear(),
        }
        both {
            both.events.truncate(1),
            both.frames[0]["actors"] = json!([]),
            both.frames[0]["particles"] = json!([{"member":30}]),
        }
        native {
            native.events[2]["member"] = json!(46),
            native.events.remove(2),
            native.frames[0]["actors"][0]["position"][0] = json!(6.0),
            native.frames[0]["models"][0]["clip"] = json!(2),
            native.frames[0]["particles"] = json!([{"member":30}]),
        }
    }
    let mut secondary = sample_attack();
    secondary.setup["secondary_bodies"] = json!([{"actor":1}]);
    secondary.frames[0]["secondary_models"] =
        json!([{"actor":1,"clip":36,"frame":13.,"visible":true}]);
    replay! {
        equivalent, secondary;
        native {
            native.frames[0]["secondary_models"][0]["clip"] = json!(37),
            native.frames[0]["secondary_models"][0]["frame"] = json!(14.),
            native.frames[0]["secondary_models"][0]["visible"] = json!(false),
        }
        both { both.frames[0]["secondary_models"] = json!([]) }
    }
    let mut hidden = sample_attack();
    hidden.setup["ready_models"] = json!([{"actor":2,"defeated_hidden":true}]);
    hidden.setup["ready_model_observations"] = json!([{"actor":2,"source_slot":5,"status":6}]);
    hidden.setup["initial_battle"] = json!({"actors":[{}, {},
        {"slot":5,"side":1,"hp":0,"action":[18,0,0,0,16,0,0,0]}]});
    hidden.frames[0]
        .entries("actors")
        .push(json!({"actor":2,"side":1,"hp":0,"tp":0,"position":[200.,0.,0.],"heading":0.}));
    hidden.frames[0].entries("models").push(
        json!({"actor":2,"clip":0,"frame":2.5,"world":[1.,0.,0.,200.,0.,1.,0.,0.,0.,0.,1.,0.]}),
    );
    let mut hidden_native = hidden.clone();
    hidden_native.frames[0]["models"][1]["clip"] = json!(3);
    replay! {
        equivalent, hidden, hidden_native;
        source { source.setup["ready_model_observations"][0]["status"] = json!(2) }
        native {
            native.frames[0]["actors"][2]["hp"] = json!(1),
            native.frames[0]["actors"][2]["position"][0] = json!(210.),
            native.frames[0].entries("models").pop(),
        }
    }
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
    for row in [&mut stopped.setup, &mut stopped.frames[0]] {
        for actor in row.entries("actors") {
            actor["time_stop"] = json!(0);
        }
    }
    stopped.next_snapshot();
    stopped.frames[0]["actors"][1]["time_stop"] = json!(1);
    stopped.events.remove(3);
    stopped
        .events
        .push(json!({"kind":"time_stop_started","owner":0,"target":1,
        "action":1,"ticks":1,"clock":0,"presentation_clock":0}));
    replay! {
        equivalent, stopped;
        both { both.frames.pop() }
        native { native.frames[0]["actors"][1]["time_stop"] = json!(2) }
    }
    let mut defeated = sample_attack();
    defeated.setup["self_defeat"] = json!({"retain_body":false});
    defeated.frames[0]["actors"][0]["defeated"] = json!(true);
    defeated.events.truncate(4);
    defeated.events.push(
        json!({"kind":"self_defeated","owner":0,"action":1,"clock":0,"presentation_clock":0}),
    );
    replay!(equivalent, defeated; both { both.events.remove(3) });
    defeated.events.remove(3);
    defeated.setup["self_defeat"]["terminal_only"] = json!(true);
    replay! {
        equivalent, defeated;
        both {
            both.frames[0]["actors"][0]["defeated"] = json!(false),
            both.events.pop(),
        }
    }
    let mut attached = sample_attack();
    let first = attached.frames[0]["effect_models"][0].clone();
    let models = attached.frames[0].entries("effect_models");
    models.push(first);
    for (index, model) in models.iter_mut().enumerate() {
        model["ordinal"] = json!(index + 1);
        model["attachment"] = json!({"kind":"center", "actor":index});
        model["model"]["world"][3] = json!(index * 100);
    }
    attached.next_snapshot();
    let reordered = attached.reordered();
    replay! {
        equivalent, attached, reordered;
        native {
            native.frames[1]["effect_models"][0]["attachment"]["actor"] = json!(0),
            native.frames[1]["effect_models"][0]["model"]["world"][3] = json!(101.),
            {
                native.frames[1]["effect_models"][0]["model"]["world"][3] = json!(101.);
                native.frames[1].entries("effect_models").remove(0);
            },
        }
    }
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
    equivalent(&recurring, &recurring).unwrap();
    let schedule = &recurring.setup["effect_baseline"][0];
    let baseline = |scheduler: Value| -> [Baseline; 1] {
        let mut row = schedule.clone();
        if !scheduler.is_null() {
            row["scenery"] = Value::Null;
            row["scheduler"] = scheduler;
        }
        [Baseline::deserialize(row).unwrap()]
    };
    let ambient = baseline(Value::Null);
    let mut active = sample_attack();
    active.setup["initial_battle"] = recurring.setup["initial_battle"].clone();
    active.setup["ready_passive_effects"] =
        json!([{"actor":0,"program":30,"interval":9,"counter":0}]);
    let passive = baseline(json!({"program_end":8,"observed_start_age":2,"spawn_offsets":[0]}));
    active.frames[0]["presentation_tick"] = json!(14);
    for (ambient_ready, age, counter, present) in [
        (false, 6, 0, true),
        (false, 5, 0, false),
        (false, 6, 1, false),
        (true, 5, 0, true),
        (true, 6, 0, false),
    ] {
        active.setup["ready_passive_effects"][0]["counter"] = counter.into();
        active.frames[0]["programs"] = json!([{"owner":0,"bank":bank,"program":30,"age":age}]);
        let entry = if ambient_ready {
            active.setup["ready_ambient_effect"] = recurring.setup["ready_ambient_effect"].clone();
            &ambient[0]
        } else {
            &passive[0]
        };
        assert_eq!(
            entry.active_at_start(&active),
            present,
            "age={age} counter={counter} ambient={ambient_ready}"
        );
    }
    active.frames[0]["programs"] = json!([]);
    assert!(!passive[0].active_at_start(&active));
    let mut pending = json!({"presentation_tick":15,
        "programs":[{"owner":0,"bank":bank,"program":30,"age":1}],
        "particles":[{"owner":0,"bank":bank,"member":47,"age":0,"initialized":false}]});
    let modeled = {
        let mut frame = pending.clone();
        let model = &recurring.frames[0]["effect_models"][0]["model"];
        frame["particles"][0]["initialized"] = true.into();
        frame["particles"][0]["model"] = model.clone();
        frame["effect_models"] = json!([{"owner":0,"bank":bank,"member":47,"model":model}]);
        frame
    };
    baseline_particles(&modeled, &ambient, true).unwrap();
    rejects!(
        modeled,
        wrong,
        baseline_particles(&wrong, &ambient, true),
        wrong["effect_models"][0]["model"]["world"][3] = json!(101.),
        wrong["effect_models"] = json!([]),
    );
    let passive = baseline(json!({"program_end":0,"observed_start_age":0,"spawn_offsets":[0]}));
    let finite = baseline(json!({"program_end":2,"observed_start_age":2,
        "spawn_offsets":[0,1],"pending_ages":[1,3]}));
    for (scheduler, ages, bad_age) in [
        (&ambient, &[1][..], 2),
        (&passive, &[0][..], 1),
        (&finite, &[1, 3][..], 2),
    ] {
        for &age in ages {
            pending["programs"][0]["age"] = age.into();
            baseline_particles(&pending, scheduler, true).unwrap();
            rejects!(
                pending,
                wrong,
                baseline_particles(&wrong, scheduler, true),
                wrong["programs"][0]["age"] = bad_age.into(),
                wrong.entries("programs").clear(),
                {
                    let particle = wrong["particles"][0].clone();
                    wrong.entries("particles").push(particle);
                },
            );
        }
    }
    rejects!(
        recurring,
        bad,
        equivalent(&bad, &bad),
        bad.setup["ready_ambient_effect"]["counter"] = json!(1),
        bad.setup["ready_ambient_effect"]["interval"] = json!(8),
        bad.setup["effect_baseline"][0]["observed_starts"] = json!([10]),
    );
    recurring.setup["ready_ambient_effect"]["program_end"] = json!(18);
    recurring.setup["effect_baseline"][0]["scenery"] =
        json!({"program_end":18,"spawn_offsets":[0,0,10]});
    replay! {
        equivalent, recurring;
        both {
            both.setup["effect_baseline"][0]["scenery"]["spawn_offsets"] = json!([0, 19]),
            both.setup["effect_baseline"][0]["scenery"] = Value::Null,
        }
    }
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
        equivalent(&source, &native).unwrap();
        equivalent(&native, &source).unwrap();
        native.frames[0]["actors"][0]["heading"] = json!(native_heading.as_f64().unwrap() + 0.02);
        assert!(equivalent(&source, &native).is_err());
    }
    let source = sample_attack();
    let mut shifted = sample_attack();
    shifted.frames[0]["actors"][0]["position"][0] = json!(0.2);
    equivalent(&source, &shifted).unwrap();
    rejects!(
        source,
        wrong,
        equivalent(&source, &wrong),
        wrong.frames[0]["actors"][0]["position"][0] = json!(1.),
        wrong.frames[0]["actors"][0]["position"][0] = json!(360.),
        wrong.frames[0]["effect_models"][0]["model"]["world"][0] = json!(361.),
    );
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
    equivalent(&empty_program, &sample_attack()).unwrap();
    equivalent(&empty_program, &empty_program).unwrap();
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
    let launch = json!({"clock":7,"owner":0,"target":1,"action":1,"projectile":1});
    let contact = json!({"clock":8,"owner":0,"target":1,"action":1,"projectile":1});
    let observation = |identity: &Value, mut fields: Value| {
        fields.merge(identity.clone());
        fields
    };
    let proof = json!({
        "input_types":{"scatter_return":"signed_i16_remainder","stun_return":"unsigned_u16_modulo_100",
            "scatter":{"position_range":4,"position_step":35.,"lateral_range":40,"lateral_step":0.1}},
        "launches":[observation(&launch,json!({"values":[55693,23658,13173],
            "matching_source_triples":1,"signed_remainders":[-3,2,13]}))],
        "contacts":[observation(&contact,json!({
            "stun_value":3403,"effective_chance":10,"stun_remainder":3}))],
        "contact_stun":observed_inputs.setup["contact_stun"]
    });
    qualify(&observed_inputs, &proof).unwrap();
    // Every stream supplies its distribution, witnessed draw and independent corruptions.
    let check = |rows: &str, types: Value, sample: Value, invalid: Value| {
        let mut candidate = proof.clone();
        if rows.ends_with("_launches") {
            candidate["launches"] = json!([]);
        }
        candidate["input_types"].merge(types);
        candidate[rows] = json!([sample]);
        qualify(&observed_inputs, &candidate).unwrap();
        for (field, value) in invalid.as_object().unwrap() {
            let mut wrong = candidate.clone();
            wrong[rows][0][field] = value.clone();
            let error = qualify(&observed_inputs, &wrong)
                .err()
                .unwrap_or_else(|| panic!("{rows}.{field}"));
            if field == "ring_index" {
                assert_eq!(error.to_string(), "invalid hammer ring distribution");
                assert!(format!("{error:#}").contains("index < distribution.count"));
            }
        }
    };
    check(
        "critical_draws",
        json!({"critical_chance_return":"unsigned_u16_modulo_4",
            "critical_return":"unsigned_u16_modulo_100"}),
        observation(&contact, json!({"chance_value":58405,"value":3204})),
        json!({"clock":7, "target":0, "chance_value":65536, "value":null}),
    );
    check(
        "ailment_draws",
        json!({"ailment_return":"unsigned_u16_modulo_100"}),
        observation(
            &contact,
            json!({"condition":{"condition":"curse","chance":50,"value":0},
            "resistance":false,"value":4343,"remainder":43}),
        ),
        json!({"clock":7, "remainder":42, "resistance":"false", "value":65536}),
    );
    check(
        "seal_draws",
        json!({"seal_return":"unsigned_u16_reverse_percentile"}),
        json!({"clock":9,"contact_clock":8,"owner":0,"target":1,"action":1,"projectile":1,
            "condition":"defense_down","chance_percent":27,
            "value":6488,"remainder":88,"percentile":11}),
        json!({"clock":10, "contact_clock":7, "percentile":12,"target":0}),
    );
    check(
        "hammer_ring_launches",
        json!({"hammer_ring_return":"signed_i16_remainder"}),
        observation(
            &launch,
            json!({"ring_index":2,
            "values":[44012,6446,53151],"signed_remainders":[-24,46,-35],
            "matching_source_triples":1,
            "distribution":{"count":10,"angle_step":0.6,"speed":4.,"speed_jitter":0.05,
                "lift":7.,"lift_jitter":0.1,"jitter_range":50}}),
        ),
        json!({"ring_index":10,"values":[44012,6446,65536],
            "signed_remainders":[-24,46,35],"clock":8}),
    );
    check(
        "velocity_launches",
        json!({"velocity_jitter_return":"signed_i16_remainder"}),
        observation(
            &launch,
            json!({"axis":1,"amplitude":2.,"value":33995,"steps":20,
            "scale":0.1,"signed_remainder":-1,"matching_source_values":1}),
        ),
        json!({"axis":3,"value":65536,"amplitude":0.5,"steps":19,"clock":8}),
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
        invalid.entries("contacts").clear(),
    );
    let mut protected = observed_inputs.clone();
    protected
        .setup
        .entries("contact_stun")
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
    equivalent(&debuffed, &debuffed).unwrap();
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
    observe!(
        super::tests::condition_branch(&afflicted, &attempts) => [true],
        super::tests::condition_branch(&sample_attack(), &attempts) => [false],
        equivalent(&afflicted, &sample_attack()).is_err(),
    );
    for field in ["owner", "target", "clock", "presentation_clock"] {
        let mut wrong = afflicted.clone();
        wrong.last_event()[field] = json!(99);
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
    for (trace, first, second) in [
        (&mut yaw_source, (35., 0.), (-45., 12.)),
        (&mut yaw_native, (175., 12.), (-75., 0.)),
    ] {
        trace.frames = (0..2)
            .map(|index| {
                let mut frame = effect_frame(index);
                let step = index as f64 * 5.;
                let scale = 1.25 + index as f64 * 0.25;
                frame["effect_models"] = json!([
                    yaw_model(1, first.0 + step, scale, first.1),
                    yaw_model(2, second.0 + step, scale, second.1)
                ]);
                frame
            })
            .collect();
    }
    equivalent(&yaw_source, &yaw_native).unwrap();
    let mut anisotropic_source: Trace = yaw_source.clone();
    let mut anisotropic_native: Trace = yaw_native.clone();
    for trace in [&mut anisotropic_source, &mut anisotropic_native] {
        for frame in &mut trace.frames {
            for model in frame.entries("effect_models") {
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
        other.frames[1].entries("effect_models").pop(),
    );
    let mut absent = yaw_native.frames[1].clone();
    absent["effect_models"] = json!([]);
    yaw_native.frames.insert(1, absent);
    assert!(effect_pitch::validate(&yaw_native, &yaw_native).is_err());
    yaw_source.frames[0]["effect_models"][1]["model"]["world"][3] = json!(0.);
    assert!(effect_pitch::validate(&yaw_source, &yaw_source).is_err());
}

/// Generate the paired allocation and model observations from the birth
/// choices. The render transform uses the fixture's independent f32 matrix.
enum Burst {
    Single(usize),
    Simultaneous,
    Vertical(f32),
}

impl Burst {
    fn trace(self) -> Trace {
        let bank = "a".repeat(64);
        let mut trace = sample_attack();
        for row in &mut trace.events[1..=2] {
            row["bank"] = json!(bank);
        }
        trace.events[1]["program"] = json!(21);
        trace.events[2]["member"] = json!(25);
        let (draws, lifetime, launch) = match self {
            Self::Single(draw) => (draw..draw + 1, 2, None),
            Self::Simultaneous => (0..2, 3, None),
            Self::Vertical(speed) => (0..2, 3, Some(speed)),
        };
        let mut descriptors = Vec::new();
        trace.frames = (0..=lifetime).map(effect_frame).collect();
        for (index, draw) in draws.enumerate() {
            let ordinal = index + 1;
            let (pitch, roll, x, z, slot, id) =
                [(-10., 20., 7., -9., 3, 71), (30., -40., -13., 2., 4, 29)][draw];
            let mut descriptor = if launch.is_some() {
                let moving = draw == 1;
                json!({"heading":0.,"origin":[0.,0.,0.],
                    "first_step":[-90.,draw as f32 *120.,0.],"first_offset":[0.,0.,0.],
                    "offsets":[null,null,null],"angles":[null,null,null],
                    "angle_additions":moving.then_some([0.,120.,0.]),
                    "vertical_velocity":moving.then_some(json!({"min":-0.1,"max":0.1,"step":0.1})),
                    "model":{"min":0.,"max":0.}})
            } else {
                let angle = json!({"min":-179.9,"max":179.9,"step":0.1});
                let offset = json!({"min":-89.9,"max":89.9,"step":0.1});
                json!({"heading":90.,"origin":[99.,0.,0.],"first_step":[4.,5.,6.],"first_offset":[0.,0.,0.],
                    "offsets":[offset,null,offset],"angles":[angle,null,angle],"model":{"min":3.,"max":4.,"step":1.}})
            };
            let words = match (launch, draw) {
                (Some(_), 0) => vec![65535],
                (Some(_), _) => vec![
                    8, 92, 17136, 0, 0, 0, 11, 32760, 2, 0, 8, 68, 0, 0, 32760, 0, 65535,
                ],
                _ => vec![
                    11, 52, 900, 0, 11, 60, 900, 0, 11, 88, 1800, 0, 11, 96, 1800, 0, 2, 32764, 2,
                    0, 12, 212, 32764, 0, 65535,
                ],
            };
            descriptor.merge(
                json!({"owner":0,"bank":bank,"member":25,"ordinal":ordinal,"lifetime":lifetime,
                "birth_clock":0,"program_clock":0,"template":{"path":"source.bank","sha256":bank,
                "member":25,"program":21,"modifier_words":words}}),
            );
            let origin: [f32; 3] = descriptor.read("origin").unwrap();
            let id = if matches!(self, Self::Single(_)) {
                id
            } else {
                ordinal
            };
            for (tick, frame) in trace.frames[..lifetime].iter_mut().enumerate() {
                let (angles, offset, scale, slot) = if let Some(speed) = launch {
                    let rise = speed * [1., 1., 2.][tick] * draw as f32;
                    ([-90., draw as f32 * 120., 0.], [0., rise, 0.], [1.; 3], 0)
                } else {
                    let age = (tick + 1).min(2) as f32;
                    let height = match self {
                        Self::Single(_) => tick * 20,
                        _ if tick == 0 => 0,
                        _ => tick * 30 + index * 20,
                    };
                    (
                        [pitch + 4. * age, 90. + 5. * age, roll + 6. * age],
                        [x, height as f32, z],
                        [0.4, 0.5, 0.7],
                        slot,
                    )
                };
                let position = std::array::from_fn(|i| origin[i] + offset[i]);
                let model =
                    json!({"clip":null,"frame":null,"world":birth_matrix(angles,position,scale)});
                frame
                    .entries("effect_models")
                    .push(json!({"owner":0,"bank":bank,"member":25,"ordinal":ordinal,
                    "attachment":null,"model":model}));
                let mut particle = json!({"id":id,"owner":0,"bank":bank,"member":25,"initialized":true,
                    "origin":origin,"offset":offset,"angles":angles,"model_slot":slot,"model":model});
                if launch.is_some() {
                    particle["age"] = json!([1, 1, 2][tick]);
                }
                frame.entries("particles").push(particle);
            }
            descriptors.push(descriptor);
        }
        trace.setup["effect_random_births"] = Value::Array(descriptors);
        trace
    }
}
fn random_births() -> (Trace, Trace) {
    (Burst::Single(0).trace(), Burst::Single(1).trace())
}

#[test]
fn random_births_retain_authored_spin_and_scale() {
    let (choice_source, choice_native) = random_births();
    equivalent(&choice_source, &choice_native).unwrap();
    // Independently sampled XYZ angles with authored multi-axis spin cannot be
    // normalized by applying only one constant inverse rotation to later frames.
    let mut spinning_source: Trace = choice_source.clone();
    let mut spinning_native: Trace = choice_native.clone();
    for (trace, yaw) in [(&mut spinning_source, -70.), (&mut spinning_native, 40.)] {
        let angles = &mut trace.birth()["angles"];
        angles[1] = angles[0].clone();
        trace.birth()["angular_velocity"] = json!([4., 5., 6.]);
        trace.birth()["template"]["modifier_words"] = json!([
            11, 52, 900, 0, 11, 60, 900, 0, 11, 88, 1800, 0, 11, 92, 1800, 0, 11, 96, 1800, 0, 2,
            32764, 2, 0, 12, 212, 32764, 0, 65535
        ]);
        for (index, frame) in trace.frames[..2].iter_mut().enumerate() {
            let age = index + 1;
            frame.spin(yaw + 5. * age as f32);
            frame["particles"][0]["age"] = json!(age);
        }
    }
    equivalent(&spinning_source, &spinning_native)
        .expect("independent XYZ draws retain authored spin");
    let second = &spinning_native.frames[1];
    let angles: [f32; 3] = second["particles"][0].read("angles").unwrap();
    let cell = |i: usize| {
        second["effect_models"][0]["model"]["world"][i]
            .as_f64()
            .unwrap()
            + 1.
    };
    rejects!(
        spinning_native,
        wrong,
        equivalent(&spinning_source, &wrong),
        wrong.frames[1].spin(angles[1] + 1.),
        wrong.frames[1]["particles"][0]["age"] = json!(3),
        wrong.frames[1]["particles"][0]["model_slot"] = json!(3),
        wrong.frames[1].transform(0, 0, cell(0)),
        wrong.frames[1].transform(0, 7, cell(7)),
    );
    for field in ["angles", "model_slot"] {
        let mut missing: Trace = spinning_source.clone();
        missing.frames[0]["particles"][0].omit(field);
        assert!(
            equivalent(&missing, &spinning_native).is_err(),
            "missing actual XYZ {field}"
        );
    }
    for factor in [0., -1., 1.5] {
        let mut scaled: Trace = choice_native.clone();
        scale_column(&mut scaled.frames[1]["effect_models"][0], 1, factor);
        scaled.frames[1].sync_model(0);
        assert!(equivalent(&choice_source, &scaled).is_err());
        if factor <= 0. {
            assert!(effect_pitch::validate(&scaled, &scaled).is_err());
        }
    }
}

#[test]
fn birth_modifiers_require_the_witnessed_mesh_and_draws() {
    let (mut choice_source, choice_native) = random_births();
    replay! {
        equivalent, choice_source, choice_native;
        native {
            native.frames[1]["particles"][0]["model_slot"] = json!(3),
            native.frames[1]["particles"][0]["id"] = json!(30),
            native.frames[0]["particles"][0]["angles"][0] = json!(34.05),
            native.frames[1].transform(0, 7, 21.),
        }
        source {
            source.birth()["angles"][0]["draw"] = json!(0),
            source.birth()["unknown_modifier"] = json!(true),
        }
    }
    let mut zero = choice_source.clone();
    let words = zero.birth()["template"].entries("modifier_words");
    let start = words.len() - 1;
    let zero_additions = [176, 180, 184]
        .into_iter()
        .flat_map(|target| [8, target, 0, 0, 32760, 0]);
    words.splice(
        start..start,
        [11, 32760, 1, 0]
            .into_iter()
            .chain(zero_additions)
            .map(Value::from),
    );
    replay! {
        equivalent, zero, choice_native;
        source { source.frames[1].transform(0, 0, 1.) }
    }
    for (offset, value) in [(2, 2), (4, 10), (5, 212), (6, 1), (8, 32764)] {
        let mut wrong = zero.clone();
        wrong.birth()["template"]["modifier_words"][start + offset] = json!(value);
        assert!(
            equivalent(&wrong, &choice_native).is_err(),
            "zero draw word {offset}"
        );
    }
    let mut added = choice_source.clone();
    let mut fixed = choice_native.clone();
    added.birth()["model"] = json!({"min":3.,"max":3.});
    added.birth()["template"]["modifier_words"] = json!([
        11, 52, 900, 0, 11, 60, 900, 0, 11, 32760, 1800, 0, 8, 88, 0, 0, 32760, 0, 11, 96, 1800, 0,
        0, 32764, 3, 0, 10, 212, 32764, 0, 65535
    ]);
    fixed.set_slot(3);
    replay! {
        equivalent, added, fixed;
        source { source.birth()["template"]["modifier_words"][16] = json!(32764) }
        native { native.frames[1]["particles"][0]["model_slot"] = json!(4) }
    }
    let mut assigned = choice_source.clone();
    let mut selected = choice_native.clone();
    assigned.birth()["model"] = json!({"min":0.,"max":1.,"step":1.});
    assigned.birth()["template"]["modifier_words"][20] = json!(10);
    assigned.set_slot(0);
    selected.set_slot(1);
    replay! {
        equivalent, assigned, selected;
        source { source.birth()["model"] = json!({"min": 1., "max": 2., "step": 1.}) }
    }
    // Independent modifier blocks may be authored in another order. Retained
    // raw angles distinguish full-turn draws without relaxing the matrix checks.
    choice_source.birth()["angles"][0] = json!({"min":-359.9,"max":359.9,"step":0.1});
    choice_source.birth()["template"]["modifier_words"] = json!([
        2, 32764, 2, 0, 12, 212, 32764, 0, 11, 96, 1800, 0, 11, 88, 3600, 0, 11, 60, 900, 0, 11,
        52, 900, 0, 65535
    ]);
    for frame in &mut choice_source.frames[..2] {
        let angle = frame["particles"][0]["angles"][0].as_f64().unwrap();
        frame["particles"][0]["angles"][0] = json!(angle + 360.);
    }
    replay! {
        equivalent, choice_source, choice_native;
        source {
            source.frames[0]["particles"][0]["angles"][0] = json!(364.),
            source.birth()["template"]["modifier_words"][9] = json!(88),
        }
        native { native.frames[1].transform(0, 0, 0.7) }
    }
}

#[test]
fn simultaneous_births_match_once_for_the_entire_lifetime() {
    // Match complete histories. Identical per-frame multisets cannot justify
    // changing allocation identity midway through a lifetime.
    let simultaneous = Burst::Simultaneous.trace();
    let permuted = simultaneous.reordered();
    equivalent(&simultaneous, &permuted).expect("simultaneous whole-lifetime permutation");
    let mut exact_source: Trace = simultaneous.clone();
    exact_source.setup.omit("effect_random_births");
    equivalent(&exact_source, &permuted)
        .expect("exact detached lifetime permutation without random metadata");
    // Preserve the per-frame multiset while exchanging identity midway: this
    // must still fail when no random birth normalization has been admitted.
    rejects!(
        permuted,
        wrong,
        equivalent(&exact_source, &wrong),
        for (instance, height) in [60, 80].into_iter().enumerate() {
            wrong.frames[2]["effect_models"][instance]["model"]["world"][7] = json!(height);
        },
        wrong.frames[1].entries("effect_models").pop(),
        wrong.frames[2]["effect_models"][0]["model"]["world"][0] = json!(0.7),
    );
    let mut identical = simultaneous.clone();
    for (index, frame) in identical.frames[..3].iter_mut().enumerate() {
        for instance in 0..2 {
            frame.height(instance, index * 30);
        }
    }
    equivalent(&identical, &identical.reordered()).expect("interchangeable complete histories");
    rejects!(
        permuted,
        wrong,
        equivalent(&simultaneous, &wrong),
        for (instance, height) in [60, 80].into_iter().enumerate() {
            wrong.frames[2].height(instance, height);
        },
        for field in ["effect_models", "particles"] {
            wrong.frames[1].entries(field).pop();
        },
    );
}

#[test]
fn vertical_birth_motion_preserves_age_and_static_binding() {
    let motion_trace = |velocity| Burst::Vertical(velocity).trace();
    let mut rising = motion_trace(0.1);
    let mut falling = motion_trace(-0.1);
    replay! {
        equivalent, rising, falling;
        native {
            native.frames[1]["particles"][1]["age"] = json!(2),
            {
                native.frames[2]["particles"][1]["offset"][1] = json!(-0.22);
                native.frames[2].transform(1, 7, -0.22);
            }
        }
    }
    assert!(equivalent(&rising, &motion_trace(0.05)).is_err());
    let choices = rising.setup.entries("effect_random_births");
    for (index, choice) in choices.iter_mut().enumerate() {
        choice["static_binding"] = json!({"angles":[-90.,index as f32 * 120.,0.],"model":0});
    }
    falling.setup = rising.setup.clone();
    replay! {
        equivalent, rising, falling;
        native { native.frames[0]["particles"][0].omit("model_slot") }
        source {
            source.frames[0]["particles"][0].omit("model_slot"),
            source.frames[0]["particles"][0].omit("angles"),
            source.frames[1].transform(0, 0, 2.),
        }
    }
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
    equivalent(&flight(false), &flight(true)).unwrap();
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
    replay! {
        projectile_random::validate, boundary;
        both {
            {
                both.events[retirement]["clock"] = json!(1);
                both.frames[1]["projectiles"] = json!([]);
            },
            {
                both.events[retirement]["clock"] = json!(3);
                both.frames[2]["projectiles"] = json!([{"id":1,"owner":0,"target":1,"age":3,
                    "position":[0.,-60.,3.],"velocity":[0.,-10.,1.],"disarmed":false}]);
            },
        }
    }
}

#[test]
fn variable_damage_retains_stun_protection_and_impact_checks() {
    let random = sample_attack().hit(11);
    replay! {
        equivalent, sample_attack(), random;
        native {
            native.events[3].omit("damage_range"),
            native.events[3].omit("damage_inputs"),
            native.setup.omit("contact_damage_observations"),
            native.events[3]["hp_change"] = json!(-13),
        }
    }
    let mut unstunned = sample_attack();
    unstunned.hit_range(-43, [42, 45], Some([63, 68]));
    let mut stunned = sample_attack();
    stunned.events[3]["damage_inputs"] = json!({"context":{"target_accuracy_override":true}});
    stunned.hit_range(-52, [48, 52], Some([73, 79]));
    replay! {
        contact_events, unstunned, stunned;
        native {
            native.events[3]["hp_change"] = json!(-47),
            native.events[3]["hp_change"] = json!(-53),
            native.events[3]["hp_change"] = json!(-72),
            native.events[3]["critical"] = json!(true),
            native.setup["contact_damage_normalized"] = json!(false),
        }
    }
    let mut protected = sample_attack();
    protected.setup["actors"][1]["side"] = json!(0);
    protected
        .events
        .push(json!({"kind":"hit","owner":0,"target":1,"projectile":null,
        "action":1,"hp_change":0,"protection":"recovery","damage_range":[0,0],"damage_inputs":{},
        "damage_branches":{"ordinary":[0,0],"critical":null},"critical":false,
        "clock":0,"presentation_clock":0}));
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
        wrong.last_event()[field] = value;
        assert!(contact_events(&wrong, &protected).is_err());
        assert!(contact_events(&protected, &wrong).is_err());
    }
    replay! {
        contact_events, protected;
        both {
            both.setup["actors"][1]["side"] = json!(1),
            both.last_event().omit("protection"),
        }
    }
    let mut impact = sample_attack();
    impact.setup["knockdown_impacts"] = json!(true);
    for hp in [40, 38] {
        impact.next_snapshot()["actors"][1]["hp"] = json!(hp);
    }
    impact.events.push(json!({"kind":"knockdown_impact","owner":0,"target":1,"action":1,
        "amount":2,"contact_clock":0,"contact_presentation_clock":0,"clock":2,"presentation_clock":2}));
    let mut own_damage = impact.clone();
    own_damage.events[3]["hp_change"] = json!(-12);
    own_damage.last_event()["amount"] = json!(3);
    for (index, frame) in own_damage.frames.iter_mut().enumerate() {
        frame["actors"][1]["hp"] = json!(if index == 2 { 35 } else { 38 });
    }
    replay! {
        equivalent, impact, own_damage;
        native {
            native.last_event()["amount"] = json!(4),
            native.frames[2]["actors"][1]["hp"] = json!(34),
        }
    }
    let mut simultaneous = impact.events.clone();
    let mut hit = simultaneous[3].clone();
    hit["clock"] = json!(2);
    hit["presentation_clock"] = json!(2);
    simultaneous.push(hit);
    impact.frames[2]["actors"][1]["hp"] = json!(28);
    assert!(validate_contact_outcomes(&impact.index(), &simultaneous).is_ok());
    impact.frames[2]["actors"][1]["hp"] = json!(27);
    assert!(validate_contact_outcomes(&impact.index(), &simultaneous).is_err());
    impact.frames[2]["actors"][1]["hp"] = json!(28);
    simultaneous.last_mut().unwrap()["clock"] = json!(3);
    assert!(validate_contact_outcomes(&impact.index(), &simultaneous).is_err());
}

#[test]
fn poison_pulses_require_active_conditions_damage_and_feedback() {
    let mut poison = sample_attack();
    poison.setup["actors"][1]["max_hp"] = json!(100);
    poison.setup["common_effect_bank"] = json!("poison-bank");
    poison.next_snapshot()["actors"][1]["hp"] = json!(39);
    poison.frames[0]["actors"][1]["hp"] = json!(40);
    poison.events.extend([
        json!({"kind":"condition_changed", "owner":0, "target":1, "action":1,
            "before":[], "after":["poison_mild"], "clock":0, "presentation_clock":0}),
        json!({"kind":"program_started", "owner":1, "bank":"poison-bank", "program":44,
            "clock":1, "presentation_clock":1}),
        json!({"kind":"poison_pulse", "owner":0, "target":1, "action":1,
            "condition":"poison_mild", "amount":1, "clock":1, "presentation_clock":1}),
    ]);
    assert!(validate_poison_pulses(&poison.index(), &poison.events).is_ok());
    let application = poison.events.len() - 3;
    let unrelated = json!({"kind":"condition_changed", "owner":0, "target":1, "action":1,
        "before":["poison_mild"], "after":["poison_mild","paralysis"],
        "clock":0, "presentation_clock":1});
    poison.events.insert(application + 1, unrelated);
    assert!(validate_poison_pulses(&poison.index(), &poison.events).is_ok());
    let feedback = poison.events.len() - 2;
    rejects!(
        poison,
        changed,
        validate_poison_pulses(&changed.index(), &changed.events),
        changed.events[application + 1]["after"] = json!(["paralysis"]),
        changed.events[application + 1]["after"] = Value::Null,
        {
            changed.events[application]["clock"] = json!(2);
            changed.events[application]["presentation_clock"] = json!(2);
        },
        changed.last_event()["amount"] = json!(2),
        changed.frames[1]["actors"][1]["hp"] = json!(38),
        changed.events.remove(feedback),
    );
}

#[test]
fn drains_are_bound_to_actual_damage_and_capped_by_the_recipient() {
    let drain_event = |kind: &str, amount: i32| {
        json!({"kind":kind,"owner":0,"target":0,"action":1,
        "amount":amount,"contact_clock":0,"contact_presentation_clock":0,"clock":1,"presentation_clock":1})
    };
    let hp = |damage, cap: i32, amount| {
        let mut trace = sample_attack().hit(damage);
        trace.case = "party:5:135".into();
        trace.setup["actors"][0]["max_hp"] = json!(cap);
        trace.hit_range(-damage, [1, 28], None);
        trace.next_snapshot()["actors"][0]["hp"] = json!(50 + amount);
        trace.events.push(drain_event("hp_drained", amount));
        trace
    };
    replay! {
        equivalent, hp(10, 60, 1), hp(20, 60, 2);
        native { native.last_event()["amount"] = json!(1) }
    }
    let capped = hp(10, 51, 1);
    equivalent(&capped, &hp(20, 51, 1)).unwrap();
    replay! {
        equivalent, capped, hp(1, 51, 1);
        native {
            native.last_event()["contact_clock"] = json!(1),
            native.last_event()["kind"] = json!("unattributed_hp_gain"),
        }
    }
    let tp = |damage: i32, amount, critical| {
        let mut trace = sample_attack();
        trace.case = "party:5:136".into();
        trace.setup["actors"][0]["max_tp"] = json!(999);
        trace.hit_range(-damage, [47, 51], Some([70, 75]));
        trace.frames[0]["actors"][0]["tp"] = json!(984);
        trace.frames[0]["actors"][1]["hp"] = json!(30000 - damage);
        for _ in 0..2 {
            trace.next_snapshot()["actors"][0]["tp"] = json!(984 + amount);
        }
        trace.events.push(drain_event("tp_drained", amount));
        if critical {
            trace.critical()
        }
        trace
    };
    let source = tp(50, 1, false);
    let native = tp(70, 2, true);
    replay! {
        equivalent, source, native;
        native {
            native.frames[1]["actors"][0]["tp"] = json!(985),
            native.frames[2]["actors"][0]["tp"] = json!(987),
            native.frames[2]["actors"][1]["tp"] = json!(11),
            native.events[6]["owner"] = json!(1),
            native.events[6]["target"] = json!(1),
            native.events[6]["contact_clock"] = json!(1),
            native.events[6]["amount"] = json!(7),
            native.events.push(native.events[6].clone()),
        }
    }
    assert!(equivalent(&source, &tp(70, 7, true)).is_err());
}

#[test]
fn critical_feedback_and_guard_outcomes_are_attributed_to_each_hit() {
    let mut critical = sample_attack();
    critical.events[3]["hp_change"] = json!(-16);
    critical.critical();
    let flash = critical.last_event().clone();
    replay! {
        equivalent, sample_attack();
        both { both.events[3].omit("damage_range") }
        native { native.events.push(flash) }
    }
    equivalent(&sample_attack(), &critical).unwrap();
    replay!(equivalent, critical, sample_attack(); source { source.events.pop() });
    for field in ["owner", "clock", "presentation_clock", "program", "bank"] {
        let mut misplaced = critical.clone();
        misplaced.last_event()[field] = json!(99);
        assert!(equivalent(&misplaced, &sample_attack()).is_err());
    }
    let mut ambiguous = sample_attack();
    ambiguous.events[3]["damage_branches"]["critical"] = json!([8, 12]);
    ambiguous.events[3]["critical"] = Value::Null;
    let mut native_critical = critical;
    native_critical.events[3]["hp_change"] = json!(-10);
    equivalent(&ambiguous, &sample_attack()).unwrap();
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
        equivalent(&guarded_critical, &guarded).unwrap();
        replay! {
            equivalent, guarded, guarded_critical;
            native {
                native.events[3]["hp_change"] = json!(-13),
                native.events[3]["critical"] = json!(true),
                native.events[3]["guard"] = Value::Null,
            }
        }
    }
    for outcome in [json!("broken"), Value::Null] {
        let mut source = sample_attack();
        source.setup["recipient_input"] = json!({"actor":1,"mode":"normal"});
        source.events[3]["guard"] = outcome.clone();
        let mut native = source.clone();
        equivalent(&source, &native).unwrap();
        native.events[3]["guard"] = json!("normal");
        assert!(equivalent(&source, &native).is_err());
        for mode in ["attack", "stick"] {
            source.setup["recipient_input"]["mode"] = json!(mode);
            native = source.clone();
            assert_eq!(equivalent(&source, &native).is_ok(), outcome.is_null());
        }
    }
}
