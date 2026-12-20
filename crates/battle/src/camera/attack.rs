//! Cinematic shots follow the attack clock. The ordinary camera keeps tracking
//! underneath so control directions and the return to play stay independent.
use super::CameraPose;
use crate::{ActionId, Battle, BattlePhase, action::Sequence};
use resonance_content::battle_normal::CameraShot;
use std::sync::Arc;

#[derive(Clone)]
pub(crate) struct AttackShot {
    track: Arc<CameraShot>,
    start: u32,
    side: f32,
}

impl Sequence {
    pub(crate) fn start_camera_shot(&mut self, battle: &Battle, shot: &Arc<CameraShot>) {
        let Some(camera) = &battle.camera else { return };
        // Choose the near side once, even if the attacker crosses the battle line.
        let heading = battle.actors[self.actor].heading;
        let side = (camera.pose.yaw + heading - 90.).to_radians().sin();
        self.camera_shot = Some(AttackShot {
            track: Arc::clone(shot),
            start: self.age,
            side: if side < 0. { -1. } else { 1. },
        });
    }
}

impl AttackShot {
    fn sample(
        &self,
        battle: &Battle,
        action: &Sequence,
        camera: &super::Camera,
    ) -> Option<CameraPose> {
        // Sequence age has already advanced past the displayed tick.
        let tick = action.age.checked_sub(self.start + 1)?;
        let keys = &self.track.keys;
        let next = keys.partition_point(|key| u32::from(key.tick) <= tick);
        let b = keys.get(next)?;
        let a = &keys[next - 1];
        let t = (tick as f32 - f32::from(a.tick)) / f32::from(b.tick - a.tick);
        let lerp = |x: f32, y: f32| x + (y - x) * t;
        let offset = std::array::from_fn(|i| lerp(a.focus_offset[i], b.focus_offset[i]));
        let actor = &battle.actors[action.actor];
        let draw_offset = battle
            .models
            .draw_root_offset(action.actor, actor.position)
            .unwrap_or_default();
        let turn = self.side * lerp(a.yaw, b.yaw);
        let yaw = if let Some([min, max]) = camera.definition.yaw_limits {
            // A turn through the wall would snap between opposite ends of the arc.
            // Orbit from the arena's tracking view instead.
            (camera.pose.yaw - turn).clamp(min, max)
        } else {
            90. - actor.heading + self.side * 90. - turn
        };
        let mut pose = CameraPose {
            eye: [0.; 3],
            focus: super::add(actor.local_point(offset), draw_offset),
            yaw,
            pitch: lerp(a.pitch, b.pitch),
            radius: lerp(a.distance, b.distance),
        };
        pose.place_eye();
        pose.is_projectable().then_some(pose)
    }
}

impl Battle {
    pub(crate) fn attack_camera(&self) -> Option<(CameraPose, f32, (ActionId, u32))> {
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
        let scene_active = self.martial_scene_owners().next().is_some();
        self.sequences().find_map(|action| {
            let shot = action.camera_shot.as_ref()?;
            // Bounds reserve the view immediately, and through their final displayed tick.
            if action.unison
                || !action.running()
                || !camera.scene_framing().allows(action.id)
                || !camera.displayed_scene.allows(action.id)
            {
                return None;
            }
            let owns_view = if scene_active {
                self.runtime[action.actor].martial_scene == Some(action.id)
            } else {
                camera
                    .displayed_distance
                    .is_none_or(|owner| owner == action.id)
            };
            if !owns_view {
                return None;
            }
            let pose = shot.sample(self, action, camera)?;
            Some((
                pose,
                shot.track.vertical_fov_degrees,
                (action.id, shot.start),
            ))
        })
    }
}
