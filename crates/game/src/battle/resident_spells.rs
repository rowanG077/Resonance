//! Short spell patterns use the shared projectile table and the release clock.
use super::{pattern_spells, stored_spells};
use anyhow::Result;
use resonance_battle::{PreparedSpell, SpellStartup};
use resonance_content::battle_projectile;

pub fn prepare(
    table: &battle_projectile::Table,
    rule: &battle_projectile::ResidentSpell,
    bindings: &mut stored_spells::SpellResources<'_>,
) -> Result<PreparedSpell> {
    rule.validate()?;
    let (common, techniques) = (bindings.common, bindings.techniques);
    let mut spell = PreparedSpell::new(rule.origin, rule.duration);
    if let Some(cue) = rule.sound {
        spell.sound = (bindings.sound)(cue)?;
    }
    if let Some(startup) = rule.startup {
        let appearance = bindings.effects.effect_member(techniques, startup.member)?;
        spell.startup.push((
            startup.tick,
            if startup.deferred {
                SpellStartup::DeferredEffect(appearance)
            } else {
                SpellStartup::Effect(appearance)
            },
        ));
    }
    spell.projectiles = pattern_spells::schedule(
        &rule.contacts,
        stored_spells::launches(0, |member, variant| {
            let mut row = table.member(member)?.clone();
            if let Some(volume) = rule.volume {
                if let Some(shape) = volume.shape {
                    row.contact.shape = shape;
                }
                row.contact.radius = volume.radius;
                row.contact.height = volume.height;
                row.contact.hit = volume.recoil_direction;
            }
            row.lifetime = rule.lifetime.or(row.lifetime);
            row.motion.turn = rule.turn.or(row.motion.turn);
            let hit = &rule.hits[variant.unwrap_or(0)];
            bindings.projectile(&row, hit, techniques, &[(0, common), (1, techniques)])
        }),
    )?;
    pattern_spells::place(
        &mut spell,
        0,
        rule.heading_offset,
        &rule.contacts,
        &rule.effects,
        techniques,
        bindings.effects,
    )?;
    Ok(spell)
}
