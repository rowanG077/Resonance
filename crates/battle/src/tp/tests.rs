use super::*;
use crate::conditions::{
    Condition::{TpHalf, TpThird},
    ConditionSet, Conditions,
};
use crate::tests::{
    action_request, actor, count_cues, prepared, rejected,
    scenario::Step::{Interrupt, Start, Tick, Wait},
};
use crate::{
    ActionKey, ActorId, Battle, Cue, Rejection,
    Side::{Enemy, Party},
    TechniqueId,
};
use anyhow::Result;
use resonance_content::observe;

const USER: ActorId = ActorId(0);
const ARTE: ActionKey = ActionKey(0);
const HALF: ConditionSet = ConditionSet::of(&[TpHalf]);
const THIRD: ConditionSet = ConditionSet::of(&[TpThird]);
const BOTH: ConditionSet = HALF.union(THIRD);

fn battle(boost: bool, side: Side, tp: u16) -> Battle {
    let mut owner = actor(side);
    owner.tp = tp;
    owner.equipment.damage.physical_arte_boost = boost;
    let mut setup = prepared([owner], 8);
    setup.action_mut(0).tp_cost = 28;
    setup.finish().unwrap()
}

#[test]
fn modified_cost_admission_rejects_insufficient_tp_without_payment() -> Result<()> {
    for (side, boost, tp, cost) in [
        (Party, true, 34, 35),
        (Party, true, 35, 35),
        (Party, false, 28, 28),
        (Enemy, false, 28, 28),
        (Enemy, true, 28, 28),
    ] {
        let mut b = battle(boost, side, tp);
        let admitted = tp >= cost;
        assert_eq!(b.technique_tp_cost(USER, ARTE), Some(cost.into()));
        let frame = b.play(Start(0, 0, 0))?;
        observe!(format_args!("{side:?}, boost {boost}, TP {tp}");
            frame.actions.len() => usize::from(admitted);
            b.actors[USER].tp => if admitted { tp - cost } else { tp };
        );
        if !admitted {
            assert!(frame.cues.contains(&rejected(0, Rejection::InsufficientTp)));
        } else if cost == 35 {
            b.play(Wait(3))?;
            assert_eq!(b.actors[USER].tp, 0);
        }
        assert_eq!(b.prepared.actions.entries[0].tp_cost, 28);
    }
    let mut battle = battle(false, Party, 40);
    battle.actors[0].equipment.free_arte_chance = 100;
    let mut expected_random = battle.random;
    battle.play(Start(0, 0, 0))?;
    expected_random.next_u16();
    assert_eq!(battle.random, expected_random);
    assert_eq!(battle.actors[0].tp, 12);
    assert!(battle.free_arte_pending(USER));
    // A benefit survives unequipping; previews draw nothing and agree with payment.
    battle.actors[0].equipment.free_arte_chance = 0;
    for _ in 0..3 {
        assert_eq!(battle.technique_tp_cost(USER, ARTE), Some(0));
    }
    assert_eq!(battle.random, expected_random);
    let id = battle.snapshot().actions[0].0;
    battle.interrupt_actor(USER, &mut vec![]);
    battle.enter_idle(USER);
    expected_random.next_u16(); // The existing idle transition resets automatic guard chance.
    assert_eq!(battle.random, expected_random);
    // Re-equipping before the free arte cannot earn another roll.
    battle.actors[0].equipment.free_arte_chance = 100;
    battle.play(Start(0, 0, 0))?;
    assert_eq!(battle.actors[0].tp, 12);
    assert!(!battle.free_arte_pending(USER));
    assert_eq!(battle.random, expected_random);
    assert_ne!(battle.snapshot().actions[0].0, id);
    Ok(())
}

#[test]
fn martial_use_counts_on_admission_and_tp_is_spent_on_the_first_attack_update() -> Result<()> {
    let mut setup = prepared([Party], 8);
    setup.actors[USER].hit_stop = 3;
    setup.action_mut(0).tp_cost = 7;
    let sound = crate::AttackEvent::sound(Some(crate::Sound::Stream(1)));
    setup.attack_mut(0).events = vec![(0, sound)];
    setup.resources.technique_mut(0, ARTE).catalogue = TechniqueId(7);
    let mut battle = setup.trained(USER, &[7], &[(7, 49)])?.finish()?;
    let request = action_request(0, ARTE, 0);
    let payment = |b: &Battle| (b.actors[USER].tp, b.technique_uses(USER, TechniqueId(7)));
    let mut cues = vec![];
    battle.actors[USER].time_stop = 1;
    battle.start(request, &mut cues)?;
    observe!(cues.contains(&rejected(0, Rejection::Busy)), payment(&battle) => (40, Some(49)));
    battle.actors[USER].time_stop = 0;
    battle.start(request, &mut vec![])?;
    observe!(payment(&battle) => (40, Some(50)), battle.actors[USER].proficiency => 1);
    let id = *battle.sequences().next().unwrap().0;
    let mut interrupted = battle.clone();
    interrupted.play(Interrupt(id))?;
    observe!(interrupted.sequence(&id).is_none(), payment(&interrupted) => (40, Some(50)));

    let action = |b: &Battle, f: &crate::BattleFrame| {
        let sounds = count_cues!(f.cues, Cue::Sound { .. });
        (b.action_age(id), b.actors[USER].tp, sounds)
    };
    battle.trace(std::iter::repeat_n((Tick, (Some(0), 40, 0)), 3), action)?;
    let mut depleted = battle.clone();
    depleted.actors[USER].tp = 1;
    depleted.trace([(Tick, (Some(1), 0, 1))], action)?;
    battle.trace([(Tick, (Some(1), 33, 1))], action)?;
    battle.play(Interrupt(id))?;
    battle.trace(std::iter::repeat_n((Tick, 0), 3), |_, frame| {
        count_cues!(frame.cues, Cue::Sound { .. })
    })?;
    observe!(payment(&battle) => (33, Some(50)), battle.sequences().next().is_none());
    Ok(())
}

#[test]
fn technical_and_rings_reduce_cost_without_signed_narrowing() {
    for (raw, technical, boost, overlay, quote, spell) in [
        (9, false, true, ConditionSet::EMPTY, 11, 9),
        (8, true, false, HALF, 3, 4),
        (13, true, false, THIRD, 8, 7),
        (1, true, false, HALF, 0, 0),
        (0, true, false, HALF, 0, 0),
        (28, true, true, BOTH, 15, 13),
        (13, false, false, BOTH, 6, 6),
    ] {
        let mut owner = actor(Party);
        owner.equipment.tp_cost_reduction = technical;
        owner.equipment.damage.physical_arte_boost = boost;
        owner.conditions = Conditions::equipped(overlay);
        observe!(catalogue_quote(&owner, raw) => quote, spell_quote(&owner, raw, false) => spell);
        owner.side = Enemy;
        assert_eq!(catalogue_quote(&owner, raw), u32::from(raw));
        assert_eq!(spell_quote(&owner, raw, false), u32::from(raw));
    }
    let mut owner = actor(Party);
    owner.equipment.damage.physical_arte_boost = true;
    assert_eq!(catalogue_quote(&owner, u16::MAX), 81_918);
    assert!(catalogue_quote(&owner, u16::MAX) > u32::from(u16::MAX));
    owner.equipment.damage.physical_arte_boost = false;
    owner.equipment.tp_cost_reduction = true;
    for raw in [0, 1, 32767, 32768, u16::MAX] {
        assert!(catalogue_quote(&owner, raw) <= u32::from(raw));
        assert!(spell_quote(&owner, raw, false) <= u32::from(raw));
    }
    assert_eq!(spell_quote(&owner, 0, false), 0);
}

crate::tests::scenario::commands! {
    special_guard_uses_its_modified_max_tp_cost_or_catalogue_fallback(
        owner = actor(Party);
        (maximum, rings, technical, boost, expected) in [
            (5, ConditionSet::EMPTY, false, false, 2),
            (10, HALF, false, false, 1),
            (130, HALF, true, false, 6),
            (130, HALF, true, true, 7),
        ]
    ) {
        {
            owner.equipment.max_tp = maximum;
            owner.conditions = Conditions::equipped(rings);
            owner.equipment.tp_cost_reduction = technical;
            owner.equipment.damage.physical_arte_boost = boost;
        } => [special_guard_debit(owner, 2) => expected];
    }

    native_payment_uses_current_modifiers_at_admission(b = battle(true, Party, 35)) {
        {
            b.actors[0].equipment.tp_cost_reduction = true;
            b.actors[0].conditions = Conditions::equipped(HALF);
            let random = b.random.state();
            for _ in 0..2 {
                assert_eq!(b.technique_tp_cost(USER, ARTE), Some(15));
            }
        } => [b.random.state() => random, b.actors[0].tp => 35];
        Start(0, 0, 0) => [b.actors[0].tp => 20];
        {
            b.actors[0].equipment.tp_cost_reduction = false;
            b.actors[0].conditions = Default::default();
        } => [b.technique_tp_cost(USER, ARTE) => Some(35)];
        Tick => [b.actors[0].tp => 20];
    }
}
