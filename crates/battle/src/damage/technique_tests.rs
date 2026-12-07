use super::cases::Combat;
use super::*;
use crate::{
    Cue,
    contact::Contacts,
    tests::{contact_projectile, cue_values, fire, prepared},
};

fn pair(kind: DamageKind) -> Combat {
    let mut c = Combat::new(kind, Power::Normal);
    c.rule.arte = true;
    c.context.power = 135;
    c.health(1000);
    let owner = &mut c.owner;
    owner.casting_state.power_percent = 100;
    owner.equipment.stats.slash = 203;
    owner.equipment.stats.thrust = 151;
    owner.equipment.stats.accuracy = 99;
    owner.equipment.stats.intelligence = 157;
    let target = &mut c.target;
    target.equipment.stats.defense = 37;
    target.equipment.stats.evasion = 95;
    target.equipment.stats.intelligence = 24;
    c
}

#[test]
fn proficiency_increases_physical_and_magic_damage_without_changing_base_stats() {
    for kind in [DamageKind::Slash, DamageKind::Thrust, DamageKind::Magic] {
        let c = pair(kind);
        let amounts: Vec<_> = (0..=5)
            .map(|proficiency| {
                let mut case = c.clone();
                case.owner.proficiency = proficiency;
                let hit = case.strike().hit;
                assert_eq!(case.target.hp, c.target.hp - hit.amount);
                assert_eq!(case.owner.equipment.stats, c.owner.equipment.stats);
                hit.amount
            })
            .collect();
        assert!(amounts.windows(2).all(|pair| pair[0] <= pair[1]));
        assert!(amounts.last().unwrap() > &amounts[0]);
    }
}

#[test]
fn emitted_projectile_reads_changed_owner_proficiency_but_retains_combo_power() {
    for (emission_bonus, contact_bonus) in [(0, 5), (5, 0)] {
        let mut c = pair(DamageKind::Slash);
        c.owner.proficiency = emission_bonus;
        c.owner.attack_power = 135;
        let stats = c.owner.equipment.stats;
        c.target.body.collider = Some(crate::Collider::sphere(1.));
        let mut battle = prepared([c.owner.clone(), c.target.clone()], 1)
            .finish()
            .unwrap();
        let mut projectile = contact_projectile(false, true);
        projectile.lifetime = Some(100);
        projectile.clamp_ground = false;
        let contact = projectile.contact.as_mut().unwrap();
        contact.hit = c.rule;
        contact.hit.cooldown = 0;
        contact.radius = 10.;
        contact.height = 10.;
        contact.shape = crate::HitShape::Box;
        let projectile_id = fire(&mut battle, projectile, 1, 0, [0.; 3]).unwrap();
        assert_eq!(battle.projectiles[&projectile_id].attack_power, 135);
        // Projectiles use current proficiency while retaining their emitted attack power.
        battle.actors[0].proficiency = contact_bonus;
        battle.actors[0].attack_power = 10;
        c.random = Some(battle.random);
        c.owner = battle.actors[0].clone();
        c.target = battle.actors[1].clone();
        let expected = c.strike().hit.amount;
        let projectile = battle.projectiles.get_mut(&projectile_id).unwrap();
        projectile.frame.contact_active = true;
        let mut contacts = Contacts::default();
        contacts.submit(projectile).unwrap();
        let cues = contacts.resolve_test(&mut battle).unwrap();
        let hit = cue_values!(cues, Cue::Hit { result, .. } => result)
            .next()
            .unwrap();
        assert_eq!(hit.amount, expected);
        assert_eq!(battle.actors[1].hp, 1000 - expected);
        assert_eq!(battle.actors[0].equipment.stats, stats);
        assert_eq!(battle.projectiles[&projectile_id].attack_power, 135);
    }
}
