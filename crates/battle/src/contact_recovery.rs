//! A prepared retreat consumes the preceding contact after follow-up selection.
use crate::{
    ActionExecution, ActionId, AttackPose, Battle, Cue, Sound, action::Sequence, attack::PlayPose,
};
use anyhow::{Result, ensure};

#[derive(Debug, Clone, Copy, Default)]
pub struct ContactRecovery {
    pub pose: Option<AttackPose>,
    pub movement: [Option<f32>; 2],
    pub braking: Option<f32>,
    pub pass_through_ticks: u8,
    pub voice: Option<Sound>,
    pub expressions: [u8; 4],
}

impl ContactRecovery {
    pub(crate) fn validate(self) -> Result<()> {
        ensure!(
            self.movement.into_iter().flatten().all(f32::is_finite)
                && self.braking.is_none_or(crate::action::nonnegative),
            "invalid contact recovery movement"
        );
        Ok(())
    }
}

impl Sequence {
    fn contact_recovery(&self) -> Option<(ContactRecovery, u32)> {
        let ActionExecution::Attack(attack) = &self.definition.execution else {
            return None;
        };
        Some((attack.contact_recovery?, u32::from(attack.recovery)))
    }

    pub(crate) fn contact_recovery_requested(&self) -> bool {
        self.contact_made && self.contact_recovery().is_some()
    }
}

impl Battle {
    pub(crate) fn enter_contact_recovery(
        &mut self,
        id: ActionId,
        sequence: &mut Sequence,
        cues: &mut Vec<Cue>,
    ) -> Result<()> {
        let (recovery, remaining) = sequence
            .contact_recovery()
            .expect("requested contact recovery");
        sequence.recover(self, id, remaining, cues)?;
        sequence.combo = None;
        let actor = sequence.actor;
        let movement = &mut self.actors[actor].movement;
        if let Some(value) = recovery.movement[0] {
            movement.forward = value;
        }
        if let Some(value) = recovery.movement[1] {
            movement.vertical = value;
        }
        if let Some(value) = recovery.braking {
            movement.braking = value;
        }
        self.runtime[actor].body_bypass = recovery.pass_through_ticks != 0;
        self.runtime[actor].body_bypass_ticks = recovery.pass_through_ticks;
        if let Some(pose) = recovery.pose {
            self.request_pose(
                actor,
                Some(pose.clip),
                crate::Pose {
                    restart: false,
                    ..pose.playback()
                },
            );
        }
        if let Some(sound) = recovery.voice {
            cues.push(self.voice_cue(actor, sound, crate::VoicePriority::Action, None));
        }
        self.restore_contact_recovery_expression(sequence);
        Ok(())
    }

    pub(crate) fn restore_contact_recovery_expression(&mut self, sequence: &Sequence) {
        if let Some((recovery, _)) = sequence.contact_recovery() {
            self.model_requests.push(crate::ModelRequest::Expression {
                actor: sequence.actor,
                layers: recovery.expressions,
            });
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        ActionKey, ActorId, Control, Side,
        tests::{actor, actor_with_collider, cue_values, prepared, scenario::Step::Start},
    };

    #[test]
    fn contact_recovery_waits_for_hitstop_and_yields_to_followup() -> Result<()> {
        for (connects, guarded, paused, followup) in [
            (false, false, false, false),
            (true, false, false, false),
            (true, true, false, false),
            (true, false, true, false),
            (true, false, false, true),
        ] {
            let mut owner = actor(Side::Enemy);
            owner.movement.direction = owner.facing_direction;
            let mut target = actor_with_collider(Side::Party, 1.);
            target.control = Control::Manual;
            target.position = [0., 0., if connects { 3. } else { 1000. }];
            target.heading = 180.;
            target.facing_direction = [0., 0., -1.];
            let mut prepared = prepared([owner, target], 10);
            let attack = prepared.attack_mut(0);
            attack.recovery = 4;
            attack.chain_at = Some(1);
            attack.events = vec![(
                1,
                resonance_content::battle_action::Command::forward(9.).into(),
            )];
            attack.contact_recovery = Some(ContactRecovery {
                movement: [Some(-4.), None],
                braking: Some(1.),
                pass_through_ticks: 4,
                ..Default::default()
            });
            if followup {
                prepared.bind_action(ActorId(0), crate::tests::action(10));
                let choices = &mut prepared.resources.enemy_mut(0).choices;
                choices[0].followup_chance = 100;
                choices[1].chain_group = 1;
                choices[1].requirements = Default::default();
            }
            let mut battle = prepared.finish()?;
            battle.play(Start(0, 0, 1))?;
            let id = *battle.runtime[0].task().action().unwrap().0;
            battle.actors[1].guard.active = guarded;
            battle.actors[1].guard.break_pressure = 31;
            let mut hit = crate::tests::hit();
            hit.power = crate::Power::Fixed(5);
            let cues = battle.resolve_test_melee(ActorId(0), id, hit, 5.)?;
            let blocked = cue_values!(cues, Cue::Hit { result, .. } => result.blocked()).next();
            assert_eq!(blocked, connects.then_some(guarded), "{cues:?}");
            battle.actors[0].hit_stop = if paused { 2 } else { 0 };
            let before = battle.actors[0].position;
            if paused {
                for remaining in [1, 0] {
                    battle.idle()?;
                    assert_eq!(battle.actors[0].hit_stop, remaining);
                    assert_eq!(battle.activity(ActorId(0)), crate::Activity::Action);
                    assert_eq!(battle.actors[0].position, before);
                    assert_eq!(battle.runtime[0].body_bypass_ticks, 0);
                }
            }
            battle.idle()?;
            if followup {
                resonance_content::observe!(
                    battle.runtime[0].task().action().unwrap().1.action => ActionKey(1),
                    battle.runtime[0].body_bypass_ticks => 0,
                );
            } else if connects {
                assert_eq!(battle.activity(ActorId(0)), crate::Activity::Recovering);
                assert_eq!(battle.actors[0].movement.forward, -3.);
                assert_eq!(battle.actors[0].position[2] - before[2], -4.);
                assert_eq!(battle.runtime[0].body_bypass_ticks, 3);
                assert!(battle.runtime[0].task().action().unwrap().1.combo.is_none());
            } else {
                assert_eq!(battle.activity(ActorId(0)), crate::Activity::Action);
                assert_eq!(battle.runtime[0].body_bypass_ticks, 0);
            }
        }
        Ok(())
    }
}
