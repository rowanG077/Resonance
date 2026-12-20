//! Formation participants carried by another actor's animated body.
use crate::prelude::*;
use crate::{MeleeAnchor, MotionBinding, PreparedBattle};
use resonance_content::battle_profile::HostedBody;

const RELEASE_FORWARD_SPEED: f32 = 12.;
const RELEASE_UPWARD_SPEED: f32 = 10.;

#[derive(Debug, Clone, Copy)]
pub struct HostedParticipant {
    pub actor: ActorId,
    pub host: ActorId,
    pub anchor: MeleeAnchor,
    pub release: HostedBody,
    pub released_hurt: [Option<MotionBinding>; 2],
}

impl PreparedBattle {
    pub fn with_hosted_participants(
        mut self,
        participants: Vec<HostedParticipant>,
    ) -> Result<Self> {
        let mut children = crate::ActorSet::default();
        for child in &participants {
            (child.host.index() < child.actor.index()
                && child.actor.index() < self.actors.len()
                && self.actors[child.host].side == self.actors[child.actor].side
                && !children.contains(child.actor))
            .require("invalid hosted participant")?;
            children.insert(child.actor);
            self.actors[child.actor].target_excluded = true;
        }
        self.hosted_participants = participants;
        Ok(self)
    }
}

impl Battle {
    pub(crate) fn is_hosted(&self, actor: ActorId) -> bool {
        self.hosted_participants
            .iter()
            .any(|child| child.actor == actor)
    }

    pub(crate) fn hosted_positions(&self) -> Result<Vec<(ActorId, [f32; 3])>> {
        self.hosted_participants
            .iter()
            .map(|child| {
                let models = self
                    .models
                    .require("hosted participant has no model playback")?;
                let placement = self.runtime[child.host]
                    .geometry
                    .placement
                    .context("hosted participant has no host placement")?;
                Ok((
                    child.actor,
                    models.anchor_at(child.host, child.anchor, Some(placement))?,
                ))
            })
            .collect()
    }

    pub(crate) fn follow_hosted_participants(&mut self, positions: Vec<(ActorId, [f32; 3])>) {
        for (actor, position) in positions {
            self.actors[actor].position = position;
        }
    }

    pub(crate) fn release_hosted_participants(&mut self) -> Result<()> {
        let released: Vec<_> = self
            .hosted_participants
            .iter()
            .copied()
            .filter(|child| {
                let host = &self.actors[child.host];
                let defeated = host.availability == crate::ActorAvailability::Dead;
                let hurt = defeated
                    || matches!(
                        self.runtime[child.host].task(),
                        crate::state::ActorTask::Hurt { .. }
                            | crate::state::ActorTask::Knockdown(_)
                    );
                self.actors[child.actor].available()
                    && (child.release.release_on_defeat && defeated
                        || hurt
                            && (child.release.release_on_hurt
                                || child.release.release_below_half_health
                                    && host.hp_percent() < 50))
            })
            .collect();
        for child in released {
            let position = self
                .models
                .require("hosted participant has no model playback")?
                .anchor(child.host, child.anchor)?;
            self.hosted_participants
                .retain(|link| link.actor != child.actor);
            self.detach_hosted(child, true)?;
            let host_position = self.actors[child.host].position;
            let actor = &mut self.actors[child.actor];
            actor.position = position;
            actor
                .reaction
                .protection
                .armor(crate::knockdown::GET_UP_DURATION);
            if child.release.launch_on_release {
                actor.movement.direction =
                    crate::distance::normalize(std::array::from_fn(|axis| {
                        position[axis] - host_position[axis]
                    }));
                actor.movement.forward = RELEASE_FORWARD_SPEED;
                actor.movement.vertical = RELEASE_UPWARD_SPEED;
            }
            self.set_task(child.actor, crate::state::ActorTask::Released);
            self.request_pose(child.actor, child.released_hurt[0], crate::Pose::default());
        }
        Ok(())
    }

    /// The host link, model and targeting restrictions are released together.
    /// Only a live release interrupts the child's current work.
    fn detach_hosted(&mut self, child: HostedParticipant, interrupt: bool) -> Result<()> {
        let id = child.actor;
        self.actors[id].target_excluded = false;
        self.models.release_hosted_body(id, child.released_hurt)?;
        if interrupt {
            self.interrupt_actor(id);
            self.clear_technique_command(id);
            self.enter_idle(id);
        }
        self.runtime[id].item_target_excluded = false;
        let steering = &mut self.actors[id].movement.steering;
        steering.passable_for_allies = false;
        steering.push_obstacle_disabled = false;
        Ok(())
    }
}

#[cfg(feature = "test-support")]
impl Battle {
    /// Restore a host whose entire group was released and defeated before the fixture.
    pub fn restore_fixture_released_hosted(&mut self, host: ActorId) -> Result<()> {
        let children: Vec<_> = self
            .hosted_participants
            .iter()
            .copied()
            .filter(|child| child.host == host)
            .collect();
        (self.update == 0
            && !children.is_empty()
            && children.iter().all(|child| {
                let actor = &self.actors[child.actor];
                actor.hp == 0 && actor.availability == crate::ActorAvailability::Dead
            }))
        .require("released fixture must precede updates and contain only defeated children")?;
        (!self.models.is_empty()).require("released fixture has no model playback")?;
        for child in children {
            self.detach_hosted(child, false)?;
        }
        self.hosted_participants.retain(|child| child.host != host);
        Ok(())
    }
}
