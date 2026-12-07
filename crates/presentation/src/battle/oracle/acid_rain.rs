//! Check each rain drop and its floor callback before comparing stochastic splashes.
use super::{
    Observation, Trace, Witness,
    compare::{axes, near},
};
use anyhow::{Context as ContextExt, Result, ensure};
use resonance_content::battle_effect::{
    EffectOperation, ParticleBirth, ScheduledEvent, SourceBank, declaration::Declaration,
};
use resonance_content::requirements;
use serde_json::{Value, json};
use std::collections::{BTreeMap, BTreeSet};

const RAIN_BANK: &str = "7fd0598c911b5fe5467c822140897fe8d65108592ade8a89dc65b40230bd5e82";
const RAIN_PROGRAM: u64 = 1;
const FLOOR_PROGRAM: u64 = 2;
type Clock = (u64, u64);

/// Only independently validated floor callbacks are removed. The parent program,
/// drop declarations, debuffs, actor state, payment and action completion remain.
pub(super) fn retain_gameplay(
    source: &Trace,
    native: &Trace,
    events: &mut [Vec<Value>; 2],
) -> Result<()> {
    let Some(registrations) = source.setup["stored_scenes"]["registrations"].as_array() else {
        return Ok(());
    };
    let Some(registration) = select!(registrations, bank_sha256 = RAIN_BANK)
        .unique()
        .context("ambiguous rain registration")?
    else {
        return Ok(());
    };
    ensure!(
        native.setup["stored_scenes"]["registrations"]
            .as_array()
            .is_some_and(|entries| entries.contains(registration)),
        "rain registration differs"
    );
    let (_, bank) = super::content_evidence::registered_scene(registration)?;
    let evidence = super::content_evidence::Evidence::parse(&registration["effects"])?;
    let contract = Contract::read(
        &bank,
        evidence.current_template(2)?,
        evidence.current_template(0)?,
    )?;
    let owner = source.setup.uint("owner")?;
    ensure!(native.setup["owner"] == owner, "rain owner differs");
    for trace in [source, native] {
        validate_run(trace, owner, &contract)?;
    }
    for events in events {
        events.retain(|event| {
            !(observes!(event, owner, bank = RAIN_BANK)
                && (observes!(event, kind = "program_started", program = FLOOR_PROGRAM)
                    || observes!(
                        event,
                        kind = "declaration_started",
                        member = contract.splash
                    )))
        });
    }
    Ok(())
}

struct Contract {
    drop: u64,
    splash: u64,
    emissions: BTreeMap<u64, usize>,
    bounds: [[f64; 3]; 3],
    velocity: [f64; 3],
    drop_lifetime: usize,
    splash_lifetime: usize,
    splash_offset: [f64; 3],
}

impl Contract {
    fn read(bank: &SourceBank, drop_member: u64, splash_member: u64) -> Result<Self> {
        let particle = |id: u64| {
            let Some(Declaration::Particle { template, .. }) = bank.actors.get(id as usize) else {
                anyhow::bail!("rain member {id} is not a particle")
            };
            Ok(template)
        };
        let drop = particle(drop_member)?;
        let splash = particle(splash_member)?;
        let floor = bank
            .programs
            .get(FLOOR_PROGRAM as usize)
            .context("missing rain splash")?;
        requirements!("unsupported rain callback recipe" =>
            drop.floor_effect == Some(FLOOR_PROGRAM as u16), !drop.follow_origin,
            !drop.follow_orientation, drop.state.acceleration == [0.; 3], drop.jerk == [0.; 3],
            splash.state.velocity == [0.; 3], splash.state.acceleration == [0.; 3],
            floor
            == &[ScheduledEvent {
                at: 0,
                operation: EffectOperation::Spawn {
                    particle: splash_member as u8,
                    blend: None,
                    palette: None,
                    birth: Box::new(ParticleBirth::default())
                }
            }]
        );
        let program = bank
            .programs
            .get(RAIN_PROGRAM as usize)
            .context("missing rain program")?;
        let mut bounds = None;
        let mut emissions = BTreeMap::new();
        for event in program {
            let EffectOperation::Spawn {
                particle, birth, ..
            } = &event.operation
            else {
                anyhow::bail!("unsupported rain emission");
            };
            requirements!("unsupported rain emission" =>
                u64::from(*particle) == drop_member,
                **birth == ParticleBirth {random_draws:3,offset:birth.offset.clone(),..Default::default()}
            );
            let mut observed = [[0.; 3]; 3];
            for (bound, range) in observed.iter_mut().zip(&birth.offset) {
                let range = range
                    .as_ref()
                    .and_then(|field| field.as_range())
                    .context("missing or compound rain offset")?;
                *bound = [range.min, range.max, range.step].map(f64::from);
                requirements!("invalid rain birth range" =>
                    bound.iter().all(|x| x.is_finite()), bound[0] <= bound[1], bound[2] > 0.
                );
            }
            ensure!(
                *bounds.get_or_insert(observed) == observed,
                "rain birth ranges change within program"
            );
            // The first scheduler visit executes declarations at both ages 0 and 1.
            *emissions.entry(u64::from(event.at).max(1)).or_default() += 1;
        }
        let bounds = bounds.context("empty rain program")?;
        let velocity = drop.state.velocity.map(f64::from);
        ensure!(velocity[1] < 0., "rain does not fall");
        Ok(Self {
            drop: drop_member,
            splash: splash_member,
            emissions,
            bounds,
            velocity,
            drop_lifetime: drop.lifetime.context("missing drop lifetime")? as usize,
            splash_lifetime: splash.lifetime.context("missing splash lifetime")? as usize,
            splash_offset: splash.state.offset.map(f64::from),
        })
    }
}

fn validate_run(trace: &Trace, owner: u64, contract: &Contract) -> Result<()> {
    let start = trace.onset()?;
    let parent = trace
        .program_starts(owner, RAIN_BANK, RAIN_PROGRAM)
        .witness("rain must have one observed parent program")?
        .event_clock()?;
    let admission = trace
        .frames
        .iter()
        .find(|frame| frame["combat_tick"] == start.combat + parent.0)
        .context("rain parent frame is missing")?;
    let actor = admission.actor(owner).context("missing rain owner")?;
    let (sin, cos) = actor.number("heading")?.to_radians().sin_cos();
    let velocity = [
        cos * contract.velocity[0] + sin * contract.velocity[2],
        contract.velocity[1],
        cos * contract.velocity[2] - sin * contract.velocity[0],
    ];
    let lives = trace.particles(|row| row["bank"] == RAIN_BANK)?;
    let mut births = BTreeMap::<Clock, usize>::new();
    let mut crossings = BTreeMap::<Clock, Vec<[f64; 3]>>::new();
    let mut splashes = Vec::new();
    for life in lives.values() {
        let life = &life.samples;
        requirements!("unexpected rain particle binding" =>
            life.iter().all(|sample| {
                let particle = sample.row;
                particle["owner"] == owner
                    && (particle["member"] == contract.drop || particle["member"] == contract.splash)
                    && particle["model"].is_null() && particle["owner_bone"].is_null()
            })
        );
        let initialized: Vec<_> = life
            .iter()
            .filter(|sample| sample.row["initialized"] == true)
            .collect();
        let first = initialized
            .first()
            .context("rain particle never initialized")?;
        let member = first.row.uint("member")?;
        requirements!("rain particle admission differs" =>
            life.len() - initialized.len() <= 1,
            life.iter().all(|sample| sample.row["member"] == member
                && (sample.row["initialized"] == true
                    || sample.row["age"] == 0 && sample.clock.0 + 1 == first.clock.0))
        );
        let lifetime = if member == contract.drop {
            contract.drop_lifetime
        } else {
            contract.splash_lifetime
        };
        requirements!("rain particle lifetime differs" =>
            lifetime > 0, initialized.len() == lifetime
        );
        let origin = first.row.vector("origin")?;
        let offset = first.row.vector("offset")?;
        if member == contract.drop {
            *births.entry(first.clock).or_default() += 1;
            axes(origin, [0., 0., 0.], "rain emission origin")?;
            let birth = [
                offset[0] - velocity[0],
                offset[1] - velocity[1],
                offset[2] - velocity[2],
            ];
            let local = [
                cos * birth[0] - sin * birth[2],
                birth[1],
                cos * birth[2] + sin * birth[0],
            ];
            for (value, [min, max, step]) in local.into_iter().zip(contract.bounds) {
                near(value, value.clamp(min, max), "rain birth range")?;
                near(
                    value,
                    min + ((value - min) / step).round() * step,
                    "rain birth step",
                )?;
            }
        } else {
            splashes.push((first.clock, origin));
        }
        let mut crossed = false;
        for (age, sample) in initialized.iter().enumerate() {
            requirements!("rain particle clock differs" =>
                sample.clock == (first.clock.0 + age as u64, first.clock.1 + age as u64),
                sample.row["age"] == age + 1
            );
            axes(sample.row.vector("origin")?, origin, "rain particle origin")?;
            let expected = if member == contract.drop {
                std::array::from_fn(|axis| offset[axis] + velocity[axis] * age as f64)
            } else {
                contract.splash_offset
            };
            axes(
                sample.row.vector("offset")?,
                expected,
                "rain particle motion",
            )?;
            let position = sample.row.vector("offset")?;
            if member == contract.drop && !crossed && origin[1] + position[1] < 0. {
                crossings
                    .entry(sample.clock)
                    .or_default()
                    .push(std::array::from_fn(|axis| origin[axis] + position[axis]));
                crossed = true;
            }
        }
    }
    let expected_births: BTreeMap<_, _> = contract
        .emissions
        .iter()
        .map(|(age, count)| ((parent.0 + age, parent.1 + age), *count))
        .collect();
    ensure!(births == expected_births, "rain drop emissions differ");
    let mut programs = BTreeMap::<Clock, usize>::new();
    let mut declarations = BTreeSet::new();
    let mut declaration_count = 0;
    for event in &trace.events {
        if event["bank"] != RAIN_BANK || event["owner"] != owner {
            continue;
        }
        if event["kind"] == "program_started" && event["program"] == FLOOR_PROGRAM {
            *programs.entry(event.event_clock()?).or_default() += 1;
        }
        if event["kind"] == "declaration_started" && event["member"] == contract.splash {
            declarations.insert(event.event_clock()?);
            declaration_count += 1;
        }
    }
    requirements! {
        "rain floor callbacks differ from strict crossings" =>
            programs
                == crossings
                    .iter()
                    .map(|(clock, points)| (*clock, points.len()))
                    .collect();
        "rain splash declarations differ" =>
            declarations == programs.keys().copied().collect(),
            declaration_count == declarations.len();
    }
    for (clock, origin) in splashes {
        let candidates = crossings
            .get_mut(&clock)
            .context("rain splash without floor crossing")?;
        let index = candidates
            .iter()
            .position(|point| axes(*point, origin, "rain splash position").is_ok())
            .context("rain splash origin differs from floor crossing")?;
        candidates.swap_remove(index);
    }
    requirements!("rain crossing has no splash" => crossings.values().all(Vec::is_empty));
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    const DROP: u64 = 2;
    const SPLASH: u64 = 0;

    fn fixture() -> (Trace, Contract) {
        let contract = Contract {
            drop: DROP,
            splash: SPLASH,
            emissions: BTreeMap::from([(1, 2)]),
            bounds: [[0., 0., 1.], [780., 845., 65.], [0., 0., 1.]],
            velocity: [0., -65., 0.],
            drop_lifetime: 13,
            splash_lifetime: 25,
            splash_offset: [0., 1., 0.],
        };
        let frames = (0..39)
            .map(|clock| {
                let mut particles = Vec::new();
                if (1..=13).contains(&clock) {
                    for (id, height) in [(1, 780.), (2, 845.)] {
                        particles.push(json!({"id":id,"owner":0,"bank":RAIN_BANK,"member":DROP,
                        "initialized":true,"age":clock,"origin":[0.,0.,0.],
                        "offset":[0.,height-65.*clock as f64,0.],"owner_bone":null,"model":null}));
                    }
                }
                if (13..38).contains(&clock) {
                    particles.push(json!({"id":3,"owner":0,"bank":RAIN_BANK,"member":SPLASH,
                    "initialized":true,"age":clock-12,"origin":[0.,-65.,0.],
                    "offset":[0.,1.,0.],"owner_bone":null,"model":null}));
                }
                json!({"combat_tick":clock,"presentation_tick":clock,"particles":particles,
                "actors":[{"actor":0,"heading":0.}]})
            })
            .collect();
        let events = vec![
            json!({"kind":"program_started","owner":0,"bank":RAIN_BANK,"program":RAIN_PROGRAM,"clock":0,"presentation_clock":0}),
            json!({"kind":"program_started","owner":0,"bank":RAIN_BANK,"program":FLOOR_PROGRAM,"clock":13,"presentation_clock":13}),
            json!({"kind":"declaration_started","owner":0,"bank":RAIN_BANK,"member":SPLASH,"clock":13,"presentation_clock":13}),
        ];
        (
            Trace {
                case: "rain".into(),
                frames,
                events,
                ..Trace::default()
            },
            contract,
        )
    }

    #[test]
    fn rain_callbacks_require_strict_crossings_and_complete_particle_lifetimes() {
        let (trace, contract) = fixture();
        validate_run(&trace, 0, &contract).unwrap();
        rejects!(
            trace,
            wrong,
            validate_run(&wrong, 0, &contract),
            wrong.events.remove(1),
            // The other drop reaches zero without crossing below it.
            wrong.events.push(wrong.events[1].clone()),
            wrong.frames[5]["particles"][0]["offset"][1] = json!(0.),
            wrong.frames[13]["particles"][2]["origin"][0] = json!(5.),
            wrong.frames[37]["particles"] = json!([]),
            // Omit a whole drop, including its birth and retirement.
            for frame in &mut wrong.frames {
                frame["particles"]
                    .as_array_mut()
                    .unwrap()
                    .retain(|p| p["id"] != 2);
            },
        );
    }
}
