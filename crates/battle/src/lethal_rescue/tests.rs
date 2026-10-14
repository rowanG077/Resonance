use super::*;
use crate::tests::{actor, assert_cue, equip, prepare_actors};
use crate::{
    Activity, Actor, ActorAvailability, PreparedBattle, ProtectionMode,
    conditions::{ConditionLabel, Conditions, Layers},
};
use RescueEquipment::{Chance, Consumable, Consumed};
use RescueKind::{AngelTear, Doll, Resurrect, Ring};
use Side::{Enemy, Party};

const VICTIM: ActorId = ActorId(1);

fn armed_victim() -> Actor {
    let mut victim = actor(Party);
    victim.equipment.recovery.lethal.angel_tear = true;
    victim
}

pub(crate) fn battle(victim: Actor, seed: u64) -> Battle {
    prepared(victim, seed).finish().unwrap()
}

pub(crate) fn prepared(mut victim: Actor, seed: u64) -> PreparedBattle {
    victim.body.collider = Some(crate::Collider::sphere(2.));
    let owner = actor(if victim.side == Party { Enemy } else { Party });
    prepare_actors(vec![owner, victim], seed)
}

#[test]
fn rescue_priority_respects_traits_side_and_luck() {
    let all = LethalRescueTraits {
        resurrect: true,
        angel_tear: true,
        equipment: [Some(Chance), Some(Consumable(5)), Some(Consumable(3))],
    };

    for (armed, expected) in [(true, AngelTear), (false, RescueKind::Revive)] {
        let no_roll = || panic!("guaranteed rescue must not roll");
        let revive = Condition::Revive.into();
        let rescue = select(armed, revive, Party, all, 255, no_roll);
        assert_eq!(rescue, Some(expected), "armed={armed}");
    }
    let choose =
        |side, traits, luck, roll| select(false, ConditionSet::EMPTY, side, traits, luck, || roll);
    assert_eq!(choose(Party, all, 255, 99), Some(Doll(1)));
    let no_resurrect = LethalRescueTraits {
        resurrect: false,
        ..all
    };
    let dolls = LethalRescueTraits {
        equipment: [Some(Consumable(5)), Some(Consumable(3)), None],
        ..Default::default()
    };
    for (side, traits, expected) in [
        (Party, all, Some(Resurrect)),
        (Party, no_resurrect, Some(Ring)),
        (Enemy, all, Some(Resurrect)),
        (Enemy, no_resurrect, None),
        (Party, dolls, Some(Doll(0))),
    ] {
        assert_eq!(choose(side, traits, 0, 0), expected, "{side:?} {traits:?}");
    }
    let skill = LethalRescueTraits {
        resurrect: true,
        ..Default::default()
    };
    for (luck, success) in [(0, false), (15, false), (16, true), (255, true)] {
        let rescue = choose(Party, skill, luck, 2);
        assert_eq!(rescue.is_some(), success, "luck={luck}");
    }
}

#[test]
fn rescue_preserves_reaction_gauge_conditions_and_consumes_its_charge() -> Result<()> {
    let mut victim = armed_victim();
    victim.equipment.recovery.boost = true;
    victim.equipment.recovery.lucky = true;
    victim.overlimit = crate::OverLimit::new(543)?;
    victim.conditions = Conditions::from_base(Condition::Weak.into());
    let mut battle = battle(victim, 19);

    battle.actors[1].hp = 0;
    battle.enter_knockdown(VICTIM, &mut vec![]);
    battle.actors[1].reaction.protection.remaining = 240;
    let random = battle.random_state();
    let mut cues = vec![];
    assert!(battle.try_lethal_rescue(VICTIM, ConditionSet::from(Condition::Weak), &mut cues)?);
    let actor = &battle.actors[1];
    assert_eq!((actor.hp, actor.overlimit.charge()), (30, 543));
    assert_eq!(battle.activity(VICTIM), Activity::KnockedDown);
    assert_eq!(actor.availability, ActorAvailability::Active);
    assert_eq!(actor.conditions.base(), ConditionSet::from(Condition::Weak));
    assert_eq!(actor.reaction.protection.remaining, 240);
    assert_eq!(actor.reaction.protection.mode, ProtectionMode::Escape);
    assert_eq!(battle.timed_hold_remaining(), Some(45));
    assert_eq!(battle.random_state(), random);
    assert!(!battle.angel_tear_armed(VICTIM)?);

    assert!(cues.contains(&Cue::Rescued {
        actor: VICTIM,
        kind: AngelTear
    }));
    assert_cue!(cues, Cue::Recovered { nominal: 30, .. });
    assert_cue!(
        cues,
        Cue::ConditionLabel {
            kind: ConditionLabel::ExSkillEffect,
            ..
        }
    );
    Ok(())
}

#[test]
fn latch_retains_across_equipment_edits_and_doll_consumes_only_first_slot() -> Result<()> {
    let mut battle = battle(armed_victim(), 0);

    let mut replacement = actor(Party);
    replacement.equipment.recovery.lethal.equipment =
        [Some(Consumable(5)), Some(Consumable(3)), Some(Chance)];
    equip(&mut battle, VICTIM, replacement.clone())?;
    assert!(battle.angel_tear_armed(VICTIM)?);
    battle.actors[1].hp = 0;
    assert!(battle.try_lethal_rescue(VICTIM, ConditionSet::EMPTY, &mut vec![])?);
    equip(&mut battle, VICTIM, replacement.clone())?;
    assert!(!battle.angel_tear_armed(VICTIM)?);
    battle.actors[1].hp = 0;
    battle.random = crate::state::Random::new(0);
    let mut cues = vec![];
    assert!(battle.try_lethal_rescue(VICTIM, ConditionSet::EMPTY, &mut cues)?);
    assert_eq!(
        battle.actors[1].equipment.recovery.lethal.equipment,
        [Some(Consumed(5)), Some(Consumable(3)), Some(Chance)]
    );
    assert_eq!(battle.actors[1].hp, 50);
    assert_cue!(cues, Cue::Rescued { kind: Doll(0), .. });
    replacement.equipment.recovery.lethal.angel_tear = true;
    equip(&mut battle, VICTIM, replacement)?;
    assert!(!battle.angel_tear_armed(VICTIM)?);
    Ok(())
}

#[test]
fn revive_consumes_the_admitted_condition_without_consuming_equipment_layers() -> Result<()> {
    let mut victim = actor(Enemy);
    let flag = Condition::Revive.into();
    victim.conditions = Conditions::new(Layers {
        base: flag,
        intrinsic: flag,
        equipment_overlay: flag,
        ..Default::default()
    });
    let mut battle = battle(victim, 17);
    battle.actors[1].hp = 0;
    assert!(battle.try_lethal_rescue(VICTIM, flag, &mut vec![])?);
    let layers = battle.actors[1].conditions.layers();
    assert_eq!(
        (layers.base, layers.intrinsic, layers.equipment_overlay),
        (ConditionSet::EMPTY, ConditionSet::EMPTY, flag)
    );
    assert_eq!(battle.timed_hold_remaining(), Some(45));
    // Cached entry condition, independently of the post-hit live layer.
    battle.actors[1].conditions = Default::default();
    battle.actors[1].hp = 0;
    assert!(battle.try_lethal_rescue(VICTIM, flag, &mut vec![])?);
    Ok(())
}

#[test]
fn rescue_hold_preserves_actor_common_timers() -> Result<()> {
    let mut battle = battle(armed_victim(), 19);

    battle.actors[1].hp = 0;
    battle.try_lethal_rescue(VICTIM, ConditionSet::EMPTY, &mut vec![])?;
    battle.request_timed_hold(3, None);
    for remaining in (40..45).rev() {
        battle.idle()?;

        assert_eq!(battle.actors[1].reaction.protection.remaining, 90);
        assert_eq!(battle.timed_hold_remaining(), Some(remaining));
        assert_eq!(battle.timed_hold.and_then(|hold| hold.actor), Some(VICTIM));
    }
    // A zero-duration request cannot replace or prolong the live hold.
    battle.request_timed_hold(0, None);
    assert_eq!(battle.timed_hold_remaining(), Some(40));
    for _ in 0..40 {
        battle.advance_timed_hold();
    }
    assert_eq!(battle.timed_hold_remaining(), None);
    assert_eq!(battle.timed_hold.and_then(|hold| hold.actor), None);
    assert!(!battle.is_paused());
    Ok(())
}
