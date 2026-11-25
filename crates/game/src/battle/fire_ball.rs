//! Resolve the Fire Ball release from its prepared projectile and launch settings.
use resonance_battle::{
    EffectAppearance, PreparedSpell, ProjectileDefinition, Sound, SpellLaunch, SpellOrigin,
    SpellProjectile, SpellStartup,
};
use resonance_content::battle_projectile::FireBall;
use std::sync::Arc;

pub fn attach(
    prepared: &mut PreparedSpell,
    launch: FireBall,
    projectile: Arc<ProjectileDefinition>,
    startup: EffectAppearance,
    sound: Option<Sound>,
) {
    prepared.origin = SpellOrigin::Caster;
    prepared.startup = Some((0, SpellStartup::Effect(startup)));
    prepared.sound = sound;
    for (at, velocity) in launch.launches.into_iter().zip(launch.velocities) {
        let mut definition = (*projectile).clone();
        definition.velocity = velocity;
        let mut shot = SpellProjectile::new(at, Arc::new(definition));
        shot.launch = SpellLaunch::CasterAbove {
            center_height_scale: launch.center_height_scale,
            height_offset: launch.height_offset,
        };
        prepared.projectiles.push(shot);
    }
}
