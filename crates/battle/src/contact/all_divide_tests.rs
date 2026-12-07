use super::*;
use damage::{BattleDamageScale, ContactMode, cases::Combat};
use resonance_content::menu_data::ComboDamage;

fn scaled_contact(
    victim: Side,
    amount: u16,
    affinity: Affinity,
    guarded: bool,
    scale: BattleDamageScale,
) -> crate::HitResult {
    let side = opposite(victim);
    let mut owner = actor(side);
    owner.equipment.damage.weapon_species = None;
    let mut target = actor_with_collider(victim, 1.);
    target.hp = 40_000;
    target.equipment.max_hp = 100_000;
    target.equipment.stats.intelligence = 0;
    target.equipment.stats.level = 0;
    target.equipment.affinities[0] = affinity;
    target.guard.active = guarded;
    target.guard.reduction = 30;
    target.guard.break_pressure = 31;
    target.heading = 180.;
    target.facing_direction = [-1., 0., 0.];
    let mut battle = duel(owner, target).unwrap();
    battle.items.damage = scale;
    close_hit(&mut battle, rule(amount))
}

#[test]
fn all_divide_halves_damage_and_healing_on_both_sides() {
    let half = BattleDamageScale {
        divide: true,
        multiply: false,
    };
    for side in [Side::Party, Side::Enemy] {
        for (affinity, change) in [
            (Affinity::Normal, -50),
            (Affinity::Absorb, 50),
            (Affinity::Immune, 0),
        ] {
            let hit = scaled_contact(side, 100, affinity, false, half);
            assert_eq!(hit.hp_change, change);
            assert_eq!(hit.amount, change.abs());
        }
        for affinity in [Affinity::Normal, Affinity::Absorb] {
            for (divide, multiply, amount) in
                [(false, false, 101), (false, true, 202), (true, true, 101)]
            {
                let scale = BattleDamageScale { divide, multiply };
                let hit = scaled_contact(side, 101, affinity, false, scale);
                assert_eq!((hit.amount, hit.hp_change.abs()), (amount, amount));
            }
        }
    }
    // Guard rounds 103 down to 72, then All-Divide halves it.
    for (power, amount) in [(100, 35), (103, 36)] {
        assert_eq!(
            scaled_contact(Side::Enemy, power, Affinity::Normal, true, half).amount,
            amount
        );
    }
    assert_eq!(
        scaled_contact(Side::Enemy, 1, Affinity::Normal, false, half).hp_change,
        -1
    );

    let mut c = Combat::new(DamageKind::Slash, Power::Fixed(101));
    c.rule.arte = true;
    c.context.activity = Activity::Hurt;
    c.context.incoming = [1., 0., 0.];
    c.fallback = |_| 0;
    c.context.available = [1; 2];
    c.health(1000);
    c.target.reaction.combo_hits = 100;
    c.owner.equipment.combo_damage = vec![ComboDamage {
        per_hit: 100.,
        limit: 100,
    }];
    c.context.mode = ContactMode::Unison {
        bonus: true,
        held: false,
    };
    // Unison excludes equipped bonuses, rounds its own bonus first and preserves odd neutral totals.
    for (divide, multiply, amount) in [
        (false, false, 111),
        (true, false, 55),
        (false, true, 222),
        (true, true, 111),
    ] {
        c.context.scale = BattleDamageScale { divide, multiply };
        assert_eq!(
            c.probe().amount,
            amount,
            "divide {divide} multiply {multiply}"
        );
    }

    c.context.scale = BattleDamageScale::default();
    c.context.mode = ContactMode::Ordinary;
    c.health(2000);
    c.rule.power = Power::Fixed(1000);
    c.owner.equipment.combo_damage = vec![
        ComboDamage {
            per_hit: 0.3,
            limit: 15,
        },
        ComboDamage {
            per_hit: 3.,
            limit: 10,
        },
    ];
    for (hits, amount) in [
        (0, 1000),
        (2, 1060),
        (15, 1100),
        (48, 1144),
        (49, 1147),
        (50, 1150),
        (51, 1150),
    ] {
        c.target.reaction.combo_hits = hits;
        assert_eq!(c.probe().amount, amount, "{hits} hits");
    }
}
