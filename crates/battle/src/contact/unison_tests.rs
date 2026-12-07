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
    let mut target = contact_target(opposite(side), 1000, 2.);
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

scenarios! {
    only_unblocked_party_damage_gains_unison_when_unlocked(
        @owned (mut battle, marker) = fixture(side, scenario, unlocked, 1)?;
        (side, unlocked, scenario, expected) in [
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
        ]
    ) {
        { resolve_contact(&mut battle, marker)?; } => [battle.unison_gauge() => expected];
    }
    unison_contacts_emit_ready_only_when_crossing_the_threshold(
        @owned (mut battle, marker) = fixture(Party, Lethal, true, 1)?;
        (initial, expected, ready) in [(3183, 3199, 0), (3184, 3200, 1), (3200, 3200, 0)]
    ) {
        {
            battle.unison_gauge = initial;
            let cues = resolve_contact(&mut battle, marker)?;
        } => [battle.unison_gauge() => expected, count_cues!(cues, Cue::UnisonReady) => ready];
    }
}

#[test]
fn unison_gain_counts_each_victim_and_ignores_missed_contacts() -> Result<()> {
    let (mut battle, marker) = fixture(Party, Open, true, 2)?;
    battle.unison_gauge = 3170;
    // Separate markers can hit both victims during the same update.
    let mut simultaneous = Contacts::default();
    for _ in 0..2 {
        simultaneous.push(marker)?;
    }
    let cues = simultaneous.resolve_test(&mut battle)?;
    assert_eq!(count_cues!(cues, Cue::Hit { .. }), 2);
    let hits = cue_values!(
        cues, Cue::Hit { owner, position, element, defender_voice, .. }
            => (*owner, *position, *element, *defender_voice)
    );
    for (owner, position, element, voice) in hits {
        assert_eq!(owner, OWNER);
        assert!(position.iter().all(|value| value.is_finite()));
        assert_eq!(element, None);
        assert_ne!(voice, Some(crate::DefenderVoice::InterruptedCast));
    }
    assert_eq!(battle.unison_gauge(), 3200);
    assert_eq!(count_cues!(cues, Cue::UnisonReady), 1);
    let (mut missed, mut marker) = fixture(Party, Open, true, 1)?;
    marker.origin = Origin::World([1000.; 3]);
    resolve_contact(&mut missed, marker)?;
    assert_eq!(missed.unison_gauge(), 0);
    Ok(())
}
