//! Cinematic shots follow the attack clock. The ordinary camera keeps tracking
//! underneath so control directions and the return to play stay independent.
use super::{CameraDefinition, CameraPose};
use crate::{Actor, Battle, BattlePhase};
use anyhow::{Result, ensure};
use glam::Vec3;
use resonance_content::battle_normal::CameraShot;
use std::sync::Arc;

#[derive(Clone)]
pub(crate) struct AttackShot {
    shot: Arc<CameraShot>,
    start: u32,
    side: f32,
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

    pub fn new(shot: &Arc<CameraShot>, start: u32, actor: &Actor, yaw: f32) -> Self {
        // Choose the near side once, even if the attacker crosses the battle line.
        let side = if (yaw + actor.heading - 90.).to_radians().sin() < 0. {
            -1.
        } else {
            1.
        };
        Self {
            shot: Arc::clone(shot),
            start,
            side,
        }
    }

    fn sample(
        &self,
        actor: &Actor,
        draw_offset: [f32; 3],
        age: u32,
        camera: &CameraDefinition,
    ) -> Option<(CameraPose, f32)> {
        // Sequence age has already advanced past the displayed tick.
        let tick = age.checked_sub(self.start + 1)?;
        let keys = &self.shot.keys;
        let next = keys.partition_point(|key| u32::from(key.tick) <= tick);
        let b = keys.get(next)?;
        let a = &keys[next - 1];
        let t = (tick as f32 - f32::from(a.tick)) / f32::from(b.tick - a.tick);
        let lerp = |x: f32, y: f32| x + (y - x) * t;
        let offset = std::array::from_fn(|i| lerp(a.focus_offset[i], b.focus_offset[i]));
        let yaw = 90. - actor.heading + self.side * (90. - lerp(a.yaw, b.yaw));
        let mut pose = CameraPose {
            eye: [0.; 3],
            focus: super::add(actor.local_point(offset), draw_offset),
            yaw: camera.constrained_yaw(yaw),
            pitch: lerp(a.pitch, b.pitch),
            radius: lerp(a.distance, b.distance),
        };
        pose.place_eye();
        // Projection needs both the view direction and a horizontal right axis.
        let view = (Vec3::from(pose.eye) - Vec3::from(pose.focus)).try_normalize()?;
        view.cross(Vec3::Y).try_normalize()?;
        Some((pose, self.shot.vertical_fov_degrees))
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
        {
            return None;
        }
        self.sequences().find_map(|(id, action)| {
            let shot = action.camera_shot.as_ref()?;
            if action.unison || !action.running() {
                return None;
            }
            // New scenes reserve the view immediately, even before the next camera step.
            if !camera.scene_framing().allows(*id) || !camera.displayed_scene.allows(*id) {
                return None;
            }
            if self.action_scenes.is_empty() {
                if camera.displayed_distance.is_some_and(|owner| owner != *id) {
                    return None;
                }
            } else if !self.action_scenes.iter().any(|scene| scene.action == *id) {
                return None;
            }
            if self
                .volleys
                .values()
                .any(|volley| volley.scene_owner().is_some())
            {
                return None;
            }
            let actor = &self.actors[action.actor.index()];
            let draw_offset = self
                .models()
                .and_then(|models| models.draw_root_offset(action.actor, actor.position))
                .unwrap_or_default();
            shot.sample(actor, draw_offset, action.age, &camera.definition)
        })
    }
}
