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
    prepare_actors([owner, victim], seed)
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

#[track_caller]
fn rescue(b: &mut Battle, cached: ConditionSet) -> Result<Vec<Cue>> {
    let mut cues = vec![];
    assert!(b.try_lethal_rescue(VICTIM, cached, &mut cues)?);
    Ok(cues)
}

resonance_content::scenarios! {
    rescue_preserves_reaction_gauge_conditions_and_consumes_its_charge(
        @owned mut victim = armed_victim()
    ) {
        {
            let weak = ConditionSet::from(Condition::Weak);
            victim.equipment.recovery.boost = true;
            victim.equipment.recovery.lucky = true;
            victim.overlimit = crate::OverLimit::new(543)?;
            victim.conditions = Conditions::from_base(weak);
            let mut b = battle(victim, 19);
            b.actors[VICTIM].hp = 0;
            b.enter_knockdown(VICTIM, &mut vec![]);
            b.actors[VICTIM].reaction.protection.remaining = 240;
            let random = b.random_state();
            let cues = rescue(&mut b, weak)?;
            let actor = &b.actors[VICTIM];
            assert_cue!(cues, Cue::Recovered { nominal: 30, .. });
            assert_cue!(cues, Cue::ConditionLabel { kind: ConditionLabel::ExSkillEffect, .. });
        } => [
            actor.hp => 30, actor.overlimit.charge() => 543, b.activity(VICTIM) => Activity::KnockedDown,
            actor.availability => ActorAvailability::Active, actor.conditions.base() => weak,
            actor.reaction.protection.remaining => 240,
            actor.reaction.protection.mode => ProtectionMode::Escape,
            b.timed_hold_remaining() => Some(45), b.random_state() => random,
            !b.angel_tear_armed(VICTIM)?, cues.contains(&Cue::Rescued { actor: VICTIM, kind: AngelTear }),
        ];
    }
    latch_retains_across_equipment_edits_and_doll_consumes_only_first_slot(
        b = battle(armed_victim(), 0)
    ) {
        {
            let mut replacement = actor(Party);
            replacement.equipment.recovery.lethal.equipment =
                [Some(Consumable(5)), Some(Consumable(3)), Some(Chance)];
            equip(b, VICTIM, replacement.clone())?;
        } => [b.angel_tear_armed(VICTIM)?];
        {
            b.actors[VICTIM].hp = 0;
            rescue(b, ConditionSet::EMPTY)?;
            equip(b, VICTIM, replacement.clone())?;
        } => [!b.angel_tear_armed(VICTIM)?];
        {
            b.actors[VICTIM].hp = 0;
            b.random = crate::state::Random::new(0);
            let cues = rescue(b, ConditionSet::EMPTY)?;
            assert_cue!(cues, Cue::Rescued { kind: Doll(0), .. });
        } => [b.actors[VICTIM].hp => 50, b.actors[VICTIM].equipment.recovery.lethal.equipment
              => [Some(Consumed(5)), Some(Consumable(3)), Some(Chance)]];
        {
            replacement.equipment.recovery.lethal.angel_tear = true;
            equip(b, VICTIM, replacement)?;
        } => [!b.angel_tear_armed(VICTIM)?];
    }
    revive_consumes_the_admitted_condition_without_consuming_equipment_layers(
        @owned mut victim = actor(Enemy)
    ) {
        {
            let flag = Condition::Revive.into();
            victim.conditions = Conditions::new(Layers {
                base: flag, intrinsic: flag, equipment_overlay: flag, ..Default::default()
            });
            let mut b = battle(victim, 17);
            b.actors[VICTIM].hp = 0;
            rescue(&mut b, flag)?;
            let layers = b.actors[VICTIM].conditions.layers();
        } => [layers.base.is_empty(), layers.intrinsic.is_empty(),
              layers.equipment_overlay => flag, b.timed_hold_remaining() => Some(45)];
        {
            // Cached entry condition, independently of the post-hit live layer.
            b.actors[VICTIM].conditions = Default::default();
            b.actors[VICTIM].hp = 0;
        } => [b.try_lethal_rescue(VICTIM, flag, &mut vec![])?];
    }
    rescue_hold_preserves_actor_common_timers(b = battle(armed_victim(), 19)) {
        {
            b.actors[VICTIM].hp = 0;
            rescue(b, ConditionSet::EMPTY)?;
            b.request_timed_hold(3, None);
            let held_actor = |b: &Battle| b.timed_hold.and_then(|hold| hold.actor);
            let visits = (40..45).rev().map(|n| (crate::tests::scenario::Step::Tick,
                                                 (90, Some(n), Some(VICTIM))));
            b.trace(visits, |b, _| {
                (b.actors[VICTIM].reaction.protection.remaining, b.timed_hold_remaining(), held_actor(b))
            })?;
            // A zero-duration request cannot replace or prolong the live hold.
            b.request_timed_hold(0, None);
        } => [b.timed_hold_remaining() => Some(40)];
        { for _ in 0..40 { b.advance_timed_hold(); } }
            => [b.timed_hold_remaining() => None, held_actor(b) => None, !b.is_paused()];
    }
}
