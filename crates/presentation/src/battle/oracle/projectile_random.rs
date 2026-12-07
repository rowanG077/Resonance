//! Validate ballistic launch variation without requiring identical random draws.
use super::{
    Observation, Trace, Witness,
    compare::{EffectKey, effect_key, near},
    observation::{angle_basis, model_world, row_major},
};
use anyhow::{Context as ContextExt, Result, ensure};
use bevy::math::{DAffine3, DMat3, DVec3};
use resonance_content::observe;
use resonance_content::requirements;
use resonance_content::{
    battle_action::{ActionHit, EnemyEvent, EnemyExecution},
    battle_effect::{SourceBank, declaration::Declaration},
    battle_projectile::{Projectile, ProjectileMotion, ProjectileOrigin},
};
use serde::Deserialize;
use serde_json::Value;
use std::collections::{BTreeMap, BTreeSet};

#[derive(Clone, Copy, Deserialize)]
#[serde(rename_all = "snake_case")]
enum TemplateKind {
    Projectiles,
    Scene,
    Enemy(u16),
    Effects,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Template {
    kind: TemplateKind,
    content: super::content_evidence::Evidence,
    index: u32,
}

impl Template {
    fn has_provenance(&self) -> bool {
        self.content.is_declared()
    }
}

#[cfg(test)]
pub(super) fn test_evidence(entry: &str, digest: &str) -> Value {
    serde_json::json!({
        "version": 1,
        "entry": entry,
        "files": {(entry): {"path": "unused-current-input", "sha256": digest}},
        "source": {"path": "unused-original-input", "sha256": digest}
    })
}

#[derive(Deserialize)]
struct Launch {
    projectile: u64,
    template: Template,
    origin: [f64; 3],
    heading: f64,
    velocity: [f64; 3],
    acceleration: [f64; 3],
    motion: ProjectileMotion,
    clamp_ground: bool,
    lifetime: u32,
    #[serde(default)]
    survives_contact: bool,
    contact: Option<Contact>,
    authored_action: Option<AuthoredAction>,
    model: Option<RicochetModel>,
    trail: Option<Trail>,
    ground: Option<Trail>,
}

#[derive(Deserialize)]
struct Trail {
    bank: String,
    template: Template,
    #[serde(default)]
    interval: u64,
}

#[derive(Deserialize)]
struct FollowModel {
    bank: String,
    member: u64,
    template: Template,
    follow_origin: bool,
    follow_orientation: bool,
}

#[derive(Deserialize, PartialEq)]
struct Contact {
    cooldown: u64,
    repeat_limit: u64,
    active: Option<[u64; 2]>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct AuthoredAction {
    enemy: u16,
    content: super::content_evidence::Evidence,
    index: usize,
    clock: u64,
}

impl AuthoredAction {
    pub(super) fn verify_catalogue(&self, trace: &Trace) -> Result<()> {
        requirements!("projectile does not belong to the selected enemy action" =>
            trace.case == format!("enemy:{}:{}", self.enemy, self.index)
        );
        self.content.validate()?;
        self.content.verify_catalogue(trace)
    }

    pub(super) fn emission(&self) -> Result<(Projectile, ActionHit)> {
        self.content.source_digest()?;
        let enemy = self.content.enemy(self.enemy)?.0;
        let track = enemy
            .track(self.index)?
            .context("launch has no authored enemy attack")?;
        let (definition, hit) = emission_at(track, self.clock)
            .context("launch does not identify a unique authored emission")?;
        Ok((definition.clone(), *hit))
    }
}

fn emission_at(track: &EnemyExecution, clock: u64) -> Option<(&Projectile, &ActionHit)> {
    track
        .events()
        .iter()
        .filter_map(|(at, event)| match event {
            EnemyEvent::Projectile {
                definition, hit, ..
            } if u64::from(*at) == clock => Some((definition.as_ref(), hit)),
            _ => None,
        })
        .only()
}

impl Launch {
    fn matches(&self, definition: &Projectile) -> bool {
        definition.bindings.unsupported_reason.is_none()
            && definition.velocity.map(f64::from) == self.velocity
            && definition.acceleration.map(f64::from) == self.acceleration
            && definition.motion == self.motion
            && definition.clamp_ground == self.clamp_ground
            && definition.lifetime == Some(self.lifetime)
            && definition.contact.survives_contact == self.survives_contact
    }
}

#[derive(Deserialize)]
struct RicochetModel {
    bank: String,
    member: u64,
    template: Template,
}

#[derive(Default)]
pub(super) struct Validated {
    follow: Vec<FollowModel>,
    pub ids: BTreeSet<u64>,
    pub ricochets: BTreeSet<u64>,
    /// Only velocity-facing ricochets have their complete spin checked per run.
    spinning_ricochets: BTreeSet<u64>,
    /// Models face the velocity used for this movement, before acceleration.
    model_accelerations: BTreeMap<u64, [f64; 3]>,
    /// A floor clamp changes movement without changing the stored velocity.
    clamped_model_steps: BTreeMap<String, [f64; 3]>,
    /// Each side retires at its own independently checked boundary crossing.
    pub boundary_retirements: BTreeSet<u64>,
    /// Same recipient multiplicities, with each contact independently qualified.
    /// This never permits a hit in one run to replace a miss in the other.
    pub contact_timings: BTreeSet<u64>,
    pub model_lifetimes: BTreeSet<u64>,
    trail_events: [BTreeMap<TrailEvent, usize>; 2],
    trail_model_origins: [BTreeMap<(u64, EffectKey), [f64; 3]>; 2],
}

/// A stationary area volume's stored aim actor is bookkeeping, not its hit recipient.
/// Admit only a uniquely registered scene whose entire authored projectile table
/// is target-independent. The ordinary comparison retains every trajectory,
/// birth, retirement and actual contact target.
pub(super) fn stationary_area_targets(source: &Trace, native: &Trace) -> Result<BTreeSet<u64>> {
    let ids = BTreeSet::new();
    let Some(scene) = super::content_evidence::registered_spell(source, native, None)? else {
        return Ok(ids);
    };
    let owner = &source.setup["owner"];
    if scene.projectiles.is_empty()
        || !scene.projectiles.iter().all(|entry| {
            let definition = &entry.projectile;
            definition.bindings.unsupported_reason.is_none()
                && definition.lifetime.is_some_and(|lifetime| lifetime > 0)
                && stationary_motion(
                    definition.velocity,
                    definition.acceleration,
                    &definition.motion,
                )
                && definition.bindings.birth_effect.member == 0
                && definition.bindings.ground_effect.member == 0
                && definition.bindings.trail_effect.member == 0
        })
    {
        return Ok(ids);
    }
    let Some(action) = select!(source.events, kind = "started", owner = *owner).only() else {
        return Ok(ids);
    };
    select!(
        source.events,
        kind = "projectile_started",
        owner = *owner,
        action = action["action"]
    )
    .map(|event| event.uint("projectile"))
    .collect()
}

fn stationary_motion(
    velocity: [f32; 3],
    acceleration: [f32; 3],
    motion: &ProjectileMotion,
) -> bool {
    velocity == [0.; 3] && acceleration == [0.; 3] && *motion == ProjectileMotion::default()
}

/// Called only on projectile frame records or semantic events. Actual hit targets
/// are deliberately retained: they are the recipients resolved by area contact.
pub(super) fn canonicalize_stored_target(value: &mut Value, ids: &BTreeSet<u64>) {
    let id = match value.get("kind").and_then(Value::as_str) {
        None => value["id"].as_u64(),
        Some("projectile_started") => value["projectile"].as_u64(),
        Some(_) => None,
    };
    if id.is_some_and(|id| ids.contains(&id))
        && let Some(object) = value.as_object_mut()
    {
        object.remove("target");
    }
}

#[cfg(test)]
mod stationary_tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn stationary_target_bookkeeping_keeps_actual_hits_motion_and_retirement_strict() {
        let ids = BTreeSet::from([1]);
        for mut value in [
            json!({"id":1,"target":2,"position":[0.,0.,0.]}),
            json!({"kind":"projectile_started","projectile":1,"target":2,"clock":0}),
        ] {
            let mut other = value.clone();
            other["target"] = json!(3);
            canonicalize_stored_target(&mut value, &ids);
            canonicalize_stored_target(&mut other, &ids);
            assert_eq!(value, other);
        }
        for (mut original, mut wrong) in [
            (
                json!({"kind":"hit","projectile":1,"target":2}),
                json!({"kind":"hit","projectile":1,"target":3}),
            ),
            (
                json!({"id":1,"position":[0.,0.,0.]}),
                json!({"id":1,"position":[1.,0.,0.]}),
            ),
            (
                json!({"kind":"projectile_expired","projectile":1,"clock":5}),
                json!({"kind":"projectile_expired","projectile":1,"clock":6}),
            ),
        ] {
            canonicalize_stored_target(&mut original, &ids);
            canonicalize_stored_target(&mut wrong, &ids);
            assert!(super::super::compare::equal(&original, &wrong, "projectile").is_err());
        }
        let mut directed = json!({"id":2,"target":3});
        canonicalize_stored_target(&mut directed, &ids);
        assert_eq!(directed["target"], 3);
    }

    #[test]
    fn targeted_or_moving_motion_cannot_discard_stored_aim() {
        let mut motion = ProjectileMotion::default();
        assert!(stationary_motion([0.; 3], [0.; 3], &motion));
        assert!(!stationary_motion([1., 0., 0.], [0.; 3], &motion));
        assert!(!stationary_motion([0.; 3], [0., 1., 0.], &motion));
        motion.aim_at_target = true;
        assert!(!stationary_motion([0.; 3], [0.; 3], &motion));
        motion.aim_at_target = false;
        motion.origin = ProjectileOrigin::TargetFloor;
        assert!(!stationary_motion([0.; 3], [0.; 3], &motion));
    }
}

/// Only these IDs may omit trajectory fields from the paired comparison. Their
/// identity, birth, retirement and attributed contacts still compare normally.
pub(super) fn validate(source: &Trace, native: &Trace) -> Result<Validated> {
    let launches: Vec<Launch> = source.setup.list("projectile_launches")?;
    let mut admitted = Validated {
        follow: source.setup.list("projectile_follow_models")?,
        ..Default::default()
    };
    for launch in &launches {
        ensure!(
            admitted.ids.insert(launch.projectile),
            "duplicate projectile launch descriptor"
        );
        let motion = &launch.motion;
        let ricochet = motion.response.is_some_and(|response| response.ricochet);
        requirements!("missing authored projectile provenance" =>
            launch.lifetime > 0, launch.template.has_provenance()
        );
        if motion.steering.is_some() {
            validate_steering(source, native, launch)?;
            continue;
        }
        requirements!("unsupported randomized projectile motion" =>
            matches!(
                motion.origin,
                ProjectileOrigin::Actor | ProjectileOrigin::Bone(_)
            ),
            motion.bone_direction.is_none(), motion.departure.is_none(),
            motion.velocity_reset.is_none(), !motion.aim_at_target, !motion.stop_on_ground,
            motion.turn.is_none(), motion.contact_path.is_empty(), motion.speed.is_none(),
            motion.steering.is_none()
        );
        if let Some(response) = motion.response {
            requirements!("unsupported randomized projectile response" =>
                !response.bounce, response.restitution == 0.75,
                if ricochet {
                    !response.ricochet_on_deflect
                        && launch.survives_contact
                        && launch.model.is_some()
                } else {
                    response.ricochet_on_deflect && !response.ground_ricochet
                }
            );
            if ricochet {
                admitted.ricochets.insert(launch.projectile);
                if motion.face_velocity {
                    admitted.spinning_ricochets.insert(launch.projectile);
                }
            }
        }
        if !motion.velocity_jitter.iter().any(|value| value.abs() >= 1.) {
            requirements! {
                "deterministic flight requires an unmodified registered scene template" =>
                    motion.velocity_jitter == [0.; 3],
                    launch.authored_action.is_none(), launch.contact.is_none();
                "deterministic flight requires scene evidence" =>
                    matches!(launch.template.kind, TemplateKind::Scene);
            }
            let pin = serde_json::to_value(&launch.template.content)?;
            for trace in [source, native] {
                requirements!("deterministic flight scene is not registered" =>
                    trace.setup["stored_scenes"]["registrations"]
                        .as_array()
                        .is_some_and(|rows| rows.iter().any(|row| row["scene"] == pin))
                );
            }
            ensure!(
                launch.matches(&launch_definition(launch)?),
                "deterministic flight differs from its registered template"
            );
        }
        requirements!("invalid randomized projectile launch" =>
            motion.velocity_jitter.iter().all(|value| value.is_finite()),
            launch
                .origin
                .iter()
                .chain(&launch.velocity)
                .chain(&launch.acceleration)
                .chain(std::iter::once(&launch.heading))
                .all(|value| value.is_finite())
        );
        validate_authored_action(launch)?;
        for (label, trace, reference) in
            [("Dolphin", source, None), ("native", native, Some(source))]
        {
            validate_flight(trace, launch, reference, &mut admitted).with_context(|| {
                format!(
                    "{label} projectile {} ({} record {})",
                    launch.projectile, launch.template.content.entry, launch.template.index
                )
            })?;
        }
        if launch.contact.is_some()
            && launch.authored_action.is_some()
            && native.setup["contact_damage_observations"] == true
            && native.setup["contact_damage_normalized"] == true
        {
            let source_contacts = validate_contacts(source, launch, false)?;
            let native_contacts = validate_contacts(native, launch, true)?;
            if source_contacts == native_contacts && !source_contacts.is_empty() {
                admitted.contact_timings.insert(launch.projectile);
            }
        }
    }
    for launch in &launches {
        if admitted.boundary_retirements.contains(&launch.projectile)
            && validate_static_model_lifetime(source, native, launch, &admitted)?
        {
            admitted.model_lifetimes.insert(launch.projectile);
        }
        if let Some(trail) = &launch.trail {
            validate_trail(source, native, launch, trail, false, &mut admitted)?;
        }
        if let Some(ground) = &launch.ground {
            validate_trail(source, native, launch, ground, true, &mut admitted)?;
        }
    }
    Ok(admitted)
}

// A blend above one amplifies portable launch rounding. Check each complete
// recurrence locally; contact identity, timing and lifetime remain paired.
fn validate_steering(source: &Trace, native: &Trace, launch: &Launch) -> Result<()> {
    let motion = &launch.motion;
    let steering = motion.steering.context("missing steering recipe")?;
    let speed = motion.speed.context("missing fixed speed")?;
    requirements!("unsupported extrapolating flight" =>
        steering.planar, steering.blend > 1., steering.blend.is_finite(), steering.start == 0,
        steering.end.is_none(),
        speed > 0., speed.is_finite(),
        launch.velocity == [0.; 3], launch.acceleration == [0.; 3], !launch.clamp_ground,
        !launch.survives_contact, launch.authored_action.is_some(), launch.model.is_none(),
        *motion
        == ProjectileMotion {
            origin: motion.origin,
            speed: Some(speed),
            steering: Some(steering),
            ..Default::default()
        }
    );
    validate_authored_action(launch)?;
    validate_steering_history(source, native, launch)
}

/// Steering and ballistic shots share the same identity and visibility
/// contract. Each keeps its own motion recurrence and retirement rules.
struct Flight<'a> {
    birth_event: &'a Value,
    birth: u64,
    retirement: u64,
    samples: Vec<Shot<'a>>,
}

struct Shot<'a> {
    clock: u64,
    index: usize,
    frame: &'a Value,
    shot: &'a Value,
    position: [f64; 3],
    velocity: [f64; 3],
    model: Option<&'a Value>,
}

impl<'a> Flight<'a> {
    fn record(trace: &'a Trace, launch: &Launch) -> Result<Self> {
        let id = launch.projectile;
        let event = |kind| {
            projectile_events(trace, id, kind)
                .only()
                .with_context(|| format!("missing or duplicate {kind}"))
        };
        let birth_event = event("projectile_started")?;
        let birth = birth_event.uint("clock")?;
        let retirement = event("projectile_expired")?.uint("clock")?;
        requirements!("projectile birth differs from its authored emission" =>
            launch.authored_action.as_ref().is_none_or(|action|action.clock==birth)
        );
        let start = trace.start_tick()?;
        let ricochet = launch.motion.response.is_some_and(|r| r.ricochet);
        let mut samples = Vec::new();
        for (index, frame) in trace.frames.iter().enumerate() {
            let clock = frame
                .uint("combat_tick")?
                .checked_sub(start)
                .context("clock moved backwards")?;
            let shot = select!(frame.rows("projectiles")?, id)
                .observed_when((birth..retirement).contains(&clock))
                .context("projectile visibility disagrees with birth/retirement")?;
            let model = if launch.motion.steering.is_some() {
                None
            } else {
                let models = frame.rows("effect_models")?;
                if ricochet {
                    models
                        .iter()
                        .filter(|model| model["attachment"]["projectile"] == id)
                        .observed_when(shot.is_some())
                        .context("ricochet must have one owned model throughout its lifetime")?
                } else {
                    None
                }
            };
            let Some(shot) = shot else { continue };
            requirements! {
                "projectile owner or target changed" => shot.agrees(birth_event,&["owner","target"]);
                "projectile launch missing or observation clock skipped or repeated" =>
                    clock==birth+samples.len() as u64;
            }
            samples.push(Shot {
                index,
                clock,
                frame,
                shot,
                model,
                position: shot.vector("position")?,
                velocity: shot.vector("velocity")?,
            });
        }
        ensure!(!samples.is_empty(), "projectile launch not observed");
        Ok(Self {
            birth_event,
            birth,
            retirement,
            samples,
        })
    }
}

fn validate_steering_history(source: &Trace, native: &Trace, launch: &Launch) -> Result<()> {
    let blend = f64::from(
        launch
            .motion
            .steering
            .context("missing steering recipe")?
            .blend,
    );
    let speed = f64::from(launch.motion.speed.context("missing fixed speed")?);
    ensure!(
        launch.authored_action.is_some(),
        "steering lacks authored emission"
    );
    let mut initial = None;
    for trace in [source, native] {
        let flight = Flight::record(trace, launch)?;
        let hit = projectile_events(trace, launch.projectile, "hit")
            .unique()
            .context("one-shot steering projectile hit repeatedly")?;
        let end = if let Some(hit) = hit {
            hit.uint("clock")? + 2
        } else {
            flight.birth + u64::from(launch.lifetime) + 1
        };
        requirements! {
            "steering retirement differs from its contact or lifetime" => flight.retirement==end;
            "steering trace omits its final update" => flight.birth+flight.samples.len() as u64==end;
        }
        let first = &flight.samples[0];
        let actor = first
            .frame
            .actor(flight.birth_event["target"].clone())
            .context("missing steering target")?;
        let target = actor.vector("position")?;
        let (position, velocity) = *initial.get_or_insert((first.position, first.velocity));
        compare_axes(&[
            ("paired steering birth position", first.position, position),
            ("paired steering birth direction", first.velocity, velocity),
        ])?;
        let mut prior: Option<([f64; 3], [f64; 3])> = None;
        for Shot {
            position, velocity, ..
        } in flight.samples
        {
            let previous = if let Some((from, direction)) = prior {
                let advanced = std::array::from_fn(|axis| from[axis] + speed * direction[axis]);
                compare_axes(&[("steering position recurrence", position, advanced)])?;
                direction
            } else {
                [0.; 3]
            };
            let offset = [target[0] - position[0], 0., target[2] - position[2]];
            let distance = offset[0].hypot(offset[2]);
            requirements!("steering target proximity needs a separate contract" => distance>=0.1);
            let direction = std::array::from_fn::<_, 3, _>(|i| {
                previous[i] * (1. - blend) + offset[i] / distance * blend
            });
            let length = direction[0].hypot(direction[1]).hypot(direction[2]);
            requirements!("steering cancellation needs a separate contract" => length >= 0.1);
            compare_axes(&[(
                "steering direction recurrence",
                velocity,
                direction.map(|v| v / length),
            )])?;
            prior = Some((position, velocity));
        }
    }
    Ok(())
}

fn validate_authored_action(launch: &Launch) -> Result<()> {
    let Some(action) = &launch.authored_action else {
        ensure!(
            launch.contact.is_none(),
            "contact recipe lacks its authored action"
        );
        return Ok(());
    };
    let (definition, hit) = action.emission()?;
    let contact = Contact {
        cooldown: u64::from(hit.cooldown),
        repeat_limit: u64::from(definition.contact.repeat_limit),
        active: definition.active.map(|bounds| bounds.map(u64::from)),
    };
    requirements!("launch parameters differ from the pinned authored action" =>
        launch.matches(&definition), launch.contact.as_ref() == Some(&contact)
    );
    Ok(())
}

/// Contact timing may differ only after flight and each observed contact pass
/// these checks. The caller separately retains recipient multiplicities across
/// runs: root positions cannot prove an unobserved animated reception overlap.
fn validate_contacts(trace: &Trace, launch: &Launch, native: bool) -> Result<BTreeMap<u64, u64>> {
    let contact = launch.contact.as_ref().context("missing contact recipe")?;
    let birth = projectile_events(trace, launch.projectile, "projectile_started")
        .next()
        .context("missing projectile birth")?;
    let born = birth.uint("clock")?;
    let owner = birth.uint("owner")?;
    let actors = trace.setup.rows("actors")?;
    let owner_side = &select!(actors, actor = owner)
        .next()
        .context("unknown projectile owner")?["side"];
    let start = trace.start_tick()?;
    let mut counts = BTreeMap::new();
    let mut previous = BTreeMap::new();
    for hit in projectile_events(trace, launch.projectile, "hit") {
        let target = hit.uint("target")?;
        let clock = hit.uint("clock")?;
        let age = clock.checked_sub(born).context("contact precedes birth")?;
        requirements!("projectile contact has invalid ownership, recipient or active age" =>
            observes!(hit, owner = birth["owner"], action = birth["action"]),
            actors
                .iter()
                .any(|actor| actor["actor"] == target && &actor["side"] != owner_side),
            age > 0,
            contact
                .active
                .is_none_or(|[first, last]| (first..=last).contains(&age))
        );
        let frame = trace
            .frames
            .iter()
            .find(|frame| frame["combat_tick"] == start + clock)
            .context("contact lacks its observation frame")?;
        let shot = frame
            .shot(launch.projectile)
            .context("contact has no live projectile")?;
        ensure!(shot["disarmed"] == false, "contact after projectile disarm");
        if native {
            requirements!("native contact lacks active state or independent damage inputs" =>
                shot["contact_active"] == true, hit["damage_inputs"].is_object()
            );
        }
        if let Some(last) = previous.insert(target, clock) {
            requirements!("projectile recipient cooldown violated" =>
                clock
                    .checked_sub(last)
                    .is_some_and(|gap| gap >= contact.cooldown.max(1))
            );
        }
        let count = counts.entry(target).or_insert(0);
        *count += 1;
        requirements!("projectile recipient repeat limit exceeded" =>
            contact.repeat_limit == 0 || *count <= contact.repeat_limit
        );
        super::contact_damage::validate_projectile(hit)?;
    }
    for target in counts.keys() {
        validate_contact_hp(trace, *target)?;
    }
    Ok(counts)
}

fn validate_contact_hp(trace: &Trace, target: u64) -> Result<()> {
    let start = trace.start_tick()?;
    let mut previous = None;
    for frame in &trace.frames {
        let clock = frame.uint("combat_tick")? - start;
        let actor = frame
            .actor(target)
            .context("contact recipient disappeared")?;
        let hp = actor.signed("hp")?;
        if let Some((before_clock, before_hp)) = previous {
            if clock == before_clock {
                requirements!("recipient HP changed without a combat update" => hp == before_hp);
            } else {
                requirements!("contact HP observation skipped an update" =>
                    clock == before_clock + 1
                );
                // Each supplemental outcome is independently checked by the
                // ordinary poison/contact-outcome validators. Include its
                // observed HP transition here without admitting unexplained loss.
                let expected = select!(trace.events, target, clock).try_fold(
                    before_hp,
                    |hp, event| -> Result<i64> {
                        let amount = || {
                            event["amount"]
                                .as_i64()
                                .filter(|amount| *amount > 0)
                                .context("invalid supplemental HP amount")
                        };
                        match event["kind"].as_str() {
                            Some("hit") => hp
                                .checked_add(event.signed("hp_change")?)
                                .context("contact HP overflow"),
                            Some("poison_pulse") => {
                                hp.checked_sub(amount()?).context("poison HP overflow")
                            }
                            Some("knockdown_impact") => Ok(hp
                                .checked_sub(amount()?)
                                .context("impact HP overflow")?
                                .max(1)),
                            Some("hp_drained") => {
                                hp.checked_add(amount()?).context("drain HP overflow")
                            }
                            _ => Ok(hp),
                        }
                    },
                )?;
                requirements!("recipient HP change lacks matching observed contacts" =>
                    hp == expected
                );
            }
        }
        previous = Some((clock, hp));
    }
    Ok(())
}

#[cfg(test)]
mod contact_tests {
    use super::*;
    use serde_json::json;

    fn sample() -> (Trace, Launch) {
        let hit = |clock| {
            json!({"kind":"hit","projectile":1,"owner":0,"target":1,
            "action":1,"clock":clock,"hp_change":-10,"critical":false,"damage_inputs":{},
            "damage_range":[8,18],"damage_branches":{"ordinary":[8,12],"critical":[15,18]}})
        };
        let trace = Trace {
            case: "contact-validation".into(),
            setup: json!({"actors":[{"actor":0,"side":0},{"actor":1,"side":1}]}),
            frames: [100, 90, 90, 80]
                .into_iter()
                .enumerate()
                .map(|(clock, hp)| {
                    json!({"combat_tick":clock,"actors":[{"actor":1,"hp":hp}],
                    "projectiles":[{"id":1,"disarmed":false,"contact_active":true}]})
                })
                .collect(),
            events: vec![
                json!({"kind":"projectile_started","projectile":1,"owner":0,
                "target":1,"action":1,"clock":0}),
                hit(1),
                hit(3),
            ],
            assessment: json!({}),
            ..Trace::default()
        };
        let launch = serde_json::from_value(json!({"projectile":1,
            "template":{"kind":"projectiles","content":test_evidence("unused", "unused"),"index":0},
            "origin":[0.,0.,0.],"heading":0.,"velocity":[0.,0.,1.],
            "acceleration":[0.,0.,0.],"motion":ProjectileMotion::default(),"clamp_ground":false,"lifetime":5,
            "contact":{"cooldown":2,"repeat_limit":2,"active":[1,3]}}))
        .unwrap();
        (trace, launch)
    }

    #[test]
    fn authored_projectile_defaults_require_a_unique_matching_emission() {
        let effect = json!({"bank":0,"member":0});
        let event = json!({"projectile":{
            "definition":{"velocity":[0.,0.,1.],"motion":{},"lifetime":5,
                "birth_effect":effect,"trail_effect":effect,"ground_effect":effect,
                "contact":{"recoil_direction":"travel","shape":{"kind":"box"},"radius":1,"height":1}},
            "hit":{"kind":"slash","power":"normal"}
        }});
        let attack = json!({"duration":5,"recovery_ticks":0,"recovery_pose":{"clip":"idle"},
            "events":[[2,event]]});
        for value in [
            json!({"attack":attack}),
            json!({"physical":{"callbacks":{"arte":"battle/artes/test/strike"},"attack":attack}}),
        ] {
            let track = serde_json::from_value(value).unwrap();
            let (definition, hit) = emission_at(&track, 2).unwrap();
            let (_, mut launch) = sample();
            assert!(launch.matches(definition));
            assert_eq!((hit.cooldown, definition.contact.repeat_limit), (30, 0));
            launch.clamp_ground = true;
            assert!(!launch.matches(definition));
            assert!(emission_at(&track, 1).is_none());
        }
        let mut duplicate = attack;
        duplicate["events"] = json!([[2, event], [2, event]]);
        let track = serde_json::from_value(json!({"attack":duplicate})).unwrap();
        assert!(emission_at(&track, 2).is_none());
    }

    #[test]
    fn contact_qualification_retains_ownership_window_damage_and_hp_checks() {
        let (trace, launch) = sample();
        observe!(validate_contacts(&trace, &launch, true).unwrap() => BTreeMap::from([(1, 2)]));
        rejects!(
            trace,
            wrong,
            validate_contacts(&wrong, &launch, true),
            wrong.events[1]["owner"] = json!(2),
            wrong.events[1]["target"] = json!(0),
            wrong.events[1]["action"] = json!(2),
            wrong.events[1]["clock"] = json!(0),
            wrong.events[1]["hp_change"] = json!(-99),
            wrong.events[1]["critical"] = json!(true),
            wrong.events[1]["damage_inputs"] = Value::Null,
            wrong.frames[1]["projectiles"][0]["disarmed"] = json!(true),
            wrong.frames[1]["projectiles"][0]["contact_active"] = json!(false),
        );
        rejects!(
            trace,
            wrong,
            validate_contacts(&wrong, &launch, false),
            wrong.frames[1]["actors"][0]["hp"] = json!(89),
        );
    }

    #[test]
    fn contact_qualification_keeps_cooldowns_repeat_limits_and_missing_hits() {
        let (trace, launch) = sample();
        let hits = validate_contacts(&trace, &launch, false).unwrap();
        rejects!(
            trace,
            wrong,
            validate_contacts(&wrong, &launch, false),
            wrong.events[2]["clock"] = json!(2),
        );
        for (limit, first) in [(1, 1), (2, 2)] {
            let (_, mut launch) = sample();
            let contact = launch.contact.as_mut().unwrap();
            contact.repeat_limit = limit;
            contact.active = Some([first, 3]);
            assert!(validate_contacts(&trace, &launch, false).is_err());
        }
        let mut missing = trace;
        missing.events.pop();
        missing.frames[3]["actors"][0]["hp"] = json!(90);
        assert_ne!(validate_contacts(&missing, &launch, false).unwrap(), hits);
    }
}

fn initial_velocity(
    sample: &Shot,
    launch: &Launch,
    acceleration: [f64; 3],
    source: bool,
    heading: f64,
) -> Result<[f64; 3]> {
    requirements!("source launch must be observed after its first update" =>
        !source || sample.shot.uint("age")?==1
    );
    let velocity = sample.velocity;
    // Both observers publish after the first position and velocity update.
    let first = std::array::from_fn(|axis| velocity[axis] - acceleration[axis]);
    let local = rotate(first, -heading);
    for (axis, observed) in local.into_iter().enumerate() {
        let delta = observed - launch.velocity[axis];
        let amplitude = launch.motion.velocity_jitter[axis];
        if amplitude.abs() < 1. {
            near(delta, 0., "deterministic launch axis")?;
        } else {
            let divisor = (amplitude * 10.).trunc().abs() as f64;
            requirements!("unsupported jitter divisor" =>
                divisor.is_finite(), (1. ..=f64::from(i32::MAX)).contains(&divisor)
            );
            let step = (delta * 10.).round();
            // Float rotation may introduce rounding; the accepted grid
            // resolution remains the existing 0.01 game-unit precision.
            near(
                delta,
                step / 10.,
                "launch delta is not on the tenth-unit grid",
            )?;
            requirements!("launch delta outside signed remainder range" =>
                step >= -(divisor - 1.).min(32768.), step <= (divisor - 1.).min(32767.)
            );
        }
    }
    Ok(first)
}

fn validate_flight(
    trace: &Trace,
    launch: &Launch,
    reference: Option<&Trace>,
    admitted: &mut Validated,
) -> Result<()> {
    let Flight {
        birth_event,
        birth,
        retirement,
        samples,
    } = Flight::record(trace, launch)?;
    let duration = retirement
        .checked_sub(birth)
        .context("retirement precedes launch")?;
    requirements!("projectile exceeds authored lifetime" =>
        duration > 0, duration <= u64::from(launch.lifetime) + 1
    );
    let ricochet = admitted.ricochets.contains(&launch.projectile);
    let hits: Vec<_> = projectile_events(trace, launch.projectile, "hit").collect();
    if launch.motion.response.is_some() {
        ensure!(
            projectile_events(trace, launch.projectile, "projectile_clashed")
                .next()
                .is_none(),
            "projectile clash requires a separately observed response"
        );
    }
    if ricochet {
        requirements!("ricochet lacks complete lifetime or owned contact observations" =>
            hits.len() <= 1,
            hits.iter().all(|hit| {
                hit.agrees(birth_event, &["owner", "target"])
                    && hit["hp_change"].as_i64().is_some_and(|change| change < 0)
                    && hit["clock"]
                        .as_u64()
                        .is_some_and(|clock| (birth..retirement - 1).contains(&clock))
            })
        );
    }
    let heading = if launch.motion.world_direction {
        0.
    } else {
        launch.heading
    };
    let mut acceleration = rotate(launch.acceleration, heading);
    let mut expected_velocity = initial_velocity(
        &samples[0],
        launch,
        acceleration,
        reference.is_none(),
        heading,
    )?;
    if !ricochet {
        admitted
            .model_accelerations
            .insert(launch.projectile, acceleration);
    }
    let mut previous = launch.origin;
    let mut expected_position = launch.origin;
    let mut disarmed = false;
    let mut contact_rebounded = false;
    let mut angles = [0.; 2];
    let mut spin = -6.;
    let mut boundary_retirement = None;
    for sample in samples {
        let Shot {
            clock,
            position,
            velocity,
            shot,
            model,
            ..
        } = sample;
        if !ricochet {
            if launch.clamp_ground {
                let step = std::array::from_fn(|i| position[i] - previous[i]);
                let key = model_step_key(sample.frame, shot);
                if let Some(other) = admitted.clamped_model_steps.insert(key, step) {
                    compare_axes(&[("ambiguous clamped model movement", step, other)])?;
                }
                previous = position;
            }
            if let Some(other) =
                reference.and_then(|trace| trace.frames.get(sample.index)?.shot(launch.projectile))
            {
                for (field, observed) in [("position", position), ("velocity", velocity)] {
                    let source = rotate(other.vector(field)?, -heading);
                    let native = rotate(observed, -heading);
                    for (axis, jitter) in launch.motion.velocity_jitter.iter().enumerate() {
                        if jitter.abs() < 1. {
                            near(source[axis], native[axis], "deterministic trajectory axis")?;
                        }
                    }
                }
            }
        }
        let orientation_velocity = expected_velocity;
        let bounced = advance_ballistic(
            &mut expected_position,
            &mut expected_velocity,
            acceleration,
            launch.clamp_ground,
            contact_rebounded.then_some(0.75),
        );
        if bounced {
            spin *= 0.5;
        }
        let contact = ricochet
            && hits
                .first()
                .is_some_and(|hit| hit["clock"].as_u64() == clock.checked_sub(1));
        let ground = launch
            .motion
            .response
            .is_some_and(|response| response.ground_ricochet)
            && expected_position[1] < 0.1;
        requirements!("unsupported combined ground/contact response" =>
            !(ground && (contact || contact_rebounded))
        );
        if contact || ground {
            requirements! {
                "ricochet has no observed orientation before response" => clock > birth;
                "contact after projectile disarm" => !contact || !disarmed;
            }
            let horizontal = expected_velocity[0].hypot(expected_velocity[2]);
            let scale =
                if contact { -2. } else { 2. } / if horizontal >= 0.1 { horizontal } else { 1. };
            expected_velocity = [
                expected_velocity[0] * scale,
                9.,
                expected_velocity[2] * scale,
            ];
            acceleration = [0., -0.3, 0.];
            disarmed = true;
            contact_rebounded |= contact;
        }
        requirements!("projectile disarm disagrees with its response" =>
            shot["disarmed"] == disarmed
        );
        if ricochet {
            requirements!("hit after projectile disarm" =>
                !disarmed || !hits.iter().any(|hit| hit["clock"] == clock)
            );
            let world = ricochet_world(
                model.context("missing ricochet model")?,
                launch,
                &birth_event["owner"],
            )?;
            if launch.motion.face_velocity {
                if ground {
                    let pitch = ((-world[6]).atan2(world[5]).to_degrees() + 6.).rem_euclid(360.);
                    let choice = pitch.round().rem_euclid(360.);
                    near(
                        (pitch - choice + 180.).rem_euclid(360.) - 180.,
                        0.,
                        "ground pitch is not an integer choice",
                    )?;
                    angles[0] = choice - 6.;
                } else if disarmed {
                    angles[0] += spin;
                } else {
                    let horizontal = orientation_velocity[0].hypot(orientation_velocity[2]);
                    ensure!(horizontal >= 0.1, "unresolved model follow direction");
                    angles = [
                        -90. - orientation_velocity[1].atan2(horizontal).to_degrees(),
                        orientation_velocity[0]
                            .atan2(orientation_velocity[2])
                            .to_degrees(),
                    ];
                }
                let [pitch, yaw] = angles;
                let transform = DAffine3::from_mat3_translation(
                    angle_basis([pitch, yaw, 0.]),
                    DVec3::from_array(expected_position),
                );
                compare_axes(&[("ricochet model transform", world, row_major(transform))])?;
            }
        }
        compare_axes(&[
            ("projectile velocity", velocity, expected_velocity),
            ("projectile position", position, expected_position),
        ])?;
        // The final out-of-bounds pose is published before the next visit
        // removes it. Verify its exact retirement clock after validating flight.
        if boundary_retirement.is_none()
            && clock > birth
            && (position[1] < f64::from(-49.9_f32)
                || !launch.motion.unlimited_range && position[0].hypot(position[2]) > 1350.)
        {
            boundary_retirement = Some(clock + 1);
        }
    }
    requirements! {
        "projectile retirement differs from its first boundary exit" =>
            boundary_retirement.is_none_or(|clock| clock == retirement);
    }
    if duration <= u64::from(launch.lifetime) {
        requirements!("projectile retired early without an attributed contact or boundary exit" =>
            boundary_retirement == Some(retirement)
                || !launch.survives_contact
                    && hits.iter().any(|event| event["clock"]
                        .as_u64()
                        .is_some_and(|clock| clock.checked_add(2) == Some(retirement)))
        );
    }
    if boundary_retirement.is_some() {
        admitted.boundary_retirements.insert(launch.projectile);
    }
    Ok(())
}

/// Ballistic motion runs before the authored floor response; contact ricochets
/// enable subsequent floor bounces even when the launch did not initially bounce.
fn advance_ballistic(
    position: &mut [f64; 3],
    velocity: &mut [f64; 3],
    acceleration: [f64; 3],
    clamp_ground: bool,
    bounce: Option<f64>,
) -> bool {
    for axis in 0..3 {
        position[axis] += velocity[axis];
        velocity[axis] += acceleration[axis];
    }
    let bounced = bounce.is_some() && position[1] < 0.1;
    if let Some(restitution) = bounce.filter(|_| bounced) {
        position[1] = 0.;
        velocity[1] *= -restitution;
    }
    if clamp_ground && position[1] < 0.1 {
        position[1] = 0.;
    }
    bounced
}

fn ricochet_world(model: &Value, launch: &Launch, owner: &Value) -> Result<[f64; 12]> {
    let binding = launch
        .model
        .as_ref()
        .context("missing ricochet model binding")?;
    requirements!("unproven ricochet model binding" =>
        model["owner"] == *owner, model["attachment"]["kind"] == "projectile",
        model["bank"] == binding.bank.as_str(), model["member"] == binding.member,
        binding.member == u64::from(binding.template.index), binding.template.has_provenance(),
        (!launch.motion.face_velocity
            || model["model"]["clip"].is_null() && model["model"]["frame"].is_null())
    );
    model["model"].read("world")
}

fn rotate([x, y, z]: [f64; 3], heading: f64) -> [f64; 3] {
    let (sin, cos) = heading.to_radians().sin_cos();
    [cos * x + sin * z, y, cos * z - sin * x]
}

fn projectile_events<'a>(
    trace: &'a Trace,
    projectile: u64,
    kind: &'static str,
) -> impl Iterator<Item = &'a Value> {
    trace
        .events_of(kind)
        .filter(move |event| event["projectile"] == projectile)
}

/// Match components in axis order across all related observations. Preserve
/// the first failing coordinate, including on simultaneous position/velocity faults.
fn compare_axes<const N: usize>(checks: &[(&str, [f64; N], [f64; N])]) -> Result<()> {
    for axis in 0..N {
        for (label, actual, expected) in checks {
            near(actual[axis], expected[axis], label)?;
        }
    }
    Ok(())
}

fn model_step_key(frame: &Value, shot: &Value) -> String {
    serde_json::json!([
        frame["combat_tick"],
        shot["id"],
        shot["position"],
        shot["velocity"]
    ])
    .to_string()
}

impl Validated {
    fn binding(&self, effect: &Value) -> Result<Option<&FollowModel>> {
        self.follow
            .iter()
            .filter(|binding| observes!(effect, bank = binding.bank, member = binding.member))
            .unique()
            .context("ambiguous model follow binding")
    }
    /// Preserve scale, rotation and offset in the projectile's local frame.
    pub(super) fn canonical_world(
        &self,
        frame: &Value,
        effect: &Value,
    ) -> Result<Option<[f64; 12]>> {
        let attachment = &effect["attachment"];
        let Some(id) = attachment["projectile"]
            .as_u64()
            .filter(|id| self.ids.contains(id))
        else {
            return Ok(None);
        };
        if self.spinning_ricochets.contains(&id) {
            // Every component of this owned model was already checked against its
            // independently validated flight and allowed pitch choices.
            return Ok(Some(row_major(DAffine3::IDENTITY)));
        }
        requirements!("unproven model attachment" => attachment["kind"] == "projectile");
        let Some(binding) = self.binding(effect)? else {
            return Ok(None);
        };
        requirements!("unproven authored model follow behavior" =>
            binding.follow_origin, binding.template.has_provenance()
        );
        let shot = frame.shot(id).context("model has no live projectile")?;
        let position = shot.vector("position")?;
        let basis = if binding.follow_orientation {
            let mut velocity = DVec3::from_array(shot.vector("velocity")?);
            if let Some(acceleration) = self.model_accelerations.get(&id) {
                velocity -= DVec3::from_array(*acceleration);
            }
            if let Some(step) = self.clamped_model_steps.get(&model_step_key(frame, shot)) {
                velocity = DVec3::from_array(*step);
            }
            let horizontal = velocity[0].hypot(velocity[2]);
            let speed = horizontal.hypot(velocity[1]);
            requirements!("unresolved model follow direction" => horizontal >= 0.1, speed >= 0.1);
            let right = DVec3::new(velocity.z / horizontal, 0., -velocity.x / horizontal);
            let up = -velocity / speed;
            DMat3::from_cols(right, up, right.cross(up)).transpose()
        } else {
            DMat3::IDENTITY
        };
        let mut local = model_world(effect)?;
        local.matrix3 = basis * local.matrix3;
        local.translation = basis * (local.translation - DVec3::from_array(position));
        ensure!(local.is_finite(), "invalid model transform");
        Ok(Some(row_major(local)))
    }
}

#[cfg(test)]
fn follower(orientation: bool) -> Validated {
    let content = test_evidence("model", &"a".repeat(64));
    let binding = serde_json::json!([{"bank":"bank","member":0,
        "template":{"kind":"effects","content":content,"index":0},
        "follow_origin":true,"follow_orientation":orientation}]);
    Validated {
        ids: BTreeSet::from([1]),
        follow: serde_json::from_value(binding).unwrap(),
        ..Default::default()
    }
}

#[cfg(test)]
mod response_contract_tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn floor_clamping_keeps_falling_velocity_and_contact_bounce_uses_restitution() {
        let initial = [0., 0.5, 0.];
        let falling = [1., -1., 2.];
        for (clamp, bounce, expected_position, expected_velocity) in [
            (false, None, [1., -0.5, 2.], [1., -1.2, 2.]),
            (true, None, [1., 0., 2.], [1., -1.2, 2.]),
            (false, Some(0.75), [1., 0., 2.], [1., 0.9, 2.]),
        ] {
            let (mut position, mut velocity) = (initial, falling);
            let bounced =
                advance_ballistic(&mut position, &mut velocity, [0., -0.2, 0.], clamp, bounce);
            observe!(bounced => bounce.is_some(), position => expected_position);
            for (actual, expected) in velocity.into_iter().zip(expected_velocity) {
                assert!((actual - expected).abs() < 1e-12);
            }
        }
    }

    #[test]
    fn non_facing_ricochet_keeps_rotation_scale_offset_and_animation_observations() {
        let mut validated = follower(false);
        validated.ricochets.insert(1);
        let frame = json!({"projectiles":[{"id":1,"position":[5.,6.,7.]}]});
        let effect = json!({"bank":"bank","member":0,"attachment":{"kind":"projectile","projectile":1},
            "model":{"clip":0,"frame":4.,"world":[0.,2.,0.,6., -3.,0.,0.,8., 0.,0.,4.,10.]}});
        let expected = Some([0., 2., 0., 1., -3., 0., 0., 2., 0., 0., 4., 3.]);
        assert_eq!(
            validated.canonical_world(&frame, &effect).unwrap(),
            expected
        );
        for index in [0, 1, 3, 4, 5, 7, 8, 9, 10, 11] {
            let mut wrong = effect.clone();
            wrong["model"]["world"][index] =
                json!(wrong["model"]["world"][index].as_f64().unwrap() + 0.1);
            assert_ne!(validated.canonical_world(&frame, &wrong).unwrap(), expected);
        }
        observe!(effect["model"]["clip"] => 0, effect["model"]["frame"] => 4.);
    }

    #[test]
    fn accelerating_model_uses_the_same_pre_acceleration_direction_as_motion() {
        let mut validated = follower(true);
        validated.model_accelerations.insert(1, [1., 2., 0.]);
        let frame = json!({"projectiles":[{"id":1,"position":[5.,6.,7.],"velocity":[1.,2.,1.]}]});
        let effect = json!({"bank":"bank","member":0,"attachment":{"kind":"projectile","projectile":1},
            "model":{"world":[1.,0.,0.,5., 0.,0.,1.,6., 0.,-1.,0.,7.]}});
        let actual = validated.canonical_world(&frame, &effect).unwrap();
        assert_eq!(
            actual,
            Some([1., 0., 0., 0., 0., 1., 0., 0., 0., 0., 1., 0.])
        );
        let mut wrong = effect.clone();
        wrong["model"]["world"][0] = json!(0.5);
        assert_ne!(validated.canonical_world(&frame, &wrong).unwrap(), actual);
    }

    #[test]
    fn clamped_model_faces_observed_movement_and_keeps_its_relative_transform() {
        let frame = json!({"combat_tick":6,"projectiles":[{"id":1,"position":[5.,0.,0.],"velocity":[1.,-2.,0.]}]});
        let mut validated = follower(true);
        validated.clamped_model_steps.insert(
            model_step_key(&frame, &frame["projectiles"][0]),
            [1., 0., 0.],
        );
        let effect = json!({"bank":"bank","member":0,"attachment":{"kind":"projectile","projectile":1},
            "model":{"world":[0.,-1.,0.,5., 0.,0.,1.,0., -1.,0.,0.,0.]}});
        let expected = Some([1., 0., 0., 0., 0., 1., 0., 0., 0., 0., 1., 0.]);
        assert_eq!(
            validated.canonical_world(&frame, &effect).unwrap(),
            expected
        );
        let mut wrong = effect.clone();
        wrong["model"]["world"][3] = json!(5.1);
        assert_ne!(validated.canonical_world(&frame, &wrong).unwrap(), expected);
        validated.clamped_model_steps.clear();
        assert_ne!(
            validated.canonical_world(&frame, &effect).unwrap(),
            expected
        );
    }
}

fn pinned_effects(template: &Template) -> Result<SourceBank> {
    requirements!("expected an effects template" => matches!(template.kind, TemplateKind::Effects));
    template.content.effects()
}

fn validate_static_model_lifetime(
    source: &Trace,
    native: &Trace,
    launch: &Launch,
    validated: &Validated,
) -> Result<bool> {
    if launch.motion.response.is_some() {
        return Ok(false);
    }
    let Some(first) = source
        .frames
        .iter()
        .flat_map(|frame| frame["effect_models"].as_array().into_iter().flatten())
        .find(|model| model["attachment"]["projectile"] == launch.projectile)
    else {
        return Ok(false);
    };
    let Some(binding) = validated.binding(first)? else {
        return Ok(false);
    };
    let bank = pinned_effects(&binding.template)?;
    requirements!("model lifetime has inconsistent authored bank" =>
        binding.template.content.source_digest()? == binding.bank,
        binding.member == u64::from(binding.template.index)
    );
    let Some(Declaration::ModelParticle {
        template,
        binding: mesh,
        ..
    }) = bank.actors.get(binding.template.index as usize)
    else {
        return Ok(false);
    };
    let state = &template.state;
    let geometry_still = matches!(&state.geometry,
        resonance_content::battle_effect::ParticleGeometry::Size {velocity,acceleration,..}
        if *velocity==[0.;3] && *acceleration==[0.;3]);
    if mesh.animation.is_some()
        || template.lifetime.is_some()
        || !template.follow_origin
        || !template.follow_orientation
        || !binding.follow_origin
        || !binding.follow_orientation
        || [
            state.offset,
            state.velocity,
            state.acceleration,
            state.angular_velocity,
            state.orbit,
        ]
        .iter()
        .any(|value| *value != [0.; 3])
        || template.jerk != [0.; 3]
        || template.orbit_velocity != [0.; 3]
        || !geometry_still
    {
        return Ok(false);
    }
    validate_static_model_samples(source, native, launch.projectile, validated, binding)
}

fn validate_static_model_samples(
    source: &Trace,
    native: &Trace,
    projectile: u64,
    validated: &Validated,
    binding: &FollowModel,
) -> Result<bool> {
    let mut expected = None;
    for trace in [source, native] {
        for frame in &trace.frames {
            let shot = select!(frame.rows("projectiles")?, id = projectile).unique()?;
            let models = super::compare::effect_models(frame)?
                .iter()
                .filter(|model| model["attachment"]["projectile"] == projectile);
            let Some(model) = models
                .observed_when(shot.is_some())
                .context("owned model lifetime differs from its projectile")?
            else {
                continue;
            };
            requirements!("owned model identity or animation changed" =>
                observes!(
                    model,
                    owner = shot.unwrap()["owner"],
                    bank = binding.bank,
                    member = binding.member
                ),
                model["model"]["clip"].is_null(), model["model"]["frame"].is_null()
            );
            let matrix = validated
                .canonical_world(frame, model)?
                .context("owned model lacks its relative transform")?;
            let reference = expected.get_or_insert(matrix);
            compare_axes(&[("owned model relative transform", matrix, *reference)])?;
        }
    }
    Ok(expected.is_some())
}

fn launch_definition(launch: &Launch) -> Result<Projectile> {
    if let Some(action) = &launch.authored_action {
        return Ok(action.emission()?.0);
    }
    let Template {
        content,
        kind,
        index,
    } = &launch.template;
    content.source_digest()?;
    let index = *index as usize;
    match *kind {
        TemplateKind::Projectiles => content.projectiles()?.records.into_iter().nth(index),
        TemplateKind::Scene => {
            let (scene, _) = content.scene()?;
            scene
                .projectiles
                .into_iter()
                .nth(index)
                .map(|row| row.projectile)
        }
        TemplateKind::Enemy(id) => {
            let original =
                u8::try_from(id).context("enemy ID exceeds the GameCube source range")?;
            resonance_importer::inspect_enemy_projectiles(&content.source()?, original, |path| {
                content.read(path)
            })?
            .into_iter()
            .nth(index)
        }
        TemplateKind::Effects => None,
    }
    .context("missing authored projectile template")
}

// Emissions share the model identity and both clocks. Unlike programs,
// repeated declarations at a single time are coalesced by both observers.
type TrailEvent = (&'static str, u64, String, u64, (u64, u64));

fn trail_event_key(event: &Value) -> Option<TrailEvent> {
    let (kind, id) = match event["kind"].as_str()? {
        "program_started" => ("program_started", "program"),
        "declaration_started" => ("declaration_started", "member"),
        _ => return None,
    };
    Some((
        kind,
        event["owner"].as_u64()?,
        event["bank"].as_str()?.into(),
        event[id].as_u64()?,
        event.event_clock().ok()?,
    ))
}

fn trail_model_key(frame: &Value, model: &Value) -> Result<(u64, EffectKey)> {
    Ok((frame.uint("combat_tick")?, effect_key(model)?))
}

impl Validated {
    /// Remove only the exact birth events whose per-run trail schedule and
    /// complete particle lifetime were checked below. Contacts stay untouched.
    pub(super) fn retain_events(&self, side: usize, events: &mut Vec<Value>) -> Result<()> {
        let mut counts = self.trail_events[side].clone();
        events.retain(|event| {
            if let Some(count) = trail_event_key(event).and_then(|key| counts.get_mut(&key))
                && *count > 0
            {
                *count -= 1;
                return false;
            }
            true
        });
        requirements!("qualified trail events disappeared before comparison" =>
            counts.values().all(|count| *count == 0)
        );
        Ok(())
    }

    /// A free trail retains its own recorded birth origin after its projectile
    /// moves. Normalize only that proven translation; compare every local matrix.
    pub(super) fn canonicalize_trail_model(
        &self,
        side: usize,
        frame: &Value,
        model: &mut Value,
    ) -> Result<()> {
        if let Some(origin) = self.trail_model_origins[side].get(&trail_model_key(frame, model)?) {
            let mut matrix = model_world(model)?;
            matrix.translation -= DVec3::from_array(*origin);
            model["model"]["world"] = serde_json::to_value(row_major(matrix))?;
        }
        Ok(())
    }
}

fn validate_trail(
    source: &Trace,
    native: &Trace,
    launch: &Launch,
    trail: &Trail,
    ground: bool,
    validated: &mut Validated,
) -> Result<()> {
    let bindings = launch_definition(launch)?.bindings;
    let effect = if ground {
        bindings.ground_effect
    } else {
        bindings.trail_effect
    };
    requirements!("trail schedule differs from authored projectile" =>
        (ground
            || trail.interval > 0
                && bindings.trail_interval.map(u64::from) == Some(trail.interval)),
        u32::from(effect.member) == trail.template.index
    );
    let bank = pinned_effects(&trail.template)?;
    requirements!("trail bank differs from its source bytes" =>
        trail.template.content.source_digest()? == trail.bank
    );
    let program = bank
        .programs
        .get(trail.template.index as usize)
        .context("missing trail program")?;
    let Some((particle, _)) = super::content_evidence::single_birth(program) else {
        return Ok(());
    };
    let member = u64::from(particle);
    let Some(declaration) = bank.actors.get(usize::from(particle)) else {
        return Ok(());
    };
    let Ok(template) = declaration.template() else {
        return Ok(());
    };
    let Some(lifetime) = template.lifetime.filter(|value| *value > 0).map(u64::from) else {
        return Ok(());
    };
    if template.follow_origin || template.follow_orientation {
        return Ok(());
    }
    for (side, trace) in [source, native].into_iter().enumerate() {
        let onset = trace.onset()?;
        let particles = trace.particles(|row| row["id"].is_u64())?;
        let events = trace.events.iter().filter_map(trail_event_key).fold(
            BTreeMap::new(),
            |mut counts, key| {
                *counts.entry(key).or_insert(0usize) += 1;
                counts
            },
        );
        let birth = projectile_events(trace, launch.projectile, "projectile_started")
            .next()
            .context("missing trail projectile birth")?;
        let born = birth.uint("clock")?;
        let mut ground_emitted = false;
        for frame in &trace.frames {
            let at = frame.frame_clock()?.elapsed(onset)?;
            let clock = at.combat;
            let Some(shot) = frame.shot(launch.projectile) else {
                continue;
            };
            let mut origin = shot.vector("position")?;
            if ground {
                if ground_emitted || origin[1] >= f64::from(0.1_f32) {
                    continue;
                }
                ground_emitted = true;
                origin[1] = 0.;
            } else if (clock - born) % trail.interval != 0 {
                continue;
            }
            let id = select!(
                frame.rows("particles")?,
                owner = birth["owner"],
                bank = trail.bank,
                member,
                age = 1
            )
            .filter(|particle| {
                particle.vector("origin").is_ok_and(|value| {
                    value
                        .into_iter()
                        .zip(origin)
                        .all(|(a, b)| (a - b).abs() <= 0.01)
                })
            })
            .witness("trail emission lacks its unique source-relative particle")?
            .uint("id")?;
            let samples = &particles[&id].samples;
            let mut expected = trace.frames.iter().enumerate().filter(|(_, row)| {
                row["combat_tick"]
                    .as_u64()
                    .and_then(|tick| tick.checked_sub(onset.combat))
                    .is_some_and(|tick| (clock..clock + lifetime).contains(&tick))
            });
            for sample in samples {
                requirements!("trail particle lifetime differs from its authored duration" =>
                    expected.next().is_some_and(|(index,_)| index == sample.index)
                );
                let (at, particle, sample) = (sample.clock.0, sample.row, sample.frame);
                requirements!("trail particle identity or update age changed" =>
                    observes!(particle, owner = birth["owner"], bank = trail.bank, member),
                    particle["age"] == at - clock + 1, particle["initialized"] == true
                );
                let observed_origin = particle.vector("origin")?;
                compare_axes(&[("trail particle retained origin", observed_origin, origin)])?;
                if matches!(declaration, Declaration::ModelParticle { .. }) {
                    let model = select!(
                        sample.rows("effect_models")?,
                        owner = birth["owner"],
                        bank = trail.bank,
                        member,
                        model = particle["model"]
                    )
                    .filter(|model| model["attachment"].is_null())
                    .witness("trail model lacks its unique observed particle")?;
                    validated.trail_model_origins[side]
                        .insert(trail_model_key(sample, model)?, origin);
                }
            }
            requirements!("trail cleanup was not fully observed" =>
                samples.len() as u64 == lifetime, expected.next().is_none()
            );
            for (kind, slot) in [
                ("program_started", u64::from(trail.template.index)),
                ("declaration_started", member),
            ] {
                let key = (
                    kind,
                    birth.uint("owner")?,
                    trail.bank.clone(),
                    slot,
                    (clock, at.presentation),
                );
                let observed = events.get(&key).copied().unwrap_or_default();
                let count = validated.trail_events[side].entry(key).or_default();
                if kind == "declaration_started" {
                    *count = 1;
                } else {
                    *count += 1;
                }
                requirements!("authored trail birth is missing or incorrectly timed" => observed >= *count);
            }
        }
    }
    Ok(())
}

#[cfg(test)]
mod lifecycle_contract_tests {
    use super::*;
    use serde_json::json;

    fn frame(position: f64) -> Value {
        json!({"combat_tick":0,"projectiles":[{"id":1,"owner":0,"position":[position,0.,0.],"velocity":[0.,0.,1.]}],
            "effect_models":[{"owner":0,"bank":"bank","member":0,"ordinal":1,"attachment":{"kind":"projectile","projectile":1},
                "model":{"clip":null,"frame":null,"world":[1.,0.,0.,position,0.,0.,1.,0.,0.,-1.,0.,0.]}}]})
    }

    #[test]
    fn model_lifetime_keeps_every_owned_model_and_relative_matrix() {
        let source = Trace {
            case: "lifetime".into(),
            setup: json!({}),
            frames: vec![
                frame(0.),
                frame(1.),
                json!({"projectiles":[],"effect_models":[]}),
            ],
            assessment: json!({}),
            ..Trace::default()
        };
        let mut native: Trace = source.clone();
        native.frames[0] = frame(2.);
        native.frames[1] = frame(4.);
        let validated = follower(true);
        let check = |native: &Trace| {
            validate_static_model_samples(&source, native, 1, &validated, &validated.follow[0])
        };
        assert!(check(&native).unwrap());
        for field in ["bank", "owner", "member"] {
            let mut wrong: Trace = native.clone();
            wrong.frames[1]["effect_models"][0][field] = json!(99);
            assert!(check(&wrong).is_err(), "{field}");
        }
        rejects!(
            native,
            wrong,
            check(&wrong),
            wrong.frames[1]["effect_models"] = json!([]),
            wrong.frames[2]["effect_models"] = native.frames[1]["effect_models"].clone(),
            wrong.frames[1]["effect_models"][0]["model"]["world"][0] = json!(2.),
            wrong.frames[1]["effect_models"][0]["model"]["clip"] = json!(1),
        );
    }

    #[test]
    fn qualified_trail_events_do_not_remove_contacts_or_unattributed_births() {
        let birth = json!({"kind":"program_started","owner":0,"bank":"bank","program":1,"clock":2,"presentation_clock":2});
        let hit = json!({"kind":"hit","owner":0,"target":1,"projectile":1,"clock":2});
        let mut other = birth.clone();
        other["clock"] = json!(3);
        let mut validated = Validated::default();
        validated.trail_events[0].insert(trail_event_key(&birth).unwrap(), 1);
        let mut events = vec![birth.clone(), hit.clone(), other.clone()];
        validated.retain_events(0, &mut events).unwrap();
        assert_eq!(events, vec![hit, other.clone()]);
        assert!(validated.retain_events(0, &mut vec![other]).is_err());
        let mut duplicate = vec![birth.clone(), birth.clone()];
        validated.retain_events(0, &mut duplicate).unwrap();
        assert_eq!(duplicate, vec![birth]);
    }

    #[test]
    fn trail_model_translation_preserves_local_offset_rotation_and_scale() {
        let frame = json!({"combat_tick":7});
        let mut model = json!({"owner":0,"bank":"bank","member":1,"ordinal":2,"model":{"world":[0.,2.,0.,15.,-3.,0.,0.,26.,0.,0.,4.,37.]}});
        let mut validated = Validated::default();
        validated.trail_model_origins[0]
            .insert(trail_model_key(&frame, &model).unwrap(), [10., 20., 30.]);
        validated
            .canonicalize_trail_model(0, &frame, &mut model)
            .unwrap();
        observe!(
            model["model"]["world"] => json!([0., 2., 0., 5., -3., 0., 0., 6., 0., 0., 4., 7.]),
        );
    }
}

#[cfg(test)]
mod supplemental_hp_tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn hp_conservation_includes_observed_poison_and_rejects_unexplained_loss() {
        let mut trace = Trace {
            case: "poison-hp".into(),
            setup: json!({}),
            frames: [100, 90, 85]
                .into_iter()
                .enumerate()
                .map(|(clock, hp)| json!({"combat_tick":clock,"actors":[{"actor":1,"hp":hp}]}))
                .collect(),
            events: vec![
                json!({"kind":"hit","target":1,"clock":1,"hp_change":-10}),
                json!({"kind":"poison_pulse","target":1,"clock":2,"amount":5}),
            ],
            assessment: json!({}),
            ..Trace::default()
        };
        assert!(validate_contact_hp(&trace, 1).is_ok());
        trace.events[1]["amount"] = json!(4);
        assert!(validate_contact_hp(&trace, 1).is_err());
        trace.events.pop();
        assert!(validate_contact_hp(&trace, 1).is_err());
    }
}

#[cfg(test)]
mod steering_contract_tests {
    use super::*;
    use serde_json::json;

    fn fixture() -> (Trace, Launch) {
        let frames = (0..6)
            .map(|clock| {
                json!({
                    "combat_tick":clock,
                    "actors":[{"actor":0,"position":[1000.,0.,0.]}],
                    "projectiles":if (1..5).contains(&clock) {
                        json!([{"id":1,"owner":1,"target":0,
                            "position":[f64::from(clock-1)*4.,0.,0.],"velocity":[1.,0.,0.]}])
                    } else {json!([])}
                })
            })
            .collect();
        let trace = Trace {
            case: "steering".into(),
            setup: json!({}),
            frames,
            events: vec![
                json!({"kind":"projectile_started","projectile":1,"owner":1,"target":0,"clock":1}),
                json!({"kind":"hit","projectile":1,"clock":3}),
                json!({"kind":"projectile_expired","projectile":1,"clock":5}),
            ],
            assessment: json!({}),
            ..Trace::default()
        };
        let launch = serde_json::from_value(json!({"projectile":1,
            "template":{"kind":"projectiles","content":test_evidence("unused", &"a".repeat(64)),"index":0},
            "origin":[0.,0.,0.],"heading":0.,"velocity":[0.,0.,0.],"acceleration":[0.,0.,0.],
            "motion":{"velocity_jitter":[0.,0.,0.],"speed":4.,"steering":{"blend":90.,"start":0,"end":null,"planar":true}},
            "clamp_ground":false,"lifetime":90,
            "authored_action":{"enemy":0,"content":test_evidence("unused", &"a".repeat(64)),"index":0,"clock":1}
        }))
        .unwrap();
        (trace, launch)
    }

    #[test]
    fn steering_keeps_recurrence_birth_and_retirement_checks() {
        let (source, launch) = fixture();
        let (mut native, _) = fixture();
        for frame in &mut native.frames[1..5] {
            frame["projectiles"][0]["position"][0] =
                json!(frame["projectiles"][0]["position"][0].as_f64().unwrap() + 0.0001);
        }
        validate_steering_history(&source, &native, &launch).unwrap();
        rejects!(
            source,
            wrong,
            validate_steering_history(&source, &wrong, &launch),
            wrong.frames[2]["projectiles"][0]["velocity"][2] = json!(0.1),
            wrong.frames[2]["projectiles"][0]["position"][0] = json!(5.),
            wrong.frames[1]["projectiles"][0]["position"][0] = json!(1.),
            wrong.events[2]["clock"] = json!(4),
        );
    }
}
