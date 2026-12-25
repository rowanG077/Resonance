//! Small spells share the resident effect bank and release scheduler.
use super::{ActionResources, EffectResource, recoil};
use anyhow::{Context, Result};
use resonance_battle::{
    HitShape, PreparedSpell, RecoilDirection, SpellEffect, SpellEffectPlacement, SpellOrigin,
    SpellProjectile, SpellStartup,
};
use resonance_content::{
    battle_action::ActionHit,
    battle_projectile::{self, Projectile, ResidentRelease},
    prepared::Files,
};
use std::sync::Arc;
use symphonia_constants::{BattleCue, ResidentProjectile};

pub fn prepare(
    files: &Files,
    recoil: &recoil::Parameters,
    table: &battle_projectile::Table,
    rule: &battle_projectile::ResidentSpell,
    bank: &EffectResource,
    resources: &mut ActionResources,
    sound: &mut dyn FnMut(resonance_battle::Sound) -> Result<Option<resonance_battle::Sound>>,
) -> Result<PreparedSpell> {
    let mut prepared = PreparedSpell::new(
        SpellOrigin::GroundAtRelease { toward_caster: 1. },
        rule.duration,
    );
    let projectile = |resources: &mut ActionResources,
                      row: &Projectile,
                      hit: &ActionHit|
     -> Result<_> {
        let mut projectile =
            resources.projectile(files, row, super::hit::authored(hit, recoil)?, &[(1, bank)])?;
        if let Some(contact) = Arc::make_mut(&mut projectile).contact.as_mut() {
            contact.cooldown = hit.cooldown;
        }
        Ok(projectile)
    };
    let cylinder = |radius, height| -> Result<Projectile> {
        let mut row = table.resident(ResidentProjectile::SpellContact)?.clone();
        row.contact.shape = HitShape::Cylinder;
        row.contact.radius = radius;
        row.contact.height = height;
        row.contact.recoil_direction = RecoilDirection::AwayFromOwner;
        Ok(row)
    };
    match rule.release {
        ResidentRelease::FireBall(launch) => {
            let sound = sound(resonance_battle::Sound::from(BattleCue::FireBall))?;
            let row = table.resident(ResidentProjectile::FireBall)?;
            let ball = projectile(resources, row, &rule.hit)?;
            let startup = resources.effect_member(bank, launch.effect)?;
            super::fire_ball::attach(&mut prepared, launch, ball, startup, sound);
        }
        ResidentRelease::AquaEdge { blades, lifetime } => {
            prepared.origin = SpellOrigin::CasterRoot;
            let row = table.resident(ResidentProjectile::AquaEdge)?;
            let base = projectile(resources, row, &rule.hit)?;
            for blade in 0..blades {
                let mut definition = (*base).clone();
                let angle = f32::from(blade) * std::f32::consts::TAU / f32::from(blades);
                definition.velocity = [angle.sin(), 0., angle.cos()];
                definition.motion.aqua_edge = true;
                definition.lifetime = Some(lifetime.into());
                definition.validate()?;
                // The first callback allocates the blades for the following visit.
                prepared
                    .projectiles
                    .push(SpellProjectile::new(2, Arc::new(definition)));
            }
        }
        ResidentRelease::WindBlade {
            effect,
            startup_at,
            launches,
            size,
        } => {
            prepared.origin = SpellOrigin::Target;
            prepared.startup = Some((
                startup_at,
                SpellStartup::DeferredEffect(resources.effect_member(bank, effect)?),
            ));
            let mut row = table.resident(ResidentProjectile::SpellContact)?.clone();
            row.contact.radius = size;
            row.contact.height = size;
            row.contact.recoil_direction = RecoilDirection::AwayFromContact;
            let blade = projectile(resources, &row, &rule.hit)?;
            prepared.projectiles = launches
                .map(|at| SpellProjectile::new(at, Arc::clone(&blade)))
                .into();
        }
        ResidentRelease::StoneBlast {
            effect,
            launches,
            radius,
            height,
        } => {
            prepared
                .effects
                .push(scene_effect(bank, resources, effect)?);
            let stone = projectile(resources, &cylinder(radius, height)?, &rule.hit)?;
            prepared.projectiles = launches
                .map(|at| SpellProjectile::new(at, Arc::clone(&stone)))
                .into();
        }
        ResidentRelease::Lightning { at } => {
            prepared.origin = SpellOrigin::SceneGround { toward_caster: 1. };
            let row = table.resident(ResidentProjectile::Lightning)?;
            prepared.projectiles.push(SpellProjectile::new(
                at,
                projectile(resources, row, &rule.hit)?,
            ));
        }
        ResidentRelease::Icicle {
            effect,
            launches,
            radius,
            height,
        } => {
            prepared
                .effects
                .push(scene_effect(bank, resources, effect)?);
            let row = cylinder(radius, height)?;
            let followup = rule
                .followup_hit
                .as_ref()
                .context("missing Icicle follow-up rule")?;
            for (at, hit) in launches.into_iter().zip([&rule.hit, followup]) {
                prepared
                    .projectiles
                    .push(SpellProjectile::new(at, projectile(resources, &row, hit)?));
            }
        }
    }
    Ok(prepared)
}

fn scene_effect(
    bank: &EffectResource,
    resources: &mut ActionResources,
    member: u16,
) -> Result<SpellEffect> {
    Ok(SpellEffect {
        at: 0,
        appearance: resources.effect_member(bank, member)?,
        placement: SpellEffectPlacement::Scene([0.; 3]),
        deferred: true,
        captured_heading_offset: Some(0.),
    })
}
