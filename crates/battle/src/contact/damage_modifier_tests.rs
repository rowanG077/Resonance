use super::*;
use crate::{DamageTraits, Ex};

#[test]
fn temporary_protection_ignores_contacts_until_expiry() -> Result<()> {
    let owner = actor(Side::Party);
    let target = actor_with_collider(Side::Enemy, 1.);
    let mut battle = prepare_actors([owner, target], 1).finish()?;
    let target = &mut battle.actors[1];
    let buff = crate::conditions::Buff::Invulnerable { duration: 2 };
    target.grant(buff);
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
    let mut owner = actor(Side::Party);
    owner.equipment.stats.intelligence = 100;
    owner.attack_power = 60;
    let target = actor_with_collider(Side::Enemy, 1.);
    let mut battle = prepare_actors([owner, target], 1).finish()?;
    let hit = HitRule {
        kind: DamageKind::Magic,
        arte: true,
        ..crate::tests::hit()
    };
    let mut shot = contact_projectile(false, false);
    shot.volume().hit = HitRule {
        cooldown: 120,
        ..hit
    };
    let shot = Arc::new(shot);
    let martial = tests::fire(&mut battle, shot.clone(), 10, 0, [0.; 3])?;
    let mut spell = crate::PreparedSpell::new(crate::SpellOrigin::Caster, 1);
    spell.projectiles.push(crate::SpellProjectile::new(0, shot));
    battle.release_volley(
        Arc::new(spell),
        OWNER,
        TARGET,
        crate::SpellSlot::Primary,
        None,
    )?;
    for _ in 0..2 {
        battle.advance_volleys(crate::state::VolleyPass::All)?;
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

fn contact(
    kind: DamageKind,
    attacking: DamageTraits,
    defending: DamageTraits,
    reduction: bool,
) -> i32 {
    let mut owner = actor(Side::Party);
    owner.casting_state.power_percent = 100;
    owner.equipment.stats.slash = 400;
    owner.equipment.stats.intelligence = 200;
    owner.equipment.damage = attacking;
    let mut target = contact_target(Side::Enemy, 1000, 1.);
    target.equipment.damage = defending;
    target.equipment.ex.set(Ex::DamageReduction, reduction);
    let mut battle = prepare_actors([owner, target], 1).finish().unwrap();
    let mut rule = crate::tests::hit();
    rule.kind = kind;
    let hit = close_hit(&mut battle, rule);
    assert_eq!(battle.actors[1].hp, 1000 + hit.hp_change);
    assert_eq!(hit.hp_change, -hit.amount);
    hit.amount
}

#[test]
fn contact_applies_attacker_and_recipient_equipment_modifiers() {
    use DamageKind::{Magic, Slash};
    let ordinary = DamageTraits::default();
    let mut physical_boost = ordinary;
    physical_boost.physical_damage_boost = true;
    let mut magic_boost = ordinary;
    magic_boost.magic_damage_boost = true;
    let mut physical_guard = ordinary;
    physical_guard.physical_damage_reduction = true;
    let physical = contact(Slash, ordinary, ordinary, false);
    let magic = contact(Magic, ordinary, ordinary, false);
    assert!(contact(Slash, physical_boost, ordinary, false) > physical);
    assert!(contact(Slash, ordinary, physical_guard, false) < physical);
    assert!(contact(Magic, magic_boost, ordinary, false) > magic);
    assert!(contact(Magic, ordinary, ordinary, true) < magic);
    assert!(contact(Slash, ordinary, ordinary, true) < physical);
}
