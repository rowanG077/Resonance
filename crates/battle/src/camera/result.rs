//! Camera framing at party defeat and in the victory results scene.
use super::{
    Camera, CameraPose, MAXIMUM_FOCUS_SPEED, Update, ZOOM_RESPONSE, ZOOM_SPEED, add,
    approach_position, scale, sub,
};
use crate::{Actor, ActorId, Battle, BattlePhase, Control, Side, project_screen_x};
use anyhow::{Result, ensure};

const RESULT_HEADING: f32 = 120.;
const CAMERA_HOLD_TICKS: u32 = 20;
const CAMERA_START_RADIUS: f32 = 2500.;
const CAMERA_END_RADIUS: f32 = 1400.;
const CAMERA_ZOOM_FACTOR: f32 = 0.98;
const CAMERA_TURN_PER_TICK: f32 = 0.025;
const CAMERA_FOCUS_HEIGHT: f32 = 112.5;
const CAMERA_PITCH: f32 = 4.5;
const PARTY_ARC_RADIUS: f32 = 200.;
const PARTY_ARC_EXTRA_DEGREES: f32 = 10.;

impl Battle {
    /// Center the celebrant and arrange the remaining roster around them.
    pub fn arrange_result_actors(&mut self, celebrant: ActorId) -> Result<()> {
        let count = self
            .actors
            .iter()
            .filter(|actor| actor.side == Side::Party)
            .count();
        ensure!(
            self.phase() == BattlePhase::Results
                && self
                    .actors
                    .get(celebrant.index())
                    .is_some_and(|actor| actor.side == Side::Party),
            "invalid result formation"
        );
        let angle_step = 360. / (count - 1).max(1) as f32 + PARTY_ARC_EXTRA_DEGREES;
        let mut outer_slot = 0;
        for (index, actor) in self
            .actors
            .iter_mut()
            .enumerate()
            .filter(|(_, actor)| actor.side == Side::Party)
        {
            actor.position = if index == celebrant.index() {
                [0.; 3]
            } else {
                let (sin, cos) = (angle_step * outer_slot as f32).to_radians().sin_cos();
                outer_slot += 1;
                [PARTY_ARC_RADIUS * cos, 0., PARTY_ARC_RADIUS * sin]
            };
            actor.heading = RESULT_HEADING;
        }
        if let Some(camera) = &mut self.camera {
            camera.result_tick = 0;
            camera.frame_results();
        }
        Ok(())
    }
}

fn defeat_midpoint(actors: &[Actor], pose: CameraPose) -> [f32; 3] {
    const EDGE_MARGIN_PIXELS: f32 = 24.;
    let project = |actor: &Actor| {
        let [x, _, z] = actor.position;
        let ground = [x, 0., z];
        (project_screen_x(pose, ground), ground)
    };
    // The first formation slot anchors the view even when another slot owns the camera.
    let first = actors
        .iter()
        .filter(|actor| actor.side == Side::Party)
        .min_by_key(|actor| actor.control_slot.index())
        .expect("battle camera requires a party leader");
    let mut left = project(first);
    let mut right = left;
    for candidate in actors.iter().filter(|actor| actor.available()).map(project) {
        if candidate.0 <= left.0 - EDGE_MARGIN_PIXELS {
            left = candidate;
        }
        if candidate.0 >= right.0 + EDGE_MARGIN_PIXELS {
            right = candidate;
        }
    }
    scale(add(left.1, right.1), 0.5)
}

impl Camera {
    /// Finish the combat view with one lateral pan before the defeat notice holds it.
    pub(super) fn frame_defeat(&mut self, actors: &[Actor], pitch: f32) {
        const PAN_SPEED: f32 = 5.;
        const PAN_RESPONSE: f32 = 0.002;
        const GROUP_ZOOM_RESPONSE: f32 = 0.025;
        const AUTO_ORBIT_STEP: f32 = 0.05;

        self.pose = self.frame();
        let focus = self.pose.focus;
        let [x, _, z] = self.summon_focus.map_or_else(
            || defeat_midpoint(actors, self.pose),
            |summon| summon.target,
        );
        let distance = (x - focus[0]).hypot(z - focus[2]);
        let speed = (PAN_SPEED + PAN_RESPONSE * distance).min(MAXIMUM_FOCUS_SPEED);
        approach_position(&mut self.pose.focus, [x, focus[1], z], speed);
        if self.spell.take().is_some() {
            self.pose.eye = add(self.pose.eye, sub(self.pose.focus, focus));
        } else {
            self.approach_pitch(pitch, Update::Defeat);
            if actors[self.definition.leader.index()].control == Control::Auto {
                self.pose.yaw += AUTO_ORBIT_STEP;
                self.constrain_yaw();
            }
            let response = if self.tracking_leader {
                ZOOM_RESPONSE
            } else {
                GROUP_ZOOM_RESPONSE
            };
            self.advance_zoom(ZOOM_SPEED, response);
            self.approach_eye(self.tracking_eye(self.pose.radius));
        }
    }

    pub(crate) fn frame_results(&mut self) {
        self.spell = None;
        self.scene = None;
        let moving_ticks = self.result_tick.saturating_sub(CAMERA_HOLD_TICKS) as f32;
        self.pose.focus = [0., CAMERA_FOCUS_HEIGHT, 0.];
        self.pose.pitch = CAMERA_PITCH;
        self.pose.yaw = 90. - RESULT_HEADING - CAMERA_TURN_PER_TICK * moving_ticks;
        self.pose.radius =
            (CAMERA_START_RADIUS * CAMERA_ZOOM_FACTOR.powf(moving_ticks)).max(CAMERA_END_RADIUS);
        let (sin, cos) = self.pose.yaw.to_radians().sin_cos();
        self.pose.eye = [
            self.pose.radius * cos,
            CAMERA_FOCUS_HEIGHT + self.pose.radius * CAMERA_PITCH.to_radians().sin(),
            self.pose.radius * sin,
        ];
        self.result_tick = self.result_tick.saturating_add(1);
    }
}
