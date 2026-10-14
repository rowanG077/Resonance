use super::*;

use crate::damage::cases::ContactCase::{self, *};
use Side::{Enemy, Party};

fn fixture(
    side: Side,
    scenario: ContactCase,
    unlocked: bool,
    targets: usize,
) -> Result<(Battle, Contact)> {
    let mut owner = actor(side);
    owner.control = Control::Auto;
    let mut target = actor_with_collider(opposite(side), 2.);
    target.hp = 1000;
    target.equipment.max_hp = 2000;
    target.facing_direction = [-1., 0., 0.];
    target.heading = 180.;
    let mut hit = rule(54);
    scenario.apply(&mut target, &mut hit);
    if target.guard.active {
        target.guard.break_pressure = 31;
    }
    let mut actors = vec![owner];
    actors.extend(std::iter::repeat_n(target, targets));
    let battle = prepare_actors(actors, 1)
        .with_unison_gauge(0, unlocked, false)?
        .finish()?;
    Ok((battle, contact_fixture(hit)))
}

fn ready(cues: &[Cue]) -> usize {
    cues.iter()
        .filter(|cue| matches!(cue, Cue::UnisonReady))
        .count()
}

#[test]
fn only_unblocked_party_damage_gains_unison_when_unlocked() -> Result<()> {
    for (side, unlocked, scenario, expected) in [
        (Enemy, true, Open, 0),
        (Party, false, Open, 0),
        (Party, true, Open, 16),
        (Party, true, Guard(GuardKind::Normal), 0),
        (Party, true, BreakGuard, 16),
        (Party, true, HitArmor, 16),
        (Party, true, Avoid, 0),
        (Party, true, Absorb, 0),
        (Party, true, Immune, 0),
        (Party, true, Active(1000), 16),
        (Party, true, Lethal, 16),
    ] {
        let (mut battle, marker) = fixture(side, scenario, unlocked, 1)?;
        resolve_contact(&mut battle, marker)?;
        assert_eq!(
            battle.unison_gauge(),
            expected,
            "{side:?}/{scenario:?}/{unlocked}"
        );
    }
    Ok(())
}

#[test]
fn unison_contacts_emit_ready_only_when_crossing_the_threshold() -> Result<()> {
    let (battle, marker) = fixture(Party, Lethal, true, 1)?;
    battle.check_contacts(
        marker,
        [(3183, (3199, 0)), (3184, (3200, 1)), (3200, (3200, 0))],
        |b, _, initial| b.unison_gauge = initial,
        |b, cues| (b.unison_gauge(), ready(cues)),
    )
}

#[test]
fn unison_gain_counts_each_victim_and_ignores_missed_contacts() -> Result<()> {
    let (mut battle, marker) = fixture(Party, Open, true, 2)?;
    battle.unison_gauge = 3170;
    let mut cues = Vec::new();
    // Separate markers can hit both victims during the same update.
    let mut simultaneous = Contacts::default();
    for _ in 0..2 {
        simultaneous.push(marker.clone())?;
    }
    simultaneous.resolve(&mut battle, &mut cues, &[])?;
    assert_eq!(
        cues.iter().filter(|c| matches!(c, Cue::Hit { .. })).count(),
        2
    );
    for cue in &cues {
        if let Cue::Hit {
            owner,
            position,
            element,
            defender_voice,
            ..
        } = cue
        {
            assert_eq!(*owner, ActorId(0));
            assert!(position.iter().all(|value| value.is_finite()));
            assert_eq!(*element, None);
            assert_ne!(*defender_voice, Some(crate::DefenderVoice::InterruptedCast));
        }
    }
    assert_eq!(battle.unison_gauge(), 3200);
    assert_eq!(ready(&cues), 1);
    let (mut missed, mut marker) = fixture(Party, Open, true, 1)?;
    marker.origin = Origin::World([1000.; 3]);
    resolve_contact(&mut missed, marker)?;
    assert_eq!(missed.unison_gauge(), 0);
    Ok(())
}
