//! Resolve the Fire Ball release and its projectile resources.
use super::{EffectResource, recoil};
use anyhow::{Context, Result};
use resonance_content::{battle_projectile, prepared::Files};
use symphonia_constants::ResidentProjectile;
use symphonia_constants::TechniqueEffect;

pub fn prepare(
    files: &Files,
    recoil: &recoil::Parameters,
    projectiles: &battle_projectile::Table,
    rule: &battle_projectile::ResidentSpell,
    bank: &EffectResource,
    resources: &mut super::ActionResources,
    sound: Option<resonance_battle::Sound>,
) -> Result<resonance_battle::PreparedSpell> {
    let row = projectiles.resident(ResidentProjectile::FireBall)?;
    let launch = projectiles
        .fire_ball
        .as_ref()
        .context("missing Fire Ball launch parameters")?;
    let hit = super::hit::authored(&rule.hit, recoil)?;
    let mut projectile = resources.projectile(files, row, hit, &[(1, bank)])?;
    if let Some(contact) = std::sync::Arc::make_mut(&mut projectile).contact.as_mut() {
        contact.cooldown = rule.hit.cooldown;
    }
    let startup = resources.effect_member(bank, TechniqueEffect::FireBall.raw())?;
    // The resident slot survives the last launch. Its first callback follows release.
    let duration = rule
        .duration
        .checked_add(1)
        .context("Fire Ball duration overflow")?;
    Ok(resonance_battle::PreparedSpell {
        projectiles: [4, 12, 20]
            .into_iter()
            .zip(launch.velocities)
            .map(|(at, velocity)| {
                let mut definition = std::sync::Arc::clone(&projectile);
                std::sync::Arc::make_mut(&mut definition).velocity = velocity;
                let mut shot = resonance_battle::SpellProjectile::new(at, definition);
                shot.launch = resonance_battle::SpellLaunch::CasterAbove {
                    center_height_scale: launch.center_height_scale,
                    height_offset: launch.height_offset,
                };
                shot
            })
            .collect(),
        startup: Some((0, resonance_battle::SpellStartup::Effect(startup))),
        sound,
        ..resonance_battle::PreparedSpell::new(resonance_battle::SpellOrigin::Caster, duration)
    })
}
