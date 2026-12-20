use super::*;
use crate::RecoveryKind;
use crate::tests::prelude::*;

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
}

fn battle() -> Battle {
    prepare_actors([Side::Party, Side::Enemy], 17)
        .finish()
        .unwrap()
}

#[test]
fn flat_and_periodic_recoveries_keep_independent_budgets_and_feedback() -> Result<()> {
    let mut b = battle();
    let owner = &mut b.actors[0];
    owner.set_test_vitals((99, 1000), (40, 40));
    owner.equip_ex([Ex::LowHpRecovery, Ex::LastHitRecovery, Ex::SelfCure]);
    owner.conditions = Conditions::from_base(Condition::Paralysis.into());
    b.runtime[0].recovery.last_hit_recovery = 2;
    b.actors[1].equip_ex([Ex::IdleHpTp]);
    b.actors[1].tp = 0;
    b.runtime[1].recovery.idle_updates = 119;
    let seed = b.random_state();
    b.trace(
        [(Tick, (100, 2)), (Pause, (100, 2)), (Tick, (101, 1))],
        |b, _| {
            assert_eq!(b.actors[1].vitals(), (51, 1));
            (b.actors[0].hp, b.runtime[0].recovery.last_hit_recovery)
        },
    )?;
    b.actors[0].hp = 1000;
    b.play(Wait(4))?;
    assert_eq!(b.runtime[0].recovery.last_hit_recovery, 0);
    assert_eq!(b.actors[0].hp, 1000);
    assert_eq!(b.random_state(), seed);
    b.play(Wait(293))?;
    assert!(b.actors[0].conditions.base().contains(Condition::Paralysis));
    let frame = b.idle()?;
    assert!(frame.cues.contains(&Cue::SelfCured { actor: ActorId(0) }));
    assert!(b.actors[0].conditions.base().is_empty());
    assert_eq!(b.runtime[0].recovery.self_cure_updates, 0);
    b.idle()?;
    assert_eq!(b.runtime[0].recovery.self_cure_updates, 1);
    Ok(())
}

#[test]
fn idle_recovery_requires_consecutive_idle_updates_and_stacks_equipped_traits() -> Result<()> {
    let mut battle = battle();
    let owner = &mut battle.actors[0];
    owner.set_test_vitals((950, 1000), (190, 200));
    owner.equipment.ex = [Ex::IdleHpTp, Ex::IdleHp, Ex::IdleTp].into();
    use ActorAvailability::{Active, Dead};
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
                b.advance_common_ex_recovery(crate::ActorId(0), true);
            }
            Ok((b.actors[0].vitals(), b.runtime[0].recovery.idle_updates))
        },
    )
}
