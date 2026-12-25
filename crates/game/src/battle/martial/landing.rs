//! Prepare aerial tracks and their transitions back to the ground.
use super::{PreparedAttack, Sound, Technique};
use crate::battle::encounter::resources::Resources;
use anyhow::{Context, Result};
use resonance_battle::{AttackEvent, ModelDefinition};
use resonance_content::battle_martial::{Attack, Landing, LandingKind};
use std::sync::Arc;

impl Technique {
    pub(super) fn prepare_landing(
        self,
        resources: &mut Resources<'_>,
        model: Option<&ModelDefinition>,
        tp_cost: u16,
        timeline: Attack,
        landing: Landing,
    ) -> Result<PreparedAttack> {
        let LandingKind::Dive {
            sound,
            airborne,
            elemental,
        } = landing.kind
        else {
            let hit = timeline.callback_hits.get(&1).copied();
            let mut action = self.prepare_authored_attack(resources, model, timeline)?;
            resources.finish_landing(&mut action, model, landing, hit.as_ref())?;
            return Ok(action);
        };
        // Choose the starting pose from the live airborne state. The elemental
        // tracks already contain their hit elements and have their own clocks.
        let pose = crate::battle::model::action_pose(model, landing.pose)
            .context("missing dive landing pose")?;
        let tracks = &resources.voices.party_table().martial_attacks;
        let [ground, air] = if self.elemental {
            [
                tracks.variant(elemental[0])?.clone(),
                tracks.variant(elemental[1])?.clone(),
            ]
        } else {
            [timeline, tracks.variant(airborne)?.clone()]
        };
        let mut prepare = |timeline: Attack| -> Result<PreparedAttack> {
            let mut action = self.prepare_authored_attack(resources, model, timeline)?;
            let recovery_pose =
                super::recovery_pose(&action).context("missing Rising Falcon recovery pose")?;
            let dive_at = action
                .events
                .iter()
                .find_map(|(at, event)| {
                    matches!(event, AttackEvent::PassThrough { enabled: true, .. }).then_some(*at)
                })
                .context("missing Rising Falcon dive")?;
            let contact_at = action
                .events
                .iter()
                .filter_map(|(at, event)| {
                    matches!(event, AttackEvent::Contact { .. }).then_some(*at)
                })
                .max()
                .context("missing Rising Falcon dive contact")?;
            let landing_at = dive_at.max(contact_at) + 1;
            // The landing callback replaces the pose. Authored sounds and collision
            // cleanup still run on the dive's original clock.
            action
                .events
                .retain(|(at, event)| *at < landing_at || event.runs_during_landing());
            for (at, event) in &mut action.events {
                if matches!(event, AttackEvent::PassThrough { enabled: false, .. }) {
                    // The closing command's tick is the last bypassed update.
                    *at = at
                        .checked_add(1)
                        .context("Rising Falcon bypass exceeds timeline")?;
                }
            }
            action.events.push((
                landing_at,
                AttackEvent::Land {
                    pose: None,
                    effect: None,
                    settle: None,
                    recovery_pose: None,
                },
            ));
            action.events.push((
                landing_at,
                AttackEvent::sound((resources.sound)(Sound::Cue(sound))?),
            ));
            action.events.push((
                landing_at,
                AttackEvent::Land {
                    pose: Some(pose),
                    effect: None,
                    settle: Some(landing.settle),
                    recovery_pose: Some(recovery_pose),
                },
            ));
            action.events.sort_by_key(|(at, _)| *at);
            Ok(action)
        };
        let variants = [prepare(ground)?, prepare(air)?];
        let mut entry = variants[0].clone();
        entry.events = vec![(
            0,
            AttackEvent::ChooseAirborne(
                variants.map(|attack| Arc::new(super::attack_definition(attack, tp_cost))),
            ),
        )];
        Ok(entry)
    }
}

impl Resources<'_> {
    /// Attach the ground transition to a resolved party or enemy action.
    pub(in crate::battle) fn finish_landing(
        &mut self,
        attack: &mut PreparedAttack,
        model: Option<&ModelDefinition>,
        landing: Landing,
        hit: Option<&resonance_content::battle_action::ActionHit>,
    ) -> Result<()> {
        let landing_pose = crate::battle::model::action_pose(model, landing.pose)
            .context("missing martial landing pose")?;
        let recovery_pose = super::recovery_pose(attack).context("missing aerial recovery pose")?;
        let (effect, projectile) = match landing.kind {
            LandingKind::AfterStrikes => {
                attack.events.retain(|(at, event)| {
                    *at != attack.end_at || !matches!(event, AttackEvent::Pose(_))
                });
                let landing_at = attack
                    .events
                    .iter()
                    .map(|(at, event)| {
                        *at + match event {
                            AttackEvent::Contact { duration, .. } => *duration,
                            _ => 0,
                        }
                    })
                    .max()
                    .unwrap_or(0);
                attack.events.push((
                    landing_at,
                    AttackEvent::Land {
                        pose: Some(landing_pose),
                        effect: None,
                        settle: Some(landing.settle),
                        recovery_pose: Some(recovery_pose),
                    },
                ));
                return Ok(());
            }
            LandingKind::Chain { effect, projectile } => (effect, projectile),
            LandingKind::Dive { .. } => anyhow::bail!("dive requires a starting track"),
        };
        let landing_ring = if let Some(member) = projectile {
            let row = self.projectiles.member(member)?.clone();
            let hit = hit.context("missing landing projectile hit")?;
            Some(super::projectile::prepare(
                self,
                &row,
                hit,
                None,
                self.recoil,
            )?)
        } else {
            None
        };
        let landing_effect = self.prepared.effect_member(&self.techniques, effect)?;
        let landing_at = attack
            .events
            .iter()
            .filter_map(|(at, event)| matches!(event, AttackEvent::Contact { .. }).then_some(*at))
            .max()
            .context("missing Eagle dive contact")?
            + 1;
        attack.events.retain(|(at, _)| *at < landing_at);
        if attack.chain_at.is_some() {
            attack.events.push((
                landing_at,
                AttackEvent::WaitForLandingChain {
                    settle: landing.settle,
                },
            ));
        }
        // The ring is released only after the grounded pose and before recovery.
        attack.events.push((
            landing_at,
            AttackEvent::Land {
                pose: Some(landing_pose),
                effect: Some(landing_effect),
                settle: landing_ring.is_none().then_some(landing.settle),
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
                    settle: Some(landing.settle),
                    recovery_pose: Some(recovery_pose),
                },
            ));
        }
        Ok(())
    }
}
