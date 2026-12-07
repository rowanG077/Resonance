use super::*;
use crate::{
    ActorAvailability, Battle, DamageKind, Power,
    tests::{actor, actor_with_collider, prepared},
};
use DamageKind::{Magic, Slash, Thrust};
use Power::{Fixed, Normal};

fn battle() -> Battle {
    let mut owner = actor(Side::Party);
    owner.equipment.stats.slash = 353;
    owner.equipment.stats.thrust = 353;
    owner.equipment.stats.accuracy = 32;
    owner.equipment.damage.alone = true;
    let mut target = actor_with_collider(Side::Enemy, 1.);
    target.equipment.stats.defense = 23;
    target.equipment.stats.evasion = 11;
    target.hp = 20_000;
    target.equipment.max_hp = 20_000;
    let mut ally = actor(Side::Party);
    ally.position = [10_000.; 3];
    prepared([owner, target, ally], 1).finish().unwrap()
}

fn damage(battle: &mut Battle, kind: DamageKind, power: Power) -> i32 {
    battle.random = crate::Random::new(1);
    let mut hit = crate::tests::hit();
    hit.kind = kind;
    hit.power = power;
    hit.overlimit_pause = true;
    tests::close_hit(battle, hit).amount
}

resonance_content::scenarios! {
    setup { let mut battle = battle(); }
    alone_rechecks_availability_each_contact_including_zero_hp_active_and_revival {
        let ordinary = damage(&mut battle, Slash, Normal);
        assert!(ordinary > 0);
        battle.actors[2].hp = 0;
        assert_eq!(damage(&mut battle, Slash, Normal), ordinary);
        for unavailable in [
            ActorAvailability::Dead,
            ActorAvailability::Petrified,
            ActorAvailability::Absent,
        ] {
            battle.actors[2].availability = unavailable;
            assert!(damage(&mut battle, Slash, Normal) > ordinary);
        }
        battle.actors[2].availability = ActorAvailability::Active;
        battle.actors[2].hp = 1;
        assert_eq!(damage(&mut battle, Thrust, Normal), ordinary);
    }

    defender_alone_reduces_ordinary_physical_damage_but_fixed_power_bypasses_it {
        let baseline = damage(&mut battle, Slash, Normal);
        battle.actors[1].equipment.damage.alone = true;
        let defended = damage(&mut battle, Slash, Normal);
        assert!(defended < baseline);
        battle.actors[2].availability = ActorAvailability::Dead;
        assert!(damage(&mut battle, Slash, Normal) > defended);
        assert_eq!(damage(&mut battle, Slash, Fixed(100)), 100);
    }

    alone_does_not_change_magic_damage {
        battle.actors[0].equipment.stats.intelligence = 200;
        let baseline = damage(&mut battle, Magic, Normal);
        battle.actors[2].availability = ActorAvailability::Dead;
        battle.actors[1].equipment.damage.alone = true;
        assert_eq!(damage(&mut battle, Magic, Normal), baseline);
    }
}
