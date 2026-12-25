use super::*;

fn contact(victim: Side, amount: u16, affinity: Affinity, guarded: bool) -> crate::HitResult {
    scaled_contact(victim, amount, affinity, guarded, true, false)
}

fn scaled_contact(
    victim: Side,
    amount: u16,
    affinity: Affinity,
    guarded: bool,
    divide: bool,
    multiply: bool,
) -> crate::HitResult {
    let side = if victim == Side::Party {
        Side::Enemy
    } else {
        Side::Party
    };
    let mut owner = crate::tests::actor(side);
    owner.equipment.damage.weapon_species = None;
    let mut target = crate::tests::actor(victim);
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
    target.body.collider = Some(crate::Collider::sphere(1.));
    let mut battle = crate::tests::prepared(vec![owner, target], 1)
        .finish()
        .unwrap();
    battle.items.all_divide = divide;
    battle.items.all_multiply = multiply;
    let cues = resolve_contact(
        &mut battle,
        Contact {
            radius: 2.,
            height: 2.,
            ..contact_fixture(rule(amount))
        },
    )
    .unwrap();
    hit_result(&cues)
}

#[test]
fn all_divide_halves_damage_and_healing_on_both_sides() {
    for victim in [Side::Party, Side::Enemy] {
        for (affinity, change) in [
            (Affinity::Normal, -50),
            (Affinity::Absorb, 50),
            (Affinity::Immune, 0),
        ] {
            let result = contact(victim, 100, affinity, false);
            assert_eq!(result.hp_change, change);
            assert_eq!(result.amount, change.abs());
        }
    }
    let guarded = contact(Side::Enemy, 100, Affinity::Normal, true);
    assert_eq!(guarded.amount, 35);
    // Guard rounds 103 down to 72, then All-Divide halves it.
    assert_eq!(contact(Side::Enemy, 103, Affinity::Normal, true).amount, 36);
    let minimum = contact(Side::Enemy, 1, Affinity::Normal, false);
    assert_eq!(minimum.hp_change, -1);
    for victim in [Side::Party, Side::Enemy] {
        for affinity in [Affinity::Normal, Affinity::Absorb] {
            for (divide, multiply, amount) in
                [(false, false, 101), (false, true, 202), (true, true, 101)]
            {
                let result = scaled_contact(victim, 101, affinity, false, divide, multiply);
                assert_eq!(result.amount, amount);
                assert_eq!(result.hp_change.abs(), amount);
            }
        }
    }
    // Unison rounds its native bonus first; neutral flags must preserve odd totals.
    for (divide, multiply, expected) in [
        (false, false, 111),
        (true, false, 55),
        (false, true, 222),
        (true, true, 111),
    ] {
        let mut owner = crate::tests::actor(Side::Party);
        owner.equipment.combo_damage = vec![resonance_content::menu_data::ComboDamage {
            per_hit: 100.0,
            limit: 100,
        }];
        let mut target = crate::tests::actor(Side::Enemy);
        target.hp = 1000;
        target.equipment.max_hp = 1000;
        target.reaction.combo_hits = 100;
        let (hit, _) = damage::resolve_contact(
            &owner,
            &mut target,
            Activity::Hurt,
            rule(101),
            100,
            [1., 0., 0.],
            &mut |_| 0,
            damage::BattleDamageScale { divide, multiply },
            [1, 1],
            damage::ContactMode::Unison {
                bonus: true,
                held: false,
            },
        );
        assert_eq!(
            hit.amount, expected,
            "Unison excludes equipped combo bonuses"
        );
    }
    let mut owner = crate::tests::actor(Side::Party);
    owner.equipment.combo_damage = vec![
        resonance_content::menu_data::ComboDamage {
            per_hit: 0.3,
            limit: 15,
        },
        resonance_content::menu_data::ComboDamage {
            per_hit: 3.0,
            limit: 10,
        },
    ];
    for (hits, expected) in [
        (0, 1000),
        (2, 1060),
        (15, 1100),
        (48, 1144),
        (49, 1147),
        (50, 1150),
        (51, 1150),
    ] {
        let mut target = crate::tests::actor(Side::Enemy);
        target.hp = 2000;
        target.equipment.max_hp = 2000;
        target.reaction.combo_hits = hits;
        assert_eq!(
            damage::resolve_contact(
                &owner,
                &mut target,
                Activity::Hurt,
                rule(1000),
                100,
                [1., 0., 0.],
                &mut |_| 0,
                false,
                [1, 1],
                damage::ContactMode::Ordinary
            )
            .0
            .amount,
            expected
        );
    }
}
