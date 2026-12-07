use super::*;
use crate::tests::scenario::Step::Pause;
use crate::{
    Actor, ActorAvailability, BattleClock, PreparedBattle,
    tests::{actor, actor_with_collider, assert_cue, scenario::Step::Tick},
};

impl Battle {
    pub(crate) fn overlimit_charges(&self) -> Vec<u16> {
        self.actors.iter().map(|a| a.overlimit.charge()).collect()
    }
}

fn candidate(actors: Vec<Actor>) -> PreparedBattle {
    let mut prepared = crate::tests::prepare_actors(actors, 77);
    for setup in &mut prepared.resources.actor_setup {
        setup.overlimit_gain = 15;
    }
    prepared.with_overlimit_boost(false)
}

pub(crate) fn battle(gauges: &[u16]) -> Battle {
    let actors = gauges
        .iter()
        .enumerate()
        .map(|(i, &gauge)| {
            let mut actor = actor(if i + 1 == gauges.len() {
                Side::Enemy
            } else {
                Side::Party
            });
            actor.overlimit = OverLimit::new(gauge).unwrap();
            actor.position[0] = i as f32 * 100.;
            actor
        })
        .collect();
    candidate(actors).finish().unwrap()
}

#[test]
fn gain_applies_the_boost_and_keeps_the_gauge_within_bounds() {
    for (gauge, gain, delta, boosted, expected) in [
        (0, 15, 1, false, 15),
        (0, 15, 1, true, 22),
        (0, 15, 10, true, 225),
        (995, 11, 1, false, 1000),
        (2, 15, -1, false, 0),
        (0, 15, -1, true, 0),
        (0, 255, 127, true, 1000),
    ] {
        let mut candidate = candidate(vec![actor(Side::Party)]);
        candidate.resources.actor_setup[0].overlimit_gain = gain;
        candidate.resources.overlimit_boosted_gain = boosted;
        let mut battle = candidate.finish().unwrap();
        battle.actors[0].overlimit = OverLimit::new(gauge).unwrap();
        battle.gain_overlimit(ActorId(0), delta);
        assert_eq!(
            battle.actors[0].overlimit.charge(),
            expected,
            "{gauge} {gain} {delta} {boosted}"
        );
        battle.actors[0].overlimit = OverLimit::active(750).unwrap();
        battle.gain_overlimit(ActorId(0), delta);
        assert_eq!(battle.actors[0].overlimit.remaining(), 750);
        assert_eq!(battle.actors[0].overlimit.charge(), 0);
    }
}

#[test]
fn activation_finishes_the_update_then_holds_every_actor_until_expiry() -> Result<()> {
    let mut battle = battle(&[1000, 1000, 1000]);
    battle.actors[0].hit_stop = 7;
    battle.items.cooldown = 60;
    let entered = battle.idle()?;
    assert_eq!(entered.clock, BattleClock::Running);
    assert_eq!(entered.actors[0].hit_stop, 6);
    assert_eq!(entered.actors[0].overlimit.remaining(), 1000);
    assert!(!entered.actors[1].overlimit.is_active()); // One active member per side.
    assert!(entered.actors[2].overlimit.is_active()); // Both sides finish the update.
    let duration = battle.timed_hold_remaining().expect("entered hold");
    let menu = battle.play(Pause)?;
    assert_eq!(menu.clock, BattleClock::Held);
    assert_eq!(battle.timed_hold_remaining(), Some(duration));
    for _ in 0..duration {
        let frame = battle.idle()?;
        assert_eq!(frame.clock, BattleClock::TimedHold);
        assert_eq!(frame.actors, entered.actors);
        assert_eq!(frame.item_cooldown, entered.item_cooldown);
    }
    assert!(battle.timed_hold_remaining().is_none());
    let resumed = battle.idle()?;
    assert_eq!(resumed.clock, BattleClock::Running);
    assert_eq!(resumed.actors[0].overlimit.remaining(), 998);
    assert_eq!(resumed.actors[2].overlimit.remaining(), 998);
    assert!(!resumed.actors[1].overlimit.is_active());
    Ok(())
}

#[test]
fn extended_duration_expires_before_another_ally_can_enter_overlimit() -> Result<()> {
    let mut candidate = candidate(vec![actor(Side::Party); 2]);
    candidate.actors[0].overlimit = OverLimit::new(1000)?;
    candidate.actors[1].overlimit = OverLimit::new(1000)?;
    candidate.resources.actor_setup[0].extended_overlimit = true;
    let mut battle = candidate.finish()?;
    battle.advance_actor_common(0, &mut vec![])?;
    assert_eq!(battle.actors[0].overlimit.remaining(), 1250);
    while battle.timed_hold.is_some() {
        battle.advance_timed_hold();
    }
    battle.actors[0].overlimit = OverLimit::active(2)?;
    let mut cues = vec![];
    battle.advance_actor_common(0, &mut cues)?;
    assert_eq!(battle.actors[0].overlimit, OverLimit::default());
    assert!(!battle.actors[0].overlimit.is_active());
    assert!(cues.contains(&Cue::OverLimitExpired { actor: ActorId(0) }));

    battle.advance_actor_common(1, &mut cues)?;
    assert!(battle.actors[1].overlimit.is_active());
    assert_cue!(
        cues,
        Cue::OverLimitEntered {
            actor: ActorId(1),
            ..
        }
    );
    Ok(())
}

#[test]
fn results_keep_partial_charge_and_discard_full_charge_and_active_duration() -> Result<()> {
    let mut battle = battle(&[999, 1000, 0, 0, 750]);
    battle.actors[2].overlimit = OverLimit::active(1250)?;
    battle.actors[3].overlimit = OverLimit::active(17)?;
    battle.actors[2].availability = ActorAvailability::Petrified;
    assert!(battle.normalize_result_overlimit().is_err());
    battle.terminal.result = Some(crate::BattleResult::Victory);
    battle.retire_combat()?;
    battle.normalize_result_overlimit()?;
    assert_eq!(battle.overlimit_charges(), [999, 0, 0, 0, 750]);
    for actor in &battle.actors {
        assert!(!actor.overlimit.is_active());
    }
    assert_eq!(battle.actors[2].availability, ActorAvailability::Petrified);
    Ok(())
}

#[test]
fn equipment_refresh_preserves_active_duration_and_contact_exhausts_it() -> Result<()> {
    let mut battle = battle(&[0, 0]);
    battle.actors[0].overlimit = OverLimit::active(5)?;
    let mut replacement = battle.actors[0].clone();
    replacement.equipment.max_hp += 1;
    crate::tests::equip(&mut battle, ActorId(0), replacement)?;
    assert_eq!(battle.actors[0].overlimit.remaining(), 5);
    battle.contact_overlimit(ActorId(0), true);
    assert_eq!(battle.actors[0].overlimit, OverLimit::default());
    Ok(())
}

#[test]
fn admitted_actor_group_pushes_real_bodies_after_entry_but_held_visits_keep_prior_placement()
-> Result<()> {
    let mut actors = [Side::Party, Side::Enemy].map(|side| actor_with_collider(side, 30.));
    actors[0].overlimit = OverLimit::new(1000)?;
    actors[0].movement.forward = 2.;
    actors[0].movement.direction = [1., 0., 0.];
    actors[1].position = [40., 0., 0.];
    let mut battle = candidate(actors.into()).finish()?;
    let admission = battle.idle()?;
    assert!(admission.actors[0].overlimit.is_active());
    assert!(
        admission.actors[0].position[0] < -1.,
        "body postpass did not push: {:?}",
        admission.actors[0].position
    );

    // The held updates keep the last published placement.
    let positions =
        |frame: &crate::BattleFrame| frame.actors.iter().map(|a| a.position).collect::<Vec<_>>();
    battle.trace(
        std::iter::repeat_n((Tick, positions(&admission)), 2),
        |_, frame| positions(frame),
    )?;
    Ok(())
}
