//! Optional poses for the result screen.
use crate::{ActorId, Battle, BattlePhase, MotionBinding, Side};
use anyhow::{Result, ensure};

impl Battle {
    fn check_result_pose(&self, actor: ActorId, operation: &str) -> Result<()> {
        ensure!(
            self.phase() == BattlePhase::Results,
            "{operation} outside results"
        );
        ensure!(
            self.actor(actor)?.side == Side::Party,
            "{operation} needs a party actor"
        );
        Ok(())
    }

    /// Play a celebration once; the model holds its final pose independently of results.
    pub fn play_victory_pose(&mut self, actor: ActorId, motion: MotionBinding) -> Result<()> {
        self.set_result_posture(actor, None, [0; 4])?;
        self.play_result_pose(
            actor,
            motion,
            crate::Pose {
                blend: 12,
                ..Default::default()
            },
        )
    }

    /// Apply an authored result pose without resetting the current expression.
    pub fn play_result_pose(
        &mut self,
        actor: ActorId,
        motion: MotionBinding,
        pose: crate::Pose,
    ) -> Result<()> {
        self.check_result_pose(actor, "result pose")?;
        self.request_pose(actor, Some(motion), pose);
        Ok(())
    }

    /// Petrified actors can change expression without replacing their frozen pose.
    pub fn set_result_posture(
        &mut self,
        actor: ActorId,
        motion: Option<MotionBinding>,
        expression: [u8; 4],
    ) -> Result<()> {
        self.check_result_pose(actor, "result posture")?;
        self.model_requests.push(crate::ModelRequest::Expression {
            actor,
            layers: expression,
        });
        self.request_pose(
            actor,
            motion,
            crate::Pose {
                repeat: true,
                blend: 0,
                ..Default::default()
            },
        );
        Ok(())
    }
}
