//! Cinematic shots follow the attack clock. The ordinary camera keeps tracking
//! underneath so control directions and the return to play stay independent.
use super::CameraPose;
use crate::{Battle, BattlePhase, action::Sequence};
use anyhow::{Result, ensure};
use resonance_content::battle_normal::CameraShot;
use std::sync::Arc;

#[derive(Clone)]
pub(crate) struct AttackShot {
    shot: Arc<CameraShot>,
    start: u32,
    side: f32,
}

impl Sequence {
    pub(crate) fn start_camera_shot(&mut self, battle: &Battle, shot: &Arc<CameraShot>) {
        let Some(camera) = &battle.camera else { return };
        // Choose the near side once, even if the attacker crosses the battle line.
        let heading = battle.actors[self.actor.index()].heading;
        let side = (camera.pose.yaw + heading - 90.).to_radians().sin();
        self.camera_shot = Some(AttackShot {
            shot: Arc::clone(shot),
            start: self.age,
            side: if side < 0. { -1. } else { 1. },
        });
    }
}

impl AttackShot {
    pub fn validate(shot: &CameraShot, remaining: u16) -> Result<()> {
        let keys = &shot.keys;
        ensure!(
            (1.0..179.).contains(&shot.vertical_fov_degrees)
                && keys.len() >= 2
                && keys[0].tick == 0
                && keys.last().unwrap().tick <= remaining
                && keys.windows(2).all(|pair| pair[0].tick < pair[1].tick)
                && keys.iter().all(|key| {
                    key.focus_offset.into_iter().all(f32::is_finite)
                        && key.distance.is_finite()
                        && key.distance > 0.
                        && key.yaw.is_finite()
                        && key.pitch.abs() < 90.
                }),
            "invalid attack camera track"
        );
        Ok(())
    }

    fn sample(
        &self,
        battle: &Battle,
        action: &Sequence,
        camera: &super::CameraDefinition,
    ) -> Option<(CameraPose, f32)> {
        // Sequence age has already advanced past the displayed tick.
        let tick = action.age.checked_sub(self.start + 1)?;
        let keys = &self.shot.keys;
        let next = keys.partition_point(|key| u32::from(key.tick) <= tick);
        let b = keys.get(next)?;
        let a = &keys[next - 1];
        let t = (tick as f32 - f32::from(a.tick)) / f32::from(b.tick - a.tick);
        let lerp = |x: f32, y: f32| x + (y - x) * t;
        let offset = std::array::from_fn(|i| lerp(a.focus_offset[i], b.focus_offset[i]));
        let actor = &battle.actors[action.actor.index()];
        let draw_offset = battle
            .models()
            .and_then(|models| models.draw_root_offset(action.actor, actor.position))
            .unwrap_or_default();
        let yaw = 90. - actor.heading + self.side * (90. - lerp(a.yaw, b.yaw));
        let mut pose = CameraPose {
            eye: [0.; 3],
            focus: super::add(actor.local_point(offset), draw_offset),
            yaw: camera.constrained_yaw(yaw),
            pitch: lerp(a.pitch, b.pitch),
            radius: lerp(a.distance, b.distance),
        };
        pose.place_eye();
        pose.is_projectable()
            .then_some((pose, self.shot.vertical_fov_degrees))
    }
}

impl Battle {
    pub(crate) fn attack_camera(&self) -> Option<(CameraPose, f32)> {
        let camera = self.camera.as_ref()?;
        if self.phase() != BattlePhase::Combat
            || self.unison.active()
            || camera.paused_tracking
            || camera.spell.is_some()
            || self.target_selector_active()
            || self
                .volleys
                .values()
                .any(|volley| volley.scene_owner().is_some())
        {
            return None;
        }
        self.sequences().find_map(|(id, action)| {
            let shot = action.camera_shot.as_ref()?;
            // Bounds reserve the view immediately, and through their final displayed tick.
            if action.unison
                || !action.running()
                || !camera.scene_framing().allows(*id)
                || !camera.displayed_scene.allows(*id)
            {
                return None;
            }
            let owns_view = if self.action_scenes.is_empty() {
                camera.displayed_distance.is_none_or(|owner| owner == *id)
            } else {
                self.action_scenes.iter().any(|scene| scene.action == *id)
            };
            if !owns_view {
                return None;
            }
            shot.sample(self, action, &camera.definition)
        })
    }
}
