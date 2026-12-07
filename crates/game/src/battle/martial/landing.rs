//! Prepare aerial tracks and their transitions back to the ground.
use super::{PreparedAttack, Sound, Technique, attack::entry_choice};
use crate::battle::encounter::resources::Resources;
use anyhow::{Context, Result, ensure};
use resonance_battle::{AttackEvent, AttackPose, EntryCondition, ModelDefinition};
use resonance_content::battle_action::Command as Op;
use resonance_content::{
    action::TechniqueTrack as Attack,
    battle_action::ActionHit,
    battle_martial::{Landing, LandingKind},
};
use std::collections::BTreeMap;

/// Only the final recovery pose moves to the settling deadline.
fn take_recovery_pose(attack: &mut PreparedAttack) -> Result<AttackPose> {
    // A long clip can push an after_previous pose past the end of the aerial track.
    attack
        .events
        .retain(|(at, event)| *at <= attack.end_at || !matches!(event, AttackEvent::Pose(_)));
    let index = attack
        .events
        .iter()
        .rposition(|(at, event)| matches!(event, AttackEvent::Pose(pose)
            if *at == attack.end_at || pose.clip.clip == crate::battle::model::MotionRole::Idle.id()))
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
        .filter_map(|(at, event)| matches!(event, AttackEvent::Contact(_)).then_some(*at))
        .max()
        .context("missing dive contact")?
        .max(dive_at)
        .checked_add(1)
        .context("landing exceeds action timeline")
}

fn after_strikes(attack: &PreparedAttack) -> Result<u16> {
    let mut landing_at = 0;
    for (at, event) in &attack.events {
        let end = match event {
            // A late camera cue must not delay landing or recovery.
            AttackEvent::Command(Op::CameraShot(_)) => continue,
            AttackEvent::Contact(definition) => at
                .checked_add(definition.duration)
                .context("strike exceeds landing timeline")?,
            _ => *at,
        };
        landing_at = landing_at.max(end);
    }
    Ok(landing_at)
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

/// Grounding, optional feedback and settling run in this order even when
/// a projectile separates the two animation commands.
fn ground(
    pose: Option<AttackPose>,
    effect: Option<resonance_battle::EffectAppearance>,
    settle: Option<u16>,
    recovery_pose: Option<AttackPose>,
) -> AttackEvent {
    AttackEvent::Land {
        pose,
        effect,
        settle,
        recovery_pose,
    }
}

impl Technique<'_> {
    pub(super) fn prepare_landing(
        self,
        resources: &mut Resources<'_>,
        tp_cost: u16,
        mut timeline: Attack,
        landing: Landing,
    ) -> Result<PreparedAttack> {
        let LandingKind::Dive { sound, .. } = landing.kind else {
            let mut action = self.prepare_authored_attack(resources, &mut timeline)?;
            resources.finish_landing(
                &mut action,
                Some(self.model),
                landing,
                &timeline.callbacks.callback_hits,
            )?;
            return Ok(action);
        };
        // Choose the starting pose from the live airborne state.
        let pose = self
            .model
            .action_pose(landing.pose)
            .context("missing dive landing pose")?;
        let mut prepare = |timeline: &mut Attack| -> Result<PreparedAttack> {
            let mut action = self.prepare_authored_attack(resources, timeline)?;
            let recovery_pose = take_recovery_pose(&mut action)?;
            let dive_at = action
                .events
                .iter()
                .find_map(|(at, event)| {
                    matches!(
                        event,
                        AttackEvent::Command(Op::PassThrough { enabled: true, .. })
                    )
                    .then_some(*at)
                })
                .context("dive requires pass-through")?;
            let landing_at = after_contact(&action, dive_at)?;
            for (at, event) in &mut action.events {
                if matches!(
                    event,
                    AttackEvent::Command(Op::PassThrough { enabled: false, .. })
                ) {
                    // The closing command's tick is the last bypassed update.
                    *at = at.checked_add(1).context("dive bypass exceeds timeline")?;
                }
            }
            insert_landing(
                &mut action,
                landing_at,
                [
                    ground(None, None, None, None),
                    AttackEvent::sound((resources.sound)(Sound::Cue(sound))?),
                    ground(Some(pose), None, Some(landing.settle), Some(recovery_pose)),
                ],
            )?;
            Ok(action)
        };
        let variants = [prepare(&mut timeline)?, prepare(&mut self.alternate()?)?];
        Ok(entry_choice(variants, tp_cost, EntryCondition::Airborne))
    }
}

impl Resources<'_> {
    /// Attach the ground transition to a resolved party or enemy action.
    pub(in crate::battle) fn finish_landing(
        &mut self,
        attack: &mut PreparedAttack,
        model: Option<&ModelDefinition>,
        landing: Landing,
        hits: &BTreeMap<u8, ActionHit>,
    ) -> Result<()> {
        let landing_pose = crate::battle::model::action_pose(model, landing.pose)
            .context("missing martial landing pose")?;
        let recovery = Some(take_recovery_pose(attack)?);
        let pose = Some(landing_pose);
        let settle = Some(landing.settle);
        let (effect, projectile) = match landing.kind {
            LandingKind::AfterStrikes => {
                let at = after_strikes(attack)?;
                return insert_landing(attack, at, [ground(pose, None, settle, recovery)]);
            }
            LandingKind::Chain { effect, projectile } => (effect, projectile),
            LandingKind::Dive { .. } => anyhow::bail!("dive requires a starting track"),
        };
        let landing_ring = projectile
            .map(|shot| self.callback_projectile(shot, hits))
            .transpose()?;
        let landing_effect = self.prepared.effect_member(&self.techniques, effect)?;
        let landing_at = after_contact(attack, 0)?;
        let mut events = Vec::new();
        if attack.chain_at.is_some() {
            events.push(AttackEvent::WaitForLandingChain {
                settle: landing.settle,
            });
        }
        // The ring is released only after the grounded pose and before recovery.
        let wait = settle.filter(|_| landing_ring.is_none());
        events.push(ground(pose, Some(landing_effect), wait, recovery));
        if let Some(projectile) = landing_ring {
            events.push(AttackEvent::projectile(projectile));
            events.push(ground(None, None, settle, recovery));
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
    fn after_strikes_ignores_recovery_poses_and_late_camera_cues() -> Result<()> {
        use resonance_content::battle_normal::{CameraKey, CameraShot};
        let shot = AttackEvent::Command(Op::CameraShot(
            CameraShot {
                vertical_fov_degrees: 40.,
                keys: [0, 4]
                    .map(|tick| CameraKey {
                        tick,
                        focus_offset: [0.; 3],
                        distance: 700.,
                        yaw: 0.,
                        pitch: 5.,
                    })
                    .into(),
            }
            .into(),
        ));
        let pose = AttackPose {
            clip: resonance_battle::MotionBinding {
                model: resonance_battle::ResourceId(0),
                clip: 1,
            },
            start: 0.,
            end: None,
            repeat: false,
            rate: 1.,
            blend: 0,
        };
        let mut idle = pose;
        idle.clip.clip = 0;
        idle.rate = 0.5;
        for at in [24, 30] {
            let mut attack = PreparedAttack::new(30);
            attack.events = vec![
                (20, AttackEvent::Pose(pose)),
                (23, shot.clone()),
                (at, AttackEvent::Pose(idle)),
                (100, AttackEvent::Pose(pose)),
            ];
            assert_eq!(take_recovery_pose(&mut attack)?.clip.clip, 0);
            let at = after_strikes(&attack)?;
            insert_landing(&mut attack, at, [landing()])?;
            assert!(matches!(
                attack.events.as_slice(),
                [
                    (20, AttackEvent::Pose(_)),
                    (20, AttackEvent::Land { .. }),
                    (23, AttackEvent::Command(Op::CameraShot(_)))
                ]
            ));
        }
        Ok(())
    }

    resonance_content::scenarios! {
        setup { let mut attack = PreparedAttack::new(12); }
        landing_keeps_same_tick_events_and_later_feedback_in_order {
            attack.events = vec![
                (4, AttackEvent::Command(Op::Gravity(-1.))),
                (6, AttackEvent::sound(Some(Sound::Cue(1)))),
                (6, AttackEvent::Command(Op::ReactionArmor(0))),
                (
                    8,
                    AttackEvent::Command(Op::PassThrough {
                        enabled: false,
                        duration: 0,
                    }),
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
                    (4, AttackEvent::Command(Op::Gravity(-1.))),
                    (4, AttackEvent::WaitForLandingChain { .. }),
                    (4, AttackEvent::Land { .. }),
                    (6, AttackEvent::Sound { .. }),
                    (6, AttackEvent::Command(Op::ReactionArmor(0))),
                    (
                        8,
                        AttackEvent::Command(Op::PassThrough { enabled: false, .. })
                    ),
                ]
            ));
        }

        landing_rejects_late_gameplay_instead_of_dropping_it {
            attack
                .events
                .push((7, AttackEvent::Command(Op::Gravity(-1.))));
            let error = insert_landing(&mut attack, 4, [landing()]).unwrap_err();
            assert!(error.to_string().contains("tick 7"));
        }
    }
}
