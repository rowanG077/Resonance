//! Physical arte callbacks add only emissions absent from the authored action track.
use super::{PreparedAttack, Technique};
use crate::battle::encounter::resources::Resources;
use anyhow::{Context, Result, bail};
use resonance_battle::{AttackEvent, AttackOrigin, AttackPose, EffectAppearance, ModelDefinition};
use symphonia_constants::ResidentProjectile;
use symphonia_constants::TechniqueEffect;
use symphonia_constants::TechniqueId;

impl Technique {
    pub(super) fn prepare_eagle(
        self,
        resources: &mut Resources<'_>,
        model: Option<&ModelDefinition>,
    ) -> Result<PreparedAttack> {
        let timeline = self.authored_timeline(resources.voices.party_table())?;
        let landing_ring = if self.catalogue == TechniqueId::EagleFall {
            let hit = timeline
                .callback_hits
                .get(&1)
                .context("missing Eagle Fall landing hit")?;
            let row = resources
                .projectiles
                .resident(ResidentProjectile::EagleFallLanding)?
                .clone();
            let recoil = resources.recoil;
            Some(super::sword::projectile(
                resources, &row, hit, None, recoil,
            )?)
        } else {
            None
        };
        let landing_effect = resources.technique_effect(TechniqueEffect::EagleLanding)?;
        let mut action = self.prepare_authored_attack(resources, model, timeline)?;
        prepare_eagle_landing(&mut action, model, landing_effect, landing_ring)?;
        Ok(action)
    }

    pub(super) fn prepare_destruction(
        self,
        resources: &mut Resources<'_>,
        model: Option<&ModelDefinition>,
    ) -> Result<PreparedAttack> {
        let timeline = self.authored_timeline(resources.voices.party_table())?;
        let hit = timeline
            .callback_hits
            .get(&0)
            .context("missing Destruction rock hit")?;
        let mut rock = resources
            .projectiles
            .resident(ResidentProjectile::Rock)?
            .clone();
        // Each sweep releases its rocks ahead of the ordinary projectile origin.
        const AXE_RELEASE_FORWARD: f32 = 25.;
        const RELEASE_INTERVAL: u16 = 3;
        let volleys: &[(u16, u16)] = match self.catalogue {
            TechniqueId::Destruction => &[(36, 5)],
            TechniqueId::DeadlyDestruction => &[(36, 5), (59, 4)],
            TechniqueId::InfiniteDestruction => &[(36, 5), (62, 4), (104, 4)],
            TechniqueId::FieryDestruction => &[(36, 3)],
            TechniqueId::FieryInfliction => &[(36, 2), (45, 2)],
            TechniqueId::EternalDamnation => &[(36, 2), (45, 3)],
            _ => bail!("missing Destruction volley schedule"),
        };
        rock.bindings.spawn_offset[2] += AXE_RELEASE_FORWARD;
        let recoil = resources.recoil;
        let projectile = super::sword::projectile(resources, &rock, hit, None, recoil)?;
        let mut action = self.prepare_authored_attack(resources, model, timeline)?;
        for &(start, count) in volleys {
            action.events.extend((0..count).map(|index| {
                (
                    start + index * RELEASE_INTERVAL,
                    AttackEvent::ProjectileAt {
                        definition: projectile.clone(),
                        origin: AttackOrigin::ActorRoot,
                        heading: None,
                        // Later sweeps can lift Presea; the rocks still begin at ground level.
                        height: Some(0.),
                    },
                )
            }));
        }
        action.events.sort_by_key(|(at, _)| *at);
        Ok(action)
    }
}

/// Complete the dive on landing for every actor that uses this physical arte.
pub(in crate::battle) fn prepare_eagle_landing(
    attack: &mut PreparedAttack,
    model: Option<&ModelDefinition>,
    landing_effect: EffectAppearance,
    landing_ring: Option<std::sync::Arc<resonance_battle::ProjectileDefinition>>,
) -> Result<()> {
    let recovery_pose = super::recovery_pose(attack).context("missing Eagle recovery pose")?;
    let landing_at = attack
        .events
        .iter()
        .filter_map(|(at, event)| matches!(event, AttackEvent::Contact { .. }).then_some(*at))
        .max()
        .context("missing Eagle dive contact")?
        + 1;
    attack.events.retain(|(at, _)| *at < landing_at);
    attack.chain_at = None;
    let landing_pose = AttackPose {
        motion: crate::battle::model::motion(model, 52).context("missing Eagle landing pose")?,
        start: 0.,
        end: None,
        rate: recovery_pose.rate,
        blend: 2,
        repeat: false,
    };
    const LANDING_TICKS: u16 = 24;
    // The ring is released only after the grounded pose and before recovery.
    attack.events.push((
        landing_at,
        AttackEvent::Land {
            pose: Some(landing_pose),
            effect: Some(landing_effect),
            settle: landing_ring.is_none().then_some(LANDING_TICKS),
            recovery_pose: Some(recovery_pose),
        },
    ));
    if let Some(projectile) = landing_ring {
        attack
            .events
            .push((landing_at, AttackEvent::Projectile(projectile)));
        attack.events.push((
            landing_at,
            AttackEvent::Land {
                pose: None,
                effect: None,
                settle: Some(LANDING_TICKS),
                recovery_pose: Some(recovery_pose),
            },
        ));
    }
    Ok(())
}
