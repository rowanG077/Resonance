//! Original GQSEAF Disc 1, Dolphin 2609a MEM1 observations (2026-12-19).
//! Disc SHA-256 e9328d7b825269d1d834c3c53fa71cef6b8e4b973b516113d5a53f32bff1bce3.
//! Each row identifies the trace and SHA-256 of its full observation stream.
//! Register the first input visit at action 5, phase 0, on the recorded combat
//! clock. Phase 1 starts the chant one visit later. The numbers here are
//! character, arte and EX record IDs resolved against the live library. For
//! example, Genis casts arte 66 (native action selector 204). Formation 399
//! runs with a single manual caster and a neutral opponent to isolate timing.
//! These measurements cover the spell and caster clocks independently of AI,
//! targeting and hit geometry. They do not measure controller polling delay.
use super::*;
use crate::fire_ball::Volley;
use resonance_battle::conditions::{Condition, ConditionSet};
use std::collections::BTreeMap;

/// Read from the saved party and Dolphin's selector and condition flags.
/// The offline verifier checks these registrations against the full archives.
#[derive(serde::Deserialize)]
#[serde(deny_unknown_fields)]
struct Recording {
    state: String,
    actor: u8,
    shortcut: u16,
    selector: u16,
    #[serde(default)]
    ex: [u32; 4],
    /// First inactive visit, one tick after the recorded zero.
    expires: Option<(Condition, u32)>,
}

#[derive(serde::Deserialize)]
#[serde(deny_unknown_fields)]
struct Cast {
    trace: String,
    sha256: String,
    character: u8,
    arte: u16,
    admission: u32,
    tp: Vec<(u32, u16)>,
    /// First occupied and first free primary slot samples.
    release: u32,
    free: u32,
    /// First return to action 3, independent of the spell lifetime.
    idle: u32,
    #[serde(default)]
    ex: [u32; 4],
    /// Condition and last active tick, when its counter reaches zero.
    effect: Option<(Condition, u32)>,
}

#[test]
#[ignore = "requires current named battle assets; CPU only"]
fn resident_spells_match_recorded_combat_clocks() -> Result<()> {
    let casts: Vec<Cast> = serde_json::from_str(include_str!("residents.json"))?;
    let mut recordings: BTreeMap<String, Recording> =
        serde_json::from_str(include_str!("resident-sources.json"))?;
    assert_eq!(recordings.len(), 35);
    let mut cases = Vec::new();
    for cast in casts {
        let source = recordings
            .remove(&cast.trace)
            .with_context(|| format!("unknown or duplicate recording {}", cast.trace))?;
        observe!(format_args!("{} selector {} state {}", cast.trace, source.selector, source.state);
            cast.character => source.actor;
            cast.arte => source.shortcut;
            cast.ex => source.ex;
            cast.effect.map(|(kind, zero)| (kind, zero + 1)) => source.expires;
        );
        cases.push((source, cast));
    }
    assert!(
        recordings.is_empty(),
        "missing casts: {:?}",
        recordings.keys()
    );
    let fixture = ColdEncounter::load()?;
    for (source, cast) in cases {
        replay(&fixture, &source, &cast)
            .with_context(|| format!("{} ({})", cast.trace, cast.sha256))?;
    }
    Ok(())
}

fn replay(fixture: &ColdEncounter, source: &Recording, cast: &Cast) -> Result<()> {
    let skills = native_slots(&fixture.files, source.ex)?;
    let mut battle = fixture.battle_with_loadout(
        source.actor,
        &[source.shortcut],
        Control::Manual,
        399,
        skills,
        |_| {},
    )?;
    let owner = ActorId::from_index(0)?;
    let id = technique_id(&fixture.files, source.shortcut)?;
    let action = battle
        .prepared_technique(owner, id)
        .context("missing recorded arte")?
        .action;
    let mut input = assigned(id);
    let mut volley = Volley::default();
    let mut tp = battle.actors()[owner].tp;
    assert_eq!(tp, 500, "{}", cast.trace);
    let mut changes = Vec::new();
    let watched = ConditionSet::of(&[
        Condition::AttackUp,
        Condition::DefenseUp,
        Condition::Enchanted,
    ]);
    let end = cast
        .free
        .max(cast.idle)
        .max(source.expires.map_or(0, |(_, tick)| tick));
    for t in cast.admission..=end {
        let frame = battle.step(std::mem::take(&mut input))?;
        let actor = &frame.actors[owner];
        if t == cast.admission + 1 {
            assert_eq!(starts(&frame, owner, action), 1, "{}", cast.trace);
        }
        volley.record(&frame, owner, t, true, None);
        let phase = if t == cast.admission {
            Activity::Approaching
        } else if t < cast.release {
            Activity::Casting { held: false }
        } else if t < cast.idle {
            Activity::Recovering
        } else {
            Activity::Idle
        };
        // One non-ready visit (action 2) separates recovery from idle.
        observe!(format_args!("{} at {t}", cast.trace);
            actor.activity => phase;
            volley.parent_done => t >= cast.idle - 1;
        );
        if actor.tp != tp {
            tp = actor.tp;
            changes.push((t, tp));
        }
        // GC slot +0x16e0 counts from age 0 on the release visit. The
        // battle API publishes the next age once this visit finishes.
        let age = volley.release.and_then(|id| battle.action_age(id));
        let expected = (cast.release..cast.free)
            .contains(&t)
            .then(|| t - cast.release + 1);
        assert_eq!(age, expected, "{} slot at {t}", cast.trace);
        let active = cast
            .effect
            .filter(|&(_, zero)| (cast.release..=zero).contains(&t));
        assert_eq!(
            actor.conditions.effective().intersection(watched),
            active.map_or(ConditionSet::EMPTY, |(kind, _)| ConditionSet::of(&[kind])),
            "{} at {t}",
            cast.trace
        );
        if let Some((condition, zero)) = active {
            // Bit 37 tracks the enchantment. Its duration is on bit 32 (Quartz).
            let clock = if condition == Condition::Enchanted {
                Condition::Quartz
            } else {
                assert_eq!(
                    actor.conditions.magnitude(condition),
                    10,
                    "{} at {t}",
                    cast.trace
                );
                condition
            };
            assert_eq!(
                actor.conditions.remaining(clock),
                Some(zero - t),
                "{} at {t}",
                cast.trace
            );
        }
    }
    if (source.actor, source.shortcut) == (3, 66) {
        // Genis's three objects enter the list at t435, 443 and 451. The
        // recording has no lifecycle byte, so compare spacing independently
        // of the later ProjectileStarted cue on the first motion visit.
        let [a, b, c] = volley.shots.as_slice() else {
            bail!("Fire Ball shots: {:?}", volley.shots)
        };
        assert_eq!([b - a, c - b], [8, 8], "{}", cast.trace);
    }
    observe!(&cast.trace;
        changes => cast.tp;
        volley.released_at => Some(cast.release);
        volley.slot => Some(resonance_battle::SpellSlot::Primary);
        volley.completed => Some(cast.free - cast.release);
        !battle.is_diagnostic();
    );
    Ok(())
}
