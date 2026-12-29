use super::*;
use crate::{DamageTraits, HitResult};

#[test]
fn temporary_protection_ignores_contacts_until_expiry() -> Result<()> {
    let owner = crate::tests::actor(Side::Party);
    let mut target = crate::tests::actor(Side::Enemy);
    target.body.collider = Some(crate::Collider::sphere(1.));
    let mut battle = crate::tests::prepare_actors(vec![owner, target], 1).finish()?;
    let target = &mut battle.actors[1];
    let buff = crate::conditions::Buff::Invulnerable { duration: 2 };
    target.conditions.prepare_buff(buff, false).commit(target);
    let contact = || contact_fixture(crate::tests::hit());
    // Actor clocks advance before the next update's contacts.
    for _ in 0..2 {
        battle.actors[1].advance_conditions(true);
        assert!(resolve_contact(&mut battle, contact())?.is_empty());
    }
    battle.actors[1].advance_conditions(true);
    assert!(hit_result(&resolve_contact(&mut battle, contact())?).amount > 0);
    Ok(())
}

#[test]
fn martial_magic_ignores_cast_history_while_spell_projectiles_use_live_power() -> Result<()> {
    let mut owner = crate::tests::actor(Side::Party);
    owner.equipment.stats.intelligence = 100;
    owner.attack_power = 60;
    let mut target = crate::tests::actor(Side::Enemy);
    target.body.collider = Some(crate::Collider::sphere(1.));
    let mut battle = crate::tests::prepare_actors(vec![owner, target], 1).finish()?;
    let hit = HitRule {
        kind: DamageKind::Magic,
        arte: true,
        ..crate::tests::hit()
    };
    let mut shot = crate::tests::contact_projectile(false, false);
    shot.contact.as_mut().unwrap().hit = hit;
    let shot = Arc::new(shot);
    let martial = battle.emit(shot.clone(), ActionId(10), ActorId(0), ActorId(1), [0.; 3])?;
    let mut spell = crate::PreparedSpell::new(crate::SpellOrigin::Caster, 1);
    spell.projectiles.push(crate::SpellProjectile::new(0, shot));
    let mut cues = vec![];
    battle.release_volley(
        Arc::new(spell),
        ActorId(0),
        ActorId(1),
        crate::SpellSlot::Primary,
        None,
        &mut cues,
    )?;
    for _ in 0..2 {
        battle.advance_volleys(&mut cues, crate::state::VolleyPass::All)?;
    }
    assert!(battle.volleys.is_empty());
    let released = *battle.projectiles.keys().next_back().unwrap();
    let damage = |source, power| -> Result<i32> {
        let mut battle = battle.clone();
        battle.actors[0].casting_state.power_percent = power;
        let contact = Contact {
            source,
            ..contact_fixture(hit)
        };
        let cues = resolve_contact(&mut battle, contact)?;
        assert_eq!(battle.actors[0].casting_state.power_percent, power);
        Ok(hit_result(&cues).amount)
    };
    let spell = ContactSource::Projectile(released);
    let baseline = damage(spell, 100)?;
    assert!((96..=104).contains(&baseline));
    assert!(damage(spell, 150)? > baseline);
    for power in [0, 150] {
        assert_eq!(damage(contact_fixture(hit).source, power)?, baseline);
        assert_eq!(damage(ContactSource::Projectile(martial), power)?, baseline);
    }
    Ok(())
}

fn contact(kind: DamageKind, attacking: DamageTraits, defending: DamageTraits) -> HitResult {
    let mut owner = crate::tests::actor(Side::Party);
    owner.casting_state.power_percent = 100;
    owner.equipment.stats.slash = 400;
    owner.equipment.stats.intelligence = 200;
    owner.equipment.damage = attacking;
    let mut target = crate::tests::actor(Side::Enemy);
    target.hp = 1000;
    target.equipment.max_hp = 1000;
    target.equipment.damage = defending;
    target.body.collider = Some(crate::Collider::sphere(1.));
    let mut battle = crate::tests::prepare_actors(vec![owner, target], 1)
        .finish()
        .unwrap();
    let cues = resolve_contact(
        &mut battle,
        Contact {
            radius: 2.,
            height: 2.,
            ..contact_fixture(HitRule {
                kind,
                ..crate::tests::hit()
            })
        },
    )
    .unwrap();
    let hit = hit_result(&cues);
    assert_eq!(battle.actors[1].hp, 1000 + hit.hp_change);
    assert_eq!(hit.hp_change, -hit.amount);
    hit
}

#[test]
fn contact_applies_attacker_and_recipient_equipment_modifiers() {
    for (kind, attacking, defending, increased) in [
        (
            DamageKind::Slash,
            DamageTraits {
                physical_damage_boost: true,
                ..Default::default()
            },
            DamageTraits::default(),
            true,
        ),
        (
            DamageKind::Slash,
            DamageTraits::default(),
            DamageTraits {
                physical_damage_reduction: true,
                ..Default::default()
            },
            false,
        ),
        (
            DamageKind::Magic,
            DamageTraits {
                magic_damage_boost: true,
                ..Default::default()
            },
            DamageTraits::default(),
            true,
        ),
        (
            DamageKind::Magic,
            DamageTraits::default(),
            DamageTraits {
                damage_reduction: true,
                ..Default::default()
            },
            false,
        ),
        (
            DamageKind::Slash,
            DamageTraits::default(),
            DamageTraits {
                damage_reduction: true,
                ..Default::default()
            },
            false,
        ),
    ] {
        let baseline = contact(kind, DamageTraits::default(), DamageTraits::default());
        let modified = contact(kind, attacking, defending);
        assert_ne!(modified.amount, baseline.amount);
        assert_eq!(modified.amount > baseline.amount, increased);
    }
}
