//! Short spell patterns use the shared projectile table and the release clock.
use super::{ActionResources, EffectResource, pattern_spells, recoil, stored_spells};
use anyhow::Result;
use resonance_battle::{PreparedSpell, SpellStartup};
use resonance_content::{battle_projectile, prepared::Files};
use std::sync::Arc;

pub fn prepare(
    files: &Files,
    recoil: &recoil::Parameters,
    table: &battle_projectile::Table,
    rule: &battle_projectile::ResidentSpell,
    bank: &EffectResource,
    resources: &mut ActionResources,
    sound: &mut dyn FnMut(resonance_battle::Sound) -> Result<Option<resonance_battle::Sound>>,
) -> Result<PreparedSpell> {
    rule.validate()?;
    let mut spell = PreparedSpell::new(rule.origin, rule.duration);
    if let Some(cue) = rule.sound {
        spell.sound = sound(cue)?;
    }
    if let Some(startup) = rule.startup {
        let appearance = resources.effect_member(bank, startup.member)?;
        spell.startup = Some((
            startup.tick,
            if startup.deferred {
                SpellStartup::DeferredEffect(appearance)
            } else {
                SpellStartup::Effect(appearance)
            },
        ));
    }
    spell.projectiles = stored_spells::schedule(
        0,
        pattern_spells::launches(&rule.contacts),
        |member, variant| {
            let mut row = table.member(member.try_into()?)?.clone();
            if let Some(volume) = rule.volume {
                if let Some(shape) = volume.shape {
                    row.contact.shape = shape;
                }
                row.contact.radius = volume.radius;
                row.contact.height = volume.height;
                row.contact.recoil_direction = volume.recoil_direction;
            }
            row.lifetime = rule.lifetime.or(row.lifetime);
            row.motion.turn = rule.turn.or(row.motion.turn);
            let hit = &rule.hits[variant.unwrap_or(0)];
            let mut projectile =
                resources.scene_projectile(files, &row, hit, recoil, bank, &[(1, bank)])?;
            if let Some(contact) = Arc::make_mut(&mut projectile).contact.as_mut()
                && let Some(cue) = contact.hit.sound
            {
                contact.hit.sound = sound(cue)?;
            }
            Ok(projectile)
        },
    )?;
    pattern_spells::place(
        &mut spell,
        0,
        rule.heading_offset,
        &rule.contacts,
        &rule.effects,
        bank,
        resources,
    )?;
    Ok(spell)
}
