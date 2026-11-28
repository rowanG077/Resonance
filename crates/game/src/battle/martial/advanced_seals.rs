//! Cyclone lifts its target, then strikes again while the target is airborne.
use super::{PreparedAttack, Technique};
use crate::battle::encounter::resources::Resources;
use anyhow::{Context, Result};
use resonance_battle::{AttackEvent, AttackOrigin, HitShape, ProjectileDefinition};
use std::sync::Arc;
use symphonia_constants::TechniqueEffect;

impl Technique {
    pub(super) fn prepare_force_seal(
        self,
        resources: &mut Resources<'_>,
        model: Option<&resonance_battle::ModelDefinition>,
    ) -> Result<PreparedAttack> {
        let talismans = resources.technique_effect(TechniqueEffect::ForceSealTalismans)?;
        let mut definition = self.prepare_authored(resources, model)?;
        let [red, green, blue, _] = resources
            .tints
            .context("missing Force Seal feedback colors")?
            .actors
            .debuff;
        for origin in [AttackOrigin::ActorRoot, AttackOrigin::TargetRoot] {
            definition.events.push((
                0,
                AttackEvent::InitializedEffect {
                    appearance: talismans,
                    origin,
                },
            ));
        }
        // Sixty action updates follow the opening pose's four blend updates.
        definition.events.push((
            64,
            AttackEvent::RecoveryDown {
                color: [red, green, blue],
            },
        ));
        definition.events.sort_by_key(|(at, _)| *at);
        Ok(definition)
    }

    pub(super) fn prepare_cyclone_seal(
        self,
        resources: &mut Resources<'_>,
        model: Option<&resonance_battle::ModelDefinition>,
    ) -> Result<PreparedAttack> {
        let timeline = self.authored_timeline(resources.voices.party_table())?;
        let hits = timeline.callback_hits.clone();
        let contacts = [
            TechniqueEffect::CycloneSealOpening,
            TechniqueEffect::CycloneSealFinisher,
        ];
        let recoil = resources.recoil;
        let mut definition = self.prepare_authored_attack(resources, model, timeline)?;
        definition.events.push((
            0,
            AttackEvent::MarkCycloneTarget(
                resources.technique_effect(TechniqueEffect::CycloneSealMarker)?,
            ),
        ));
        const CONTACT_LIFETIME: u32 = 8;
        const CONTACT_SIZE: f32 = 100.;
        // The opening pose blends for four updates before the contact clock starts.
        for (index, at) in [49, 94].into_iter().enumerate() {
            let hit = hits
                .get(&(index as u8))
                .context("missing Cyclone Seal contact")?;
            definition.events.push((
                at,
                AttackEvent::CycloneContact {
                    definition: Arc::new(ProjectileDefinition {
                        clamp_ground: true,
                        ..super::stationary_contact(
                            hit,
                            recoil,
                            CONTACT_LIFETIME,
                            HitShape::Cylinder,
                            [CONTACT_SIZE; 2],
                        )?
                    }),
                    appearance: resources.technique_effect(contacts[index])?,
                    opening: index == 0,
                },
            ));
        }
        definition.events.sort_by_key(|(at, _)| *at);
        Ok(definition)
    }
}
