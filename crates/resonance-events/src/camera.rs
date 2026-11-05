//! An ordinary orbit/follow camera, driven by field event commands.
use crate::Actor;
use std::collections::BTreeMap;
pub mod motion;
mod playback;
mod shake;
pub mod stage;
use motion::{FovTween, MotionCamera, Tween};
pub use shake::Shake;

/// Script-addressable camera target, present for the lifetime of a field.
pub const ANCHOR_ACTOR: i32 = 90_020;
pub const TEMPLATE_COUNT: usize = 8;

/// Exponential-squared perspective fog (GX type 5).
#[derive(Debug, Clone, PartialEq, serde::Serialize, serde::Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Fog {
    pub start: f32,
    pub end: f32,
    pub color: [u8; 3],
}

#[derive(Clone)]
pub(crate) struct FogEffect {
    pub fog: Fog,
    pub operation: crate::Operation,
}

impl crate::GameWorld {
    /// Follow the pose presented by the preceding actor update. Camera paths
    /// take precedence over a playing track, including its playback clock.
    pub(crate) fn step_camera(&mut self, resources: &crate::ResourceLibrary) -> anyhow::Result<()> {
        let Some(camera) = &self.field_camera else {
            return Ok(());
        };
        let id = camera.tracked_actor();
        let position = match self.actors.get(&id) {
            Some(actor) if actor.attachment.is_some() => {
                Some(self.attached_position(resources, id)?)
            }
            actor => actor.map(|actor| actor.position),
        };
        let camera = self.field_camera.as_mut().unwrap();
        camera.step_position(position);
        camera.shake.step(&mut self.random_state);
        if camera.motion.is_none()
            && let Some(playback) = &mut self.camera
            && let Some(track) = resources.camera_tracks.get(&playback.resource)
        {
            let key = playback.visit(track)?;
            let target = match playback.target_actor {
                0 => None,
                crate::CONTROLLED_ACTOR => self.actors.get(&self.controlled_actor),
                id => self.actors.get(&id),
            };
            camera.position = key.position;
            camera.up = key.up();
            camera.orientation = target.is_none().then_some(key.orientation);
            camera.target = target.map_or(key.target, |actor| {
                std::array::from_fn(|i| actor.position[i] + playback.target_offset[i])
            });
            playback.advance(track.duration_frames());
        }
        Ok(())
    }

    /// The newest live override takes precedence over the scene camera's fog.
    pub fn fog(&self) -> Option<&Fog> {
        self.fog_effects
            .values()
            .rev()
            .find(|effect| effect.operation.is_pending())
            .map(|effect| &effect.fog)
            .or_else(|| self.field_camera.as_ref()?.current().fog.as_ref())
    }
}

pub fn anchor() -> Actor {
    let position = [1., 0., 0.];
    Actor {
        visible: false,
        interaction_anchor: true,
        grounded: false,
        collidable: false,
        contact: crate::ActorContact::None,
        casts_shadow: false,
        autonomy: Some(crate::Autonomy::new(
            crate::Behavior::Stationary,
            0.,
            position,
        )),
        ..Actor::empty(position)
    }
}

/// Persistent orbit settings; eye/target positions and easing history are rebuilt.
#[derive(Debug, Clone, PartialEq, serde::Serialize, serde::Deserialize)]
#[serde(deny_unknown_fields)]
pub struct CameraSettings {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub fog: Option<Fog>,
    pub axes: [bool; 3],
    pub fixed_position: [f32; 3],
    pub angles: [f32; 3],
    pub offset: [f32; 3],
    pub distance: f32,
    pub fov_degrees: f32,
    pub position_bounds: [[f32; 2]; 3],
    pub target_bounds: [[f32; 2]; 3],
    pub position_rate: f32,
    pub target_rate: f32,
}
impl CameraSettings {
    pub fn validate(&self) -> Result<(), String> {
        if !self.fixed_position.iter().all(|v| v.is_finite())
            || self
                .fog
                .as_ref()
                .is_some_and(|fog| !fog.start.is_finite() || !fog.end.is_finite())
            || !self
                .angles
                .iter()
                .chain(&self.offset)
                .all(|v| v.is_finite())
            || !self.distance.is_finite()
            || !(1. ..=100_000.).contains(&self.distance)
            || !(1. ..179.).contains(&self.fov_degrees)
            || ![self.position_rate, self.target_rate]
                .iter()
                .all(|v| (1. ..=1000.).contains(v))
            || !self
                .position_bounds
                .iter()
                .chain(&self.target_bounds)
                .all(|b| b.iter().all(|v| v.is_finite()) && b[0] <= b[1])
        {
            return Err("invalid saved camera settings".into());
        }
        Ok(())
    }

    pub fn entry(self, actor: i32) -> Result<EntryCamera, String> {
        self.validate()?;
        Ok(EntryCamera {
            camera: FieldCamera {
                fog: self.fog,
                actor,
                axes: self.axes,
                position: self.fixed_position,
                follow: true,
                anchor_to_actor: true,
                angles: self.angles,
                offset: self.offset,
                distance: self.distance,
                fov_degrees: self.fov_degrees,
                position_bounds: self.position_bounds,
                target_bounds: self.target_bounds,
                ..Default::default()
            },
            position_rate: self.position_rate,
            target_rate: self.target_rate,
        })
    }
}

#[derive(Debug, Clone)]
pub struct FieldCamera {
    pub fog: Option<Fog>,
    pub actor: i32,
    pub offset: [f32; 3],
    pub follow: bool,
    pub anchor_to_actor: bool,
    pub axes: [bool; 3],
    pub angles: [f32; 3],
    pub distance: f32,
    pub fov_degrees: f32,
    pub position_bounds: [[f32; 2]; 3],
    pub target_bounds: [[f32; 2]; 3],
    pub position: [f32; 3],
    pub target: [f32; 3],
    anchor: [f32; 3],
    look_offset: [f32; 3],
}
impl Default for FieldCamera {
    fn default() -> Self {
        Self {
            fog: None,
            actor: 1,
            offset: [0.; 3],
            follow: false,
            anchor_to_actor: false,
            axes: [true; 3],
            angles: [0.; 3],
            distance: 1000.,
            fov_degrees: 27.,
            position_bounds: [[-100000., 100000.]; 3],
            target_bounds: [[-100000., 100000.]; 3],
            position: [0.; 3],
            target: [0.; 3],
            anchor: [0.; 3],
            look_offset: [0., 1000., 0.],
        }
    }
}

#[derive(Debug, Clone)]
pub struct EntryCamera {
    pub camera: FieldCamera,
    pub position_rate: f32,
    pub target_rate: f32,
}
impl EntryCamera {
    pub fn following(actor: i32) -> Self {
        Self {
            camera: FieldCamera {
                actor,
                follow: true,
                anchor_to_actor: true,
                angles: [322., 0., 42.],
                distance: 1890.,
                offset: [0., 0., 87.],
                position_bounds: [[-10000., 10000.]; 3],
                target_bounds: [[-10000., 10000.]; 3],
                ..Default::default()
            },
            position_rate: 8.,
            target_rate: 8.,
        }
    }
}

#[derive(Debug, Clone)]
pub struct CameraRig {
    pub shake: Shake,
    /// Presentation supplies its actual horizontal framing; scripts read the authored camera.
    pub view_aspect_ratio: f32,
    /// Some is an active path, preserving the existing camera state contract.
    pub motion: Option<MotionCamera>,
    /// Native path parameters survive deactivation but cannot drive the view.
    pub dormant_motion: Option<MotionCamera>,
    /// Native selector -1 edits the next field's entry camera, leaving this
    /// field's view live. This transient handoff is not part of a saved game.
    pub entry: Option<EntryCamera>,
    pub selected: usize,
    pub cameras: [FieldCamera; TEMPLATE_COUNT],
    pub position: [f32; 3],
    pub target: [f32; 3],
    pub up: [f32; 3],
    pub orientation: Option<[f32; 4]>,
    pub position_rate: f32,
    pub target_rate: f32,
    pub angles: [f32; 3],
    pub distance: f32,
    pub(crate) position_settled: bool,
    pub(crate) target_settled: bool,
}
impl Default for CameraRig {
    fn default() -> Self {
        Self {
            shake: Shake::default(),
            view_aspect_ratio: 4. / 3.,
            motion: None,
            dormant_motion: None,
            entry: None,
            selected: 0,
            cameras: std::array::from_fn(|_| FieldCamera::default()),
            position: [0.; 3],
            target: [0.; 3],
            up: [0., 0., 1.],
            orientation: None,
            position_rate: 1.,
            target_rate: 1.,
            angles: [0.; 3],
            distance: 1000.,
            position_settled: false,
            target_settled: false,
        }
    }
}
impl CameraRig {
    pub fn following(actor: i32) -> Self {
        let entry = EntryCamera::following(actor);
        Self {
            cameras: std::array::from_fn(|_| entry.camera.clone()),
            angles: entry.camera.angles,
            distance: entry.camera.distance,
            position_rate: entry.position_rate,
            target_rate: entry.target_rate,
            ..Default::default()
        }
    }

    /// Build the destination view, resolving the script's player selector against its leader.
    pub fn for_field_entry(controlled_actor: i32, entry: Option<EntryCamera>) -> Self {
        let mut rig = Self::following(controlled_actor);
        if let Some(mut entry) = entry {
            if entry.camera.actor == crate::CONTROLLED_ACTOR {
                entry.camera.actor = controlled_actor;
            }
            rig.angles = entry.camera.angles;
            rig.distance = entry.camera.distance;
            rig.position_rate = entry.position_rate;
            rig.target_rate = entry.target_rate;
            *rig.current_mut() = entry.camera;
        }
        rig
    }

    /// Rebuild a follow view immediately when entering a saved field. This uses
    /// the current player position without advancing scripts or presentation.
    pub fn snap_follow_view(&mut self, actors: &BTreeMap<i32, Actor>) {
        self.angles = self.current().angles;
        self.distance = self.current().distance;
        let rates = (self.position_rate, self.target_rate);
        (self.position_rate, self.target_rate) = (1., 1.);
        self.position_settled = true;
        self.target_settled = true;
        self.step(actors);
        (self.position_rate, self.target_rate) = rates;
    }
    pub fn settings(&self, actor: i32) -> Result<CameraSettings, String> {
        let camera = self.current();
        if self.motion.is_some()
            || !camera.follow
            || !camera.anchor_to_actor
            || camera.actor != actor
        {
            return Err("checkpoint requires the ordinary player-follow camera".into());
        }
        let settings = CameraSettings {
            fog: camera.fog.clone(),
            axes: camera.axes,
            fixed_position: std::array::from_fn(|i| {
                if camera.axes[i] {
                    0.
                } else {
                    camera.position[i]
                }
            }),
            angles: camera.angles,
            offset: camera.offset,
            distance: camera.distance,
            fov_degrees: camera.fov_degrees,
            position_bounds: camera.position_bounds,
            target_bounds: camera.target_bounds,
            position_rate: self.position_rate,
            target_rate: self.target_rate,
        };
        // A scripted orbit can be valid for playback but impossible to restore.
        settings.validate()?;
        Ok(settings)
    }
    pub fn current(&self) -> &FieldCamera {
        &self.cameras[self.selected]
    }
    pub fn current_mut(&mut self) -> &mut FieldCamera {
        &mut self.cameras[self.selected]
    }
    pub fn command_camera(&mut self) -> &mut FieldCamera {
        if let Some(entry) = &mut self.entry {
            &mut entry.camera
        } else {
            &mut self.cameras[self.selected]
        }
    }
    /// Set (mode 0) or translate (mode 1) the eye and rebuild a following orbit.
    pub(crate) fn set_eye(
        &mut self,
        mode: i32,
        position: [f32; 3],
        actors: &BTreeMap<i32, Actor>,
        controlled_actor: i32,
    ) {
        let editing_entry = self.entry.is_some();
        let camera = self.command_camera();
        match mode {
            0 => camera.position = position,
            1 => camera.position = std::array::from_fn(|i| camera.position[i] + position[i]),
            _ => {}
        }
        if camera.follow {
            let actor = if camera.actor == crate::CONTROLLED_ACTOR {
                controlled_actor
            } else {
                camera.actor
            };
            if let Some(actor) = actors.get(&actor) {
                camera.target = std::array::from_fn(|i| actor.position[i] + camera.offset[i]);
            }
            camera.look_offset = std::array::from_fn(|i| camera.target[i] - camera.position[i]);
            let [x, y, z] = camera.look_offset;
            camera.distance = (z * z + (x * x + y * y)).sqrt();
            let direction = if camera.distance == 0. {
                [0.; 3]
            } else {
                camera.look_offset.map(|value| value / camera.distance)
            };
            let pitch = direction[2].asin();
            camera.angles = [
                if pitch.is_finite() {
                    pitch.to_degrees().rem_euclid(360.)
                } else {
                    0.
                },
                0.,
                (direction[1].atan2(direction[0]).to_degrees() - 90.).rem_euclid(360.),
            ];
            if !editing_entry {
                let (angles, distance) = (camera.angles, camera.distance);
                self.angles = angles;
                self.distance = distance;
            }
        }
        self.position_settled = false;
        self.target_settled = false;
    }
    fn tracked_actor(&self) -> i32 {
        self.motion
            .as_ref()
            .map_or_else(|| self.cameras[self.selected].actor, |motion| motion.actor)
    }

    pub fn step(&mut self, actors: &BTreeMap<i32, Actor>) {
        self.step_position(
            actors
                .get(&self.tracked_actor())
                .map(|actor| actor.position),
        );
    }

    fn step_position(&mut self, position: Option<[f32; 3]>) {
        self.up = [0., 0., 1.];
        self.orientation = None;
        if let Some(motion) = &mut self.motion {
            (self.position, self.target) = motion.step(position);
            return;
        }
        (self.angles, self.distance) = self.next_orbit();
        let camera = &mut self.cameras[self.selected];
        if camera.follow
            && let Some(position) = position
        {
            camera.target = std::array::from_fn(|i| position[i] + camera.offset[i]);
            camera.look_offset = std::array::from_fn(|i| camera.target[i] - camera.position[i]);
            if camera.anchor_to_actor {
                camera.anchor = camera.target;
            }
        } else {
            // The source saves a direction and distance while following.
            // Keeping that vector directly preserves the authored view when
            // follow is disabled, without converting through Euler angles.
            camera.target = std::array::from_fn(|i| camera.position[i] + camera.look_offset[i]);
        }
        // Orbit rotation is Rz * Rx * Ry, applied to (0, -distance, 0).
        let [x, _, z] = self.angles.map(f32::to_radians);
        let orbit = [
            z.sin() * x.cos() * self.distance,
            -z.cos() * x.cos() * self.distance,
            -x.sin() * self.distance,
        ];
        for (i, amount) in orbit.into_iter().enumerate() {
            if camera.axes[i] {
                camera.position[i] = camera.anchor[i] + amount;
            }
            // Bounds can be configured one side at a time during initialization.
            camera.position[i] = camera.position[i]
                .max(camera.position_bounds[i][0])
                .min(camera.position_bounds[i][1]);
            camera.target[i] = camera.target[i]
                .max(camera.target_bounds[i][0])
                .min(camera.target_bounds[i][1]);
        }
        approach(
            &mut self.position,
            camera.position,
            self.position_rate,
            &mut self.position_settled,
        );
        approach(
            &mut self.target,
            camera.target,
            self.target_rate,
            &mut self.target_settled,
        );
    }
    fn next_orbit(&self) -> ([f32; 3], f32) {
        let camera = self.current();
        let rate = self.position_rate.max(1.);
        let angles = std::array::from_fn(|i| {
            let delta = (camera.angles[i] - self.angles[i] + 180.).rem_euclid(360.) - 180.;
            (self.angles[i] + delta.trunc() / rate).rem_euclid(360.)
        });
        (
            angles,
            self.distance + (camera.distance - self.distance) / rate,
        )
    }
    /// Unlike scenario waits on individual camera channels, a typed wait
    /// follows the source currently driving the view.
    pub(crate) fn view_settled(&self, track: Option<&crate::CameraTrack>) -> bool {
        if let Some(path) = &self.motion {
            return path.settled(symphonia_constants::WaitCondition::CameraPathComplete.raw());
        }
        if let Some(track) = track {
            return !track.playing || track.rate <= 0. || track.finished();
        }
        // The eye may have caught up with an intermediate orbit. Use the same
        // rounded step as playback so a sub-degree remainder cannot strand a wait.
        let (angles, distance) = self.next_orbit();
        self.settled()
            && angles[0] == self.angles[0]
            && angles[2] == self.angles[2]
            && (distance == self.distance || (self.current().distance - self.distance).abs() < 1.)
    }
    pub fn settled(&self) -> bool {
        self.position_settled && self.target_settled
    }
    pub fn fov_degrees(&self) -> f32 {
        self.motion
            .as_ref()
            .map_or(self.current().fov_degrees, |m| m.fov.value as f32)
    }
    /// Padded authored framing keeps nearby actors animating as they enter view.
    /// This uses game coordinates, independent of output resolution.
    pub(crate) fn animates(&self, position: [f32; 3]) -> bool {
        let Some([x, y, z]) = self.project(position) else {
            return true;
        };
        if !(0.2..=1.).contains(&z) {
            return false;
        }
        let extra_width = self.horizontal_padding();
        if z > 0.85 {
            (-64. - extra_width..=704. + extra_width).contains(&x) && (-32. ..=640.).contains(&y)
        } else {
            (-640. - extra_width..=1280. + extra_width).contains(&x)
                && (-640. ..=1280.).contains(&y)
        }
    }

    pub(crate) fn enemy_active(&self, position: [f32; 3]) -> bool {
        let Some([x, y, _]) = self.project(position) else {
            return true;
        };
        let margin = resonance_content::WIDTH as f32;
        let extra_width = self.horizontal_padding();
        (-margin - extra_width..=2. * margin + extra_width).contains(&x)
            && (-margin..=2. * margin).contains(&y)
    }

    fn horizontal_padding(&self) -> f32 {
        use resonance_content::{HEIGHT, WIDTH};
        (HEIGHT as f32 * self.view_aspect_ratio - WIDTH as f32).max(0.) * 0.5
    }

    fn project(&self, position: [f32; 3]) -> Option<[f32; 3]> {
        use resonance_content::{HEIGHT, SCENE_HEIGHT, WIDTH};
        const NEAR: f32 = 100.;
        const FAR: f32 = 40000.;
        let dot = |a: [f32; 3], b: [f32; 3]| a.into_iter().zip(b).map(|(a, b)| a * b).sum::<f32>();
        let (forward, right, up) = if let Some(rotation) = self.orientation {
            let matrix = resonance_content::animation::Transform {
                rotation,
                ..Default::default()
            }
            .matrix();
            (
                std::array::from_fn(|i| -matrix[2][i]),
                std::array::from_fn(|i| matrix[0][i]),
                std::array::from_fn(|i| matrix[1][i]),
            )
        } else {
            let cross = |a: [f32; 3], b: [f32; 3]| {
                [
                    a[1] * b[2] - a[2] * b[1],
                    a[2] * b[0] - a[0] * b[2],
                    a[0] * b[1] - a[1] * b[0],
                ]
            };
            let normalize = |v: [f32; 3]| {
                let length = dot(v, v).sqrt();
                (length > 0.).then(|| v.map(|x| x / length))
            };
            let forward = normalize(std::array::from_fn(|i| self.target[i] - self.position[i]))?;
            let right = normalize(cross(forward, self.up))?;
            (forward, right, cross(right, forward))
        };
        let offset = std::array::from_fn(|i| position[i] - self.position[i]);
        let depth = dot(offset, forward);
        let z = FAR / (FAR - NEAR) * (1. - NEAR / depth);
        let scale = 1. / (self.fov_degrees().to_radians() * 0.5).tan() / depth;
        let x = WIDTH as f32 * 0.5 + dot(offset, right) * scale * HEIGHT as f32 * 0.5;
        let y = SCENE_HEIGHT as f32 * 0.5 * (1. - dot(offset, up) * scale);
        Some([x, y, z])
    }
    pub(crate) fn path_parameters(&mut self) -> &mut MotionCamera {
        match &mut self.motion {
            Some(path) => path,
            None => self
                .dormant_motion
                .get_or_insert_with(MotionCamera::dormant),
        }
    }
    pub(crate) fn stop_path(&mut self) {
        if let Some(path) = self.motion.take() {
            self.dormant_motion = Some(path);
        }
    }
    pub fn start_path(&mut self) {
        self.dormant_motion = None;
        self.motion = Some(MotionCamera {
            mode: 0,
            actor: self.current().actor,
            position: Tween::new(self.position),
            offset: Tween::new(self.current().offset),
            angles: Tween::new([1., 0., 0.]),
            fov: FovTween::new(self.current().fov_degrees),
            target: self.target,
        });
    }
}
fn approach(current: &mut [f32; 3], target: [f32; 3], rate: f32, settled: &mut bool) {
    let delta: [f32; 3] = std::array::from_fn(|i| target[i] - current[i]);
    let distance = delta.iter().map(|v| v * v).sum::<f32>().sqrt();
    // Once a transition reaches its target, follow subsequent actor movement
    // directly until another camera command starts a transition.
    *settled |= distance < 1.;
    if distance == 0. {
        return;
    }
    let mut step = distance / if *settled { 1. } else { rate.max(1.) };
    if !*settled && distance > 0.5 {
        step = step.max(0.5);
    }
    for i in 0..3 {
        current[i] += delta[i] / distance * step;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn padded_view_keeps_edge_animations_and_rejects_clipped_depths() {
        let rig = CameraRig {
            position: [0.; 3],
            target: [0., 1000., 0.],
            ..Default::default()
        };
        assert!(rig.animates([0., 1000., 0.]));
        assert!(rig.animates([350., 1000., 0.]));
        assert!(!rig.animates([400., 1000., 0.]));
        assert!(!rig.animates([0., -1000., 0.]));
        assert!(!rig.animates([0., 100., 0.]));
        assert!(!rig.animates([0., 50000., 0.]));
        let wide = CameraRig {
            view_aspect_ratio: 16. / 9.,
            ..rig
        };
        assert!(wide.animates([400., 1000., 0.]));
        assert!(!wide.animates([600., 1000., 0.]));
        let authored = CameraRig {
            orientation: Some([0., 0., 0., 1.]),
            ..wide
        };
        assert!(authored.animates([0., 0., -1000.]));
        assert!(!authored.animates([0., 0., 1000.]));
    }

    #[test]
    fn switching_camera_slots_keeps_the_orbit_with_its_actor() {
        let actor = 2;
        let mut actors = [(actor, Actor::new(2, [1000., 2000., 300.]))].into();
        let mut rig = CameraRig::following(actor);
        assert_eq!(rig.cameras.len(), 8);
        assert!(anchor().resource.is_none());
        for slot in 0..rig.cameras.len() {
            rig.selected = slot;
            rig.snap_follow_view(&actors);
            let (eye, target) = (rig.position, rig.target);
            actors.get_mut(&actor).unwrap().position[0] += 100.;
            rig.snap_follow_view(&actors);
            assert!((rig.position[0] - eye[0] - 100.).abs() < 0.001);
            assert!((rig.target[0] - target[0] - 100.).abs() < 0.001);
        }
    }

    #[test]
    fn field_entry_follows_the_destination_leader_or_the_explicit_actor() {
        let actors = [
            (2, Actor::new(2, [100., 200., 300.])),
            (20, Actor::new(20, [400., 500., 600.])),
        ]
        .into();
        for (selector, target) in [
            (crate::CONTROLLED_ACTOR, [100., 200., 387.]),
            (20, [400., 500., 687.]),
        ] {
            let mut rig = CameraRig::for_field_entry(2, Some(EntryCamera::following(selector)));
            rig.snap_follow_view(&actors);
            assert_eq!(rig.target, target);
        }
    }

    #[test]
    fn eye_commands_rebuild_follow_orbit_and_isolate_entry_settings() {
        let actors = [(1, Actor::new(1, [100., 200., 300.]))].into();
        let mut rig = CameraRig::default();
        rig.current_mut().follow = true;
        rig.current_mut().anchor_to_actor = true;
        rig.set_eye(0, [100., -800., 300.], &actors, 1);
        assert_eq!(rig.angles, [0.; 3]);
        assert_eq!(rig.distance, 1000.);
        rig.step(&actors);
        assert_eq!(rig.position, [100., -800., 300.]);
        assert_eq!(rig.target, [100., 200., 300.]);
        rig.set_eye(1, [0., 0., 1000.], &actors, 1);
        assert!((rig.angles[0] - 315.).abs() < 0.0001);
        let live = (rig.position, rig.angles, rig.distance);
        rig.entry = Some(EntryCamera::following(crate::CONTROLLED_ACTOR));
        rig.set_eye(0, [100., -800., 387.], &actors, 1);
        let entry = &rig.entry.as_ref().unwrap().camera;
        assert_eq!(entry.actor, crate::CONTROLLED_ACTOR);
        assert_eq!(entry.position, [100., -800., 387.]);
        assert_eq!(entry.angles, [0.; 3]);
        assert_eq!(entry.distance, 1000.);
        assert_eq!((rig.position, rig.angles, rig.distance), live);
    }

    #[test]
    fn checkpoint_rebuilds_follow_view_with_locked_axes() {
        let player = Actor::new(1, [1100., 567., 0.]);
        let mut camera = FieldCamera {
            follow: true,
            anchor_to_actor: true,
            axes: [true, true, false],
            position: [999., 888., 186.],
            angles: [354., 0., 359.],
            offset: [0., 0., 87.],
            distance: 954.,
            ..Default::default()
        };
        camera.target_bounds[1] = [-329.; 2];
        let mut original = CameraRig {
            angles: camera.angles,
            distance: camera.distance,
            position_rate: 8.,
            target_rate: 8.,
            ..Default::default()
        };
        *original.current_mut() = camera;
        let actors = [(1, player)].into();
        for _ in 0..240 {
            original.step(&actors);
        }
        let settings = original.settings(1).unwrap();
        assert_eq!(settings.fixed_position, [0., 0., 186.]);
        let entry = settings.clone().entry(1).unwrap();
        let mut restored = CameraRig {
            angles: entry.camera.angles,
            distance: entry.camera.distance,
            position_rate: entry.position_rate,
            target_rate: entry.target_rate,
            ..Default::default()
        };
        *restored.current_mut() = entry.camera;
        assert_ne!(restored.position, original.position);
        restored.snap_follow_view(&actors);
        assert_eq!(restored.position, original.position);
        assert_eq!(restored.target, original.target);
        assert_eq!(restored.settings(1).unwrap(), settings);
        restored.position_rate = 1001.;
        assert!(restored.settings(1).is_err());
        restored.position_rate = settings.position_rate;
        restored.start_path();
        assert!(restored.settings(1).is_err());
        let mut invalid = settings;
        invalid.target_bounds[0] = [10., -10.];
        assert!(invalid.entry(1).is_err());
    }
}
