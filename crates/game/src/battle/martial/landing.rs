//! Prepare aerial tracks and their transitions back to the ground.
use super::{PreparedAttack, Sound, Technique};
use crate::battle::encounter::resources::Resources;
use anyhow::{Context, Result, ensure};
use resonance_battle::{AttackEvent, AttackPose, ModelDefinition};
use resonance_content::battle_martial::{Attack, Landing, LandingKind};
use std::sync::Arc;

/// Only the final recovery pose moves to the settling deadline.
fn take_recovery_pose(attack: &mut PreparedAttack) -> Result<AttackPose> {
    let index = attack
        .events
        .iter()
        .rposition(|(at, event)| *at == attack.end_at && matches!(event, AttackEvent::Pose(_)))
        .context("missing aerial recovery pose")?;
    let (_, AttackEvent::Pose(pose)) = attack.events.remove(index) else {
        unreachable!()
    };
    Ok(pose)
}

fn after_contact(attack: &PreparedAttack, dive_at: u16) -> Result<u16> {
    attack
        .events
        .iter()
        .filter_map(|(at, event)| matches!(event, AttackEvent::Contact { .. }).then_some(*at))
        .max()
        .context("missing dive contact")?
        .max(dive_at)
        .checked_add(1)
        .context("landing exceeds action timeline")
}

/// Authored events on the first waiting tick run before the ground check.
/// Later feedback and cleanup still run on the original action clock.
fn insert_landing(
    attack: &mut PreparedAttack,
    at: u16,
    events: impl IntoIterator<Item = AttackEvent>,
) -> Result<()> {
    for (tick, event) in &attack.events {
        ensure!(
            *tick <= at || event.runs_during_landing(),
            "event at tick {tick} cannot run during the landing starting at tick {at}"
        );
    }
    attack
        .events
        .extend(events.into_iter().map(|event| (at, event)));
    attack.events.sort_by_key(|(tick, _)| *tick);
    Ok(())
}

impl Technique<'_> {
    pub(super) fn prepare_landing(
        self,
        resources: &mut Resources<'_>,
        model: Option<&ModelDefinition>,
        tp_cost: u16,
        timeline: Attack,
        landing: Landing,
    ) -> Result<PreparedAttack> {
        let LandingKind::Dive { sound, airborne } = landing.kind else {
            let hit = timeline.callback_hits.get(&1).copied();
            let mut action = self.prepare_authored_attack(resources, model, timeline)?;
            resources.finish_landing(&mut action, model, landing, hit.as_ref())?;
            return Ok(action);
        };
        // Choose the starting pose from the live airborne state.
        let pose = crate::battle::model::action_pose(model, landing.pose)
            .context("missing dive landing pose")?;
        let mut prepare = |timeline: Attack| -> Result<PreparedAttack> {
            let mut action = self.prepare_authored_attack(resources, model, timeline)?;
            let recovery_pose = take_recovery_pose(&mut action)?;
            let dive_at = action
                .events
                .iter()
                .find_map(|(at, event)| {
                    matches!(event, AttackEvent::PassThrough { enabled: true, .. }).then_some(*at)
                })
                .context("dive requires pass-through")?;
            let landing_at = after_contact(&action, dive_at)?;
            for (at, event) in &mut action.events {
                if matches!(event, AttackEvent::PassThrough { enabled: false, .. }) {
                    // The closing command's tick is the last bypassed update.
                    *at = at.checked_add(1).context("dive bypass exceeds timeline")?;
                }
            }
            insert_landing(
                &mut action,
                landing_at,
                [
                    AttackEvent::Land {
                        pose: None,
                        effect: None,
                        settle: None,
                        recovery_pose: None,
                    },
                    AttackEvent::sound((resources.sound)(Sound::Cue(sound))?),
                    AttackEvent::Land {
                        pose: Some(pose),
                        effect: None,
                        settle: Some(landing.settle),
                        recovery_pose: Some(recovery_pose),
                    },
                ],
            )?;
            Ok(action)
        };
        let variants = [prepare(timeline)?, prepare(self.alternate(airborne)?)?];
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
        let recovery_pose = take_recovery_pose(attack)?;
        let (effect, projectile) = match landing.kind {
            LandingKind::AfterStrikes => {
                let mut landing_at = 0;
                for (at, event) in &attack.events {
                    let end = match event {
                        AttackEvent::Contact { duration, .. } => at
                            .checked_add(*duration)
                            .context("strike exceeds landing timeline")?,
                        _ => *at,
                    };
                    landing_at = landing_at.max(end);
                }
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
        let landing_at = after_contact(attack, 0)?;
        let mut events = Vec::new();
        if attack.chain_at.is_some() {
            events.push(AttackEvent::WaitForLandingChain {
                settle: landing.settle,
            });
        }
        // The ring is released only after the grounded pose and before recovery.
        events.push(AttackEvent::Land {
            pose: Some(landing_pose),
            effect: Some(landing_effect),
            settle: landing_ring.is_none().then_some(landing.settle),
            recovery_pose: Some(recovery_pose),
        });
        if let Some(projectile) = landing_ring {
            events.push(AttackEvent::projectile(projectile));
            events.push(AttackEvent::Land {
                pose: None,
                effect: None,
                settle: Some(landing.settle),
                recovery_pose: Some(recovery_pose),
            });
        }
        insert_landing(attack, landing_at, events)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn landing() -> AttackEvent {
        AttackEvent::Land {
            pose: None,
            effect: None,
            settle: Some(8),
            recovery_pose: None,
        }
    }

    #[test]
    fn landing_keeps_same_tick_events_and_later_feedback_in_order() -> Result<()> {
        let mut attack = PreparedAttack::new(12);
        attack.events = vec![
            (4, AttackEvent::Gravity(-1.)),
            (6, AttackEvent::sound(Some(Sound::Cue(1)))),
            (6, AttackEvent::ReactionArmor(0)),
            (
                8,
                AttackEvent::PassThrough {
                    enabled: false,
                    duration: 0,
                },
            ),
        ];
        insert_landing(
            &mut attack,
            4,
            [AttackEvent::WaitForLandingChain { settle: 8 }, landing()],
        )?;
        assert!(matches!(
            attack.events.as_slice(),
            [
                (4, AttackEvent::Gravity(-1.)),
                (4, AttackEvent::WaitForLandingChain { .. }),
                (4, AttackEvent::Land { .. }),
                (6, AttackEvent::Sound { .. }),
                (6, AttackEvent::ReactionArmor(0)),
                (8, AttackEvent::PassThrough { enabled: false, .. }),
            ]
        ));
        Ok(())
    }

    #[test]
    fn landing_rejects_late_gameplay_instead_of_dropping_it() {
        let mut attack = PreparedAttack::new(12);
        attack.events.push((7, AttackEvent::Gravity(-1.)));
        let error = insert_landing(&mut attack, 4, [landing()]).unwrap_err();
        assert!(error.to_string().contains("tick 7"));
    }
}
