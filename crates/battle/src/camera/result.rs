//! Camera framing at party defeat and in the victory results scene.
use super::{
    Camera, CameraPose, MAXIMUM_FOCUS_SPEED, ZOOM_RESPONSE, add, approach_position, scale, sub,
};
use crate::{Actor, ActorId, Battle, BattlePhase, Control, Side, project_screen_x};
use anyhow::{Result, ensure};

const GROUP_CAMERA_HEADING: f32 = -3.;
const CAMERA_HOLD_TICKS: u32 = 20;
const CAMERA_START_RADIUS: f32 = 2500.;
const CAMERA_END_RADIUS: f32 = 1400.;
const CAMERA_ZOOM_FACTOR: f32 = 0.98;
const CAMERA_TURN_PER_TICK: f32 = 0.025;
const CAMERA_FOCUS_HEIGHT: f32 = 112.5;
const CAMERA_PITCH: f32 = 4.5;
const PARTY_ARC_RADIUS: f32 = 200.;
const PARTY_ARC_EXTRA_DEGREES: f32 = 10.;

/// A result view is chosen once and retained while result pages are open.
#[derive(Debug, Clone, Copy)]
pub(super) struct ResultShot {
    tick: u32,
    heading: f32,
    radius: f32,
    end_radius: f32,
    turn: f32,
}

impl ResultShot {
    pub(super) fn new(foreground: usize, heading: f32, fixed: bool) -> Self {
        Self {
            tick: 0,
            heading: if fixed { 0. } else { heading },
            radius: CAMERA_START_RADIUS,
            end_radius: CAMERA_END_RADIUS + 40. * (foreground - 1) as f32,
            turn: if fixed { 0. } else { CAMERA_TURN_PER_TICK },
        }
    }
}

impl Battle {
    /// Foreground actors take the first slots in order. Spectators keep party order.
    pub fn arrange_result_actors(
        &mut self,
        foreground: &[ActorId],
        lineups: Option<&resonance_content::battle_victory::Lineups>,
        solo_variation: u16,
        fixed_view: bool,
    ) -> Result<()> {
        let mut order: Vec<_> = self
            .actors
            .iter()
            .enumerate()
            .filter(|(_, actor)| {
                actor.side == Side::Party && actor.availability != crate::ActorAvailability::Absent
            })
            .map(|(index, actor)| (actor.control_slot.index(), ActorId(index as u8)))
            .collect();
        ensure!(
            self.phase() == BattlePhase::Results
                && order.len() <= crate::PARTY_CAPACITY
                && !foreground.is_empty()
                && foreground.iter().enumerate().all(|(i, id)| {
                    order.iter().any(|(_, actor)| actor == id) && !foreground[..i].contains(id)
                }),
            "invalid result formation"
        );
        order.sort_by_key(|(slot, id)| {
            foreground
                .iter()
                .position(|actor| actor == id)
                .unwrap_or(foreground.len() + *slot)
        });
        let positions = match (foreground.len(), lineups) {
            (1, _) => None,
            (2, Some(lineups)) => Some(&lineups.two),
            (3, Some(lineups)) => Some(&lineups.three),
            (4, Some(lineups)) => Some(&lineups.four),
            _ => anyhow::bail!("missing result formation for featured party members"),
        };
        let heading = if positions.is_none() && !fixed_view {
            120. * f32::from(solo_variation % 3)
        } else {
            0.
        };
        let angle_step = 360. / (order.len() - 1).max(1) as f32 + PARTY_ARC_EXTRA_DEGREES;
        for (i, &(_, id)) in order.iter().enumerate() {
            let actor = &mut self.actors[id.index()];
            let [x, z] = match positions {
                Some(positions) => positions[i],
                None if i == 0 => [0.; 2],
                None => {
                    let (sin, cos) = (angle_step * (i - 1) as f32).to_radians().sin_cos();
                    [PARTY_ARC_RADIUS * cos, PARTY_ARC_RADIUS * sin]
                }
            };
            actor.position = [x, 0., z];
            actor.heading = heading;
        }
        if let Some(camera) = &mut self.camera {
            let heading = if positions.is_some() {
                GROUP_CAMERA_HEADING
            } else {
                heading
            };
            camera.result = Some(ResultShot::new(foreground.len(), heading, fixed_view));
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
        let [x, _, z] = self
            .summon_focus
            .and_then(|shot| shot.focus)
            .unwrap_or_else(|| defeat_midpoint(actors, self.pose));
        let distance = (x - focus[0]).hypot(z - focus[2]);
        let speed = (PAN_SPEED + PAN_RESPONSE * distance).min(MAXIMUM_FOCUS_SPEED);
        approach_position(&mut self.pose.focus, [x, focus[1], z], speed);
        if self.spell.take().is_some() {
            self.pose.eye = add(self.pose.eye, sub(self.pose.focus, focus));
        } else {
            self.approach_pitch(pitch);
            if actors[self.definition.leader.index()].control == Control::Auto {
                self.pose.yaw += AUTO_ORBIT_STEP;
                self.constrain_yaw();
            }
            self.advance_zoom(if self.tracking_leader {
                ZOOM_RESPONSE
            } else {
                GROUP_ZOOM_RESPONSE
            });
            self.approach_eye(self.tracking_eye());
        }
    }

    pub(crate) fn frame_results(&mut self) {
        let Some(shot) = &mut self.result else { return };
        self.spell = None;
        self.scene = None;
        if shot.tick > CAMERA_HOLD_TICKS {
            shot.heading += shot.turn;
            shot.radius = (shot.radius * CAMERA_ZOOM_FACTOR).max(shot.end_radius);
        }
        self.pose.focus = [0., CAMERA_FOCUS_HEIGHT, 0.];
        self.pose.pitch = CAMERA_PITCH;
        self.pose.yaw = 90. - shot.heading;
        self.pose.radius = shot.radius;
        let (sin, cos) = shot.heading.to_radians().sin_cos();
        self.pose.eye = [
            shot.radius * sin,
            CAMERA_FOCUS_HEIGHT + shot.radius * CAMERA_PITCH.to_radians().sin(),
            shot.radius * cos,
        ];
        shot.tick = shot.tick.saturating_add(1);
    }
}
