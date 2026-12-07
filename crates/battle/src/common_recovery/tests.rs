use super::*;
use crate::tests::scenario::Step::Pause;
use crate::{
    Actor, ActorAvailability, RecoveryKind, Side,
    conditions::{Condition, Conditions},
    tests::{actor, prepare_actors},
};
use anyhow::Result;

impl Cue {
    pub(crate) fn recovered(
        actor: ActorId,
        kind: RecoveryKind,
        amount: (i32, i32),
        floating: bool,
    ) -> Self {
        let (nominal, applied) = amount;
        Self::Recovered {
            actor,
            kind,
            nominal,
            applied,
            floating,
        }
    }
}

impl Actor {
    pub(crate) fn vitals(&self) -> (i32, u16) {
        (self.hp, self.tp)
    }

    pub(crate) fn set_test_vitals(&mut self, hp: (i32, i32), tp: (u16, u16)) {
        (self.hp, self.equipment.max_hp) = hp;
        (self.tp, self.equipment.max_tp) = tp;
    }
}

fn battle() -> Battle {
    prepare_actors([Side::Party, Side::Enemy], 17)
        .finish()
        .unwrap()
}

resonance_content::scenarios! {
    setup { let mut battle = battle(); }
    flat_recovery_has_an_independent_budget_and_stops_at_full_hp {
        let owner = &mut battle.actors[0];
        owner.equipment.max_hp = 1000;
        owner.hp = 99;
        owner.equipment.recovery.common.low_hp = true;
        owner.equipment.recovery.common.last_hit = true;
        battle.runtime[0].recovery.last_hit_recovery = 2;
        let random = battle.random.state();
        for expected in [100, 101] {
            battle.advance_actor_common(0, &mut vec![])?;
            assert_eq!(battle.actors[0].hp, expected);
        }
        assert_eq!(battle.runtime[0].recovery.last_hit_recovery, 1);
        battle.actors[0].hp = 1000;
        for _ in 0..4 {
            battle.advance_actor_common(0, &mut vec![])?;
        }
        assert_eq!(battle.actors[0].hp, 1000);
        assert_eq!(battle.runtime[0].recovery.last_hit_recovery, 0);
        assert_eq!(battle.random.state(), random);
    }

    self_cure_removes_ailments_at_its_interval_and_restarts_the_clock {
        battle.actors[0].equipment.recovery.common.self_cure = true;
        battle.actors[0].conditions = Conditions::from_base(Condition::Paralysis.into());
        for _ in 1..SELF_CURE_INTERVAL {
            battle.advance_actor_common(0, &mut vec![])?;
        }
        let active = battle.actors[0].conditions.base();
        assert!(active.contains(Condition::Paralysis));
        let mut cues = vec![];
        battle.advance_actor_common(0, &mut cues)?;
        assert!(battle.actors[0].conditions.base().is_empty());
        assert!(cues.contains(&Cue::SelfCured { actor: ActorId(0) }));
        assert_eq!(battle.runtime[0].recovery.self_cure_updates, 0);
        battle.advance_actor_common(0, &mut vec![])?;
        assert_eq!(battle.runtime[0].recovery.self_cure_updates, 1);
    }
}

#[test]
fn idle_recovery_requires_consecutive_idle_updates_and_stacks_equipped_traits() -> Result<()> {
    let mut battle = battle();
    let owner = &mut battle.actors[0];
    owner.set_test_vitals((950, 1000), (190, 200));
    owner.equipment.recovery.common = CommonRecoveryTraits {
        idle_hp_tp: true,
        idle_hp: true,
        idle_tp: true,
        ..Default::default()
    };
    use ActorAvailability::{Active, Dead};
    let mut cues = vec![];
    battle.check_steps(
        [
            ((119, Active, false), ((950, 190), 119)),
            ((1, Active, true), ((950, 190), 0)),
            ((120, Active, false), ((970, 194), 0)),
            ((1, Dead, false), ((970, 194), 0)),
        ],
        |b, &(visits, availability, guarding)| {
            b.actors[0].availability = availability;
            b.actors[0].guard.active = guarding;
            for _ in 0..visits {
                b.advance_common_ex_recovery(0, true, &mut cues);
            }
            Ok((b.actors[0].vitals(), b.runtime[0].recovery.idle_updates))
        },
    )
}

resonance_content::scenarios! {
    setup { let mut battle = battle(); }
    menus_pause_recovery_and_equipment_changes_preserve_progress {
        battle.runtime[0].recovery = CommonRecoveryState {
            idle_updates: 119,
            self_cure_updates: 299,
            last_hit_updates: 1,
            last_hit_recovery: 9,
            last_hit_damage: 19,
        };
        let before = battle.runtime[0].recovery;
        battle.play(Pause)?;
        assert_eq!(battle.runtime[0].recovery, before);
        let mut replacement = actor(Side::Party);
        replacement.equipment.recovery.common.idle_tp = true;
        crate::tests::equip(&mut battle, ActorId(0), replacement)?;
        assert_eq!(battle.runtime[0].recovery, before);
        assert!(battle.actors[0].equipment.recovery.common.idle_tp);
    }

    enemy_idle_recovery_restores_hp_and_tp {
        battle.actors[1].equipment.recovery.common.idle_hp_tp = true;
        battle.actors[1].tp = 0;
        battle.runtime[1].recovery.idle_updates = 119;
        battle.advance_common_ex_recovery(1, true, &mut vec![]);
        assert_eq!(battle.actors[1].vitals(), (51, 1));
    }
}
