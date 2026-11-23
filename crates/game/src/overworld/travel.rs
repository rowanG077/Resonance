//! Player travel and mount lifetime, independent of scene and audio ownership.
use super::{Position, Rules, collision};
use anyhow::{Result, ensure};
use collision::Mode;
pub use resonance_content::overworld::{Mount, TravelState as State};
use resonance_content::overworld::{MovementParameters, TerrainSurface};
use std::{
    collections::BTreeSet,
    f32::consts::{FRAC_PI_2, PI, TAU},
    sync::Arc,
};
use symphonia_constants::StoryFlag;

/// All riding modes use the longer view and enemy detection distances.
pub fn uses_long_range(mount: Mount) -> bool {
    mount != Mount::Foot
}

pub fn is_airborne(mount: Mount) -> bool {
    mount == Mount::Rheairds
}

const ENEMY_RADII: [f32; 2] = [700., 1000.];

pub(super) fn ground_mode(mount: Mount) -> Mode {
    if mount == Mount::Ship {
        Mode::Ship
    } else {
        Mode::Ground
    }
}

pub(super) fn stick_divisor(mount: Mount, p: &MovementParameters) -> f32 {
    if uses_long_range(mount) {
        p.mounted_stick_divisor
    } else {
        p.foot_stick_divisor
    }
}

#[derive(Debug, Default, Clone, Copy, PartialEq)]
pub struct Input {
    /// Camera-relative right/forward, normalized to [-1,1]. In vehicles these
    /// are steering/pitch; forward propulsion belongs to throttle.
    pub stick: [f32; 2],
    /// Limit on-foot travel to walking; ordinary full input runs by default.
    pub walk: bool,
    /// Right stick: direct vehicle travel, or camera rotation on foot.
    pub secondary: [f32; 2],
    pub throttle: bool,
    pub toggle_noishe: bool,
    /// Call Rheairds/ship or request landing/disembarkation (B).
    pub vehicle: bool,
    /// Shoulder controls rotate the camera on foot and steer a vehicle when
    /// the primary stick is centered horizontally.
    pub rotate_camera: f32,
    /// Holding both shoulders returns the camera to north.
    pub recenter_camera: bool,
    pub toggle_perspective: bool,
    pub cycle_map: bool,
}
impl Input {
    fn camera_input(self, maximum: f32) -> f32 {
        // Round each axis down in steps of 1/72. The 80-unit input bias
        // offsets part of the 128-unit dead zone, leaving 48 to remove
        // before halving the remaining travel.
        let [x, y] = self.secondary.map(|axis| {
            let scaled = (axis * 72.).floor() * (maximum * 2. + 48.) / 72.;
            scaled.signum() * ((scaled.abs() - 48.).max(0.) / 2.).trunc()
        });
        // The left shoulder supplies X only when centered. The right
        // shoulder is checked after X, and only when Y is centered.
        if self.rotate_camera > 0. && y == 0. {
            maximum
        } else if self.rotate_camera < 0. && x == 0. {
            -maximum
        } else {
            x
        }
    }

    pub(super) fn validate(self) -> Result<()> {
        ensure!(
            self.stick
                .into_iter()
                .chain(self.secondary)
                .chain([self.rotate_camera])
                .all(|v| v.is_finite() && (-1.0..=1.0).contains(&v)),
            "invalid world travel input"
        );
        Ok(())
    }
}

pub struct Context<'a> {
    pub event_flags: &'a BTreeSet<u16>,
    pub rheairds_owned: bool,
    /// World events and landmark contacts can veto a landing before descent.
    pub landing_clear: bool,
}

impl Context<'_> {
    fn can_fly(&self) -> bool {
        self.rheairds_owned
            && self
                .event_flags
                .contains(&StoryFlag::RheairdsAvailable.raw())
    }

    fn can_ride(&self, state: &State, rules: &Rules) -> bool {
        rules.noishe_available(state.world, state.position, self.event_flags)
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ShipAction {
    Embark,
    Disembark,
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Cue {
    Denied,
    Barrier {
        position: Position,
        heading: f32,
    },
    /// Play the party leader's mounting/dismounting clip. Completion is tied to
    /// this token, so an old clip cannot unlock a subsequent transition.
    Animation {
        token: u64,
        mounting: bool,
    },
    Started {
        from: Mount,
        to: Mount,
    },
    Finished(Mount),
}

// The target is always state.mount. Only a Noishe animation has a completion token.
#[derive(Debug, Clone, Copy)]
enum Phase {
    Noishe(Option<u64>),
    Flight,
    /// Sea endpoint and animation frame. A disembarking rider is already on land.
    Ship(Position, u8),
}

/// All clocks advance on the ordinary simulation cadence. Menus/battle suspend
/// this owner; rendering observes it without moving the player or ending waits.
#[derive(Clone)]
pub struct Travel {
    state: State,
    parameters: Arc<MovementParameters>,
    transition: Option<(Mount, Phase)>,
    next_animation: u64,
    camera_distance: f32,
    enemy_radius: f32,
    camera_turn_input: f32,
    recentering: bool,
    shoulders_locked: bool,
    map_opacity: [u8; 2],
    speed: f32,
    vehicle_speed: f32,
    turn: f32,
    pitch: f32,
    surface: Option<TerrainSurface>,
    slope: [f32; 3],
}
// Read-only motion values stay on the controller; rendering never owns
// another copy that must be synchronized after a collision or mount change.
macro_rules! readings {
    ($($(#[$doc:meta])* $field:ident: $ty:ty,)+) => {
        $($(#[$doc])* pub fn $field(&self) -> $ty { self.$field })+
    };
}
impl Travel {
    pub fn new(state: State, parameters: Arc<MovementParameters>) -> Result<Self> {
        parameters.validate()?;
        state.validate_shape()?;
        let range = usize::from(uses_long_range(state.mount));
        let camera_distance = parameters
            .camera_distances
            .for_view(state.alternate_perspective)[range];
        Ok(Self {
            map_opacity: state.map_display.opacity(),
            enemy_radius: ENEMY_RADII[range],
            state,
            parameters,
            transition: None,
            next_animation: 1,
            camera_distance,
            camera_turn_input: 0.,
            recentering: false,
            shoulders_locked: false,
            speed: 0.,
            vehicle_speed: 0.,
            turn: 0.,
            pitch: 0.,
            surface: None,
            slope: [0.; 3],
        })
    }
    pub fn state(&self) -> &State {
        &self.state
    }
    readings! {
        /// Current camera steering in controller units, shared with the compass.
        camera_turn_input: f32,
        camera_distance: f32,
        speed: f32,
        pitch: f32,
        surface: Option<TerrainSurface>,
        slope: [f32; 3],
        map_opacity: [u8; 2],
    }
    pub(super) fn clear_flight_obstacle(&mut self, floor: f32) -> Result<()> {
        let state = &mut self.state;
        let delta = floor - state.position.map()[2];
        state.position = state.position.translated([0., 0., delta])?;
        if self.transition.is_none() {
            state.altitude = state.altitude.max(floor + self.parameters.flight_clearance);
        }
        Ok(())
    }
    pub(super) fn reject_displacement(&mut self, previous: Position) {
        self.stop();
        self.state.position = previous;
        if !is_airborne(self.state.mount) {
            self.state.altitude = previous.map()[2];
        }
    }
    pub(super) fn stop(&mut self) {
        self.speed = 0.;
        self.vehicle_speed = 0.;
    }
    pub fn player_has_control(&self) -> bool {
        self.transition.is_none()
    }
    pub fn bank(&self) -> f32 {
        self.turn
    }

    pub fn ship_action(
        &self,
        context: &Context<'_>,
        rules: &Rules,
    ) -> Option<(ShipAction, Position)> {
        if !self.player_has_control()
            || !context
                .event_flags
                .contains(&StoryFlag::ElementalCargoAvailable.raw())
        {
            return None;
        }
        let position = self.state.position;
        Some(match self.state.mount {
            Mount::Ship => (
                ShipAction::Disembark,
                rules.disembark_destination(position)?,
            ),
            Mount::Foot | Mount::Noishe if !context.can_fly() => (
                ShipAction::Embark,
                rules.embark_destination(position, self.surface)?,
            ),
            _ => return None,
        })
    }
    /// World symbols fade across the last 255 units of the visible radius,
    /// independently of their 1,400-unit simulation lifetime.
    pub fn enemy_opacity(&self, position: Position) -> u8 {
        if !matches!(self.state.mount, Mount::Foot | Mount::Noishe) {
            return 0;
        }
        let distance = self.state.position.distance_to(position);
        if distance >= self.enemy_radius {
            return 0;
        }
        // Quantize distance before subtraction so the last visible unit has alpha one.
        (self.enemy_radius - distance.trunc()).clamp(0., 255.) as u8
    }
    pub fn within_ground_shadow_range(&self, position: Position) -> bool {
        self.state.position.distance_to(position) < self.enemy_radius - f32::from(u8::MAX)
    }
    pub fn displayed_mount(&self) -> Mount {
        match (self.state.mount, self.transition) {
            // A short dismount clip can finish before the camera reaches foot distance.
            (Mount::Foot, Some((_, Phase::Noishe(None)))) => Mount::Foot,
            (Mount::Foot, Some((from, _))) => from,
            _ => self.state.mount,
        }
    }
    /// Boarding grows the ship at the sea endpoint while the player waits on
    /// land. Disembarking leaves it there to shrink after the player returns.
    pub fn ship_pose(&self) -> Option<(Position, f32)> {
        let aboard = self.state.mount == Mount::Ship;
        if let Some((_, Phase::Ship(anchorage, ticks))) = self.transition {
            let frame = if aboard { ticks } else { 30 - ticks };
            Some((anchorage, 0.6 * (f32::from(frame) / 30.)))
        } else {
            aboard.then_some((self.state.position, 0.6))
        }
    }
    pub fn speed_fraction(&self) -> f32 {
        let multiplier = match self.displayed_mount() {
            Mount::Rheairds => self.parameters.flight_speed_multiplier,
            Mount::Ship => self.parameters.ship_speed_multiplier,
            _ => 1.,
        };
        let maximum = multiplier * self.parameters.stick_maximum
            / stick_divisor(self.state.mount, &self.parameters);
        (self.speed / maximum).clamp(0., 1.)
    }
    pub fn checkpoint(&self) -> Result<State> {
        ensure!(
            self.transition.is_none(),
            "cannot save during a mount transition"
        );
        Ok(self.state.clone())
    }
    pub fn finish_animation(&mut self, token: u64) -> bool {
        if let Some((_, Phase::Noishe(animation))) = &mut self.transition
            && *animation == Some(token)
        {
            *animation = None;
            return true;
        }
        false
    }

    /// Failed terrain preparation or invalid input never partly changes travel.
    pub fn step(
        &mut self,
        input: Input,
        context: &Context<'_>,
        terrain: &collision::Terrain,
        rules: &Rules,
    ) -> Result<Vec<Cue>> {
        input.validate()?;
        let query = terrain.query(self.state.position, self.parameters.collision.radius)?;
        let mut candidate = self.clone();
        let cues = candidate.advance(input, context, &query, rules)?;
        *self = candidate;
        Ok(cues)
    }

    fn advance(
        &mut self,
        input: Input,
        context: &Context<'_>,
        query: &collision::Query<'_>,
        rules: &Rules,
    ) -> Result<Vec<Cue>> {
        let mut cues = Vec::new();
        let mode = ground_mode(self.state.mount);
        self.surface = query.surface(mode).map(|s| s.kind);
        let mut forced_dismount = false;
        if self.transition.is_none() {
            if input.toggle_perspective {
                self.state.alternate_perspective = !self.state.alternate_perspective;
            }
            if input.cycle_map {
                self.state.map_display = self.state.map_display.next();
            }
            if input.vehicle {
                self.vehicle_action(context, rules, query, &mut cues)?;
            }
            if input.toggle_noishe && self.transition.is_none() {
                match self.state.mount {
                    Mount::Noishe => self.begin(Mount::Foot, Phase::Noishe(None), &mut cues)?,
                    Mount::Foot if context.can_ride(&self.state, rules) => {
                        self.begin(Mount::Noishe, Phase::Noishe(None), &mut cues)?;
                    }
                    Mount::Foot => cues.push(Cue::Denied),
                    _ => {}
                }
            }
            // Check before movement so crossing into a locked region starts
            // dismounting on the following update.
            forced_dismount = self.transition.is_none()
                && self.state.mount == Mount::Noishe
                && !context.can_ride(&self.state, rules);
        }
        if self.transition.is_some() {
            self.step_mount_transition(&mut cues);
            return Ok(cues);
        }
        self.update_visibility(uses_long_range(self.state.mount) && !forced_dismount);

        if !forced_dismount {
            self.zoom();
        }
        let p = &self.parameters;
        // A two-shoulder press starts a turn that finishes even on release.
        // Ignore a remaining shoulder until both buttons have been released.
        self.recentering |= input.recenter_camera;
        self.shoulders_locked =
            input.recenter_camera || (self.shoulders_locked && input.rotate_camera != 0.);
        let camera_input = if matches!(self.state.mount, Mount::Foot | Mount::Noishe) {
            let [x, y] = input.stick;
            self.speed =
                (x.hypot(y).min(1.) * p.stick_maximum) / stick_divisor(self.state.mount, p);
            if input.walk && self.state.mount == Mount::Foot {
                self.speed = self.speed.min(resonance_events::stride::MAXIMUM_WALK_SPEED);
            }
            if self.speed > 0. {
                self.state.heading = (x.atan2(-y) - self.state.camera_yaw).rem_euclid(TAU);
            }
            if self.shoulders_locked {
                0.
            } else {
                input.camera_input(p.camera_input_maximum)
            }
        } else {
            self.state.heading = (PI - self.state.camera_yaw).rem_euclid(TAU);
            self.vehicle_motion(input);
            self.turn.trunc()
        };
        let motion = query.motion(self.speed, self.state.heading, mode)?;
        let mut delta = motion.delta;
        self.slope = motion.slope;
        if is_airborne(self.state.mount) {
            // Flight retains the ground query for landing, but ignores horizontal
            // ground rejection. Height is displayed from the separate altitude.
            let [x, z] = collision::radial(self.speed, self.state.heading);
            delta = [x, -z, delta[2]];
            self.surface = motion.surface;
        } else if let Some(surface) = motion.surface {
            self.surface = Some(surface);
        }
        self.state.position = self.state.position.translated(delta)?;
        self.camera_turn_input = camera_input;
        let yaw = &mut self.state.camera_yaw;
        if self.recentering {
            let north = if *yaw < PI { 0. } else { TAU };
            *yaw = approach(*yaw, north, self.parameters.camera_recenter_step).rem_euclid(TAU);
            self.recentering = *yaw != 0.;
        }
        if !self.recentering {
            // Only positive turns are capped at one degree per update.
            let degrees = (camera_input * self.parameters.camera_turn_degrees).min(1.);
            *yaw = (*yaw + degrees.to_radians()).rem_euclid(TAU);
        }
        if !is_airborne(self.state.mount) {
            self.state.altitude = self.state.position.map()[2];
        }
        if forced_dismount {
            // Apply this update's selected Noishe motion once, then stop and
            // use the ordinary dismount animation and zoom.
            self.begin(Mount::Foot, Phase::Noishe(None), &mut cues)?;
            self.advance_transition(&mut cues);
        }
        Ok(cues)
    }

    fn vehicle_action(
        &mut self,
        context: &Context<'_>,
        rules: &Rules,
        query: &collision::Query<'_>,
        cues: &mut Vec<Cue>,
    ) -> Result<()> {
        let state = &self.state;
        let (target, phase) = match state.mount {
            Mount::Rheairds
                if context.landing_clear
                    && rules.can_land(state.world, self.surface)
                    && query.has_clearance(Mode::Ground) =>
            {
                // Descent ends on terrain, not the elevated flight floor.
                let floor = query.motion(0., state.heading, Mode::Ground)?;
                self.state.position = state.position.translated([0., 0., floor.delta[2]])?;
                (Mount::Foot, Phase::Flight)
            }
            Mount::Foot | Mount::Noishe if context.can_fly() => {
                self.state.altitude = state.position.map()[2];
                (Mount::Rheairds, Phase::Flight)
            }
            _ => {
                let Some((action, destination)) = self.ship_action(context, rules) else {
                    cues.push(Cue::Denied);
                    return Ok(());
                };
                match action {
                    ShipAction::Embark => (Mount::Ship, Phase::Ship(destination, 0)),
                    ShipAction::Disembark => {
                        // Return to land immediately; the ship shrinks at its anchorage.
                        let anchorage = state.position;
                        self.state.position = destination;
                        self.state.altitude = destination.map()[2];
                        (Mount::Foot, Phase::Ship(anchorage, 0))
                    }
                }
            }
        };
        self.begin(target, phase, cues)
    }

    pub(super) fn dismount_at_field(
        &mut self,
        landing_requested: bool,
        terrain: &collision::Terrain,
        cues: &mut Vec<Cue>,
    ) -> Result<bool> {
        let phase = match self.state.mount {
            Mount::Noishe => Phase::Noishe(None),
            Mount::Rheairds if landing_requested => {
                let position = self.state.position;
                let query = terrain.query(position, self.parameters.collision.radius)?;
                // Field entry can interrupt descent above a slope or a flight obstacle.
                // Keep the foot return pose on the surface directly below the rider.
                let height = query
                    .surface(Mode::Ground)
                    .map_or_else(|| query.flight_floor(), |surface| surface.height);
                let [x, z, _] = position.map();
                self.state.position = Position::from_map([x, z, height])?;
                Phase::Flight
            }
            _ => return Ok(false),
        };
        self.begin(Mount::Foot, phase, cues)?;
        Ok(true)
    }

    fn begin(&mut self, target: Mount, mut phase: Phase, cues: &mut Vec<Cue>) -> Result<()> {
        if let Phase::Noishe(animation) = &mut phase {
            let token = self.next_animation;
            self.next_animation = token
                .checked_add(1)
                .ok_or_else(|| anyhow::anyhow!("world animation token overflow"))?;
            cues.push(Cue::Animation {
                token,
                mounting: target == Mount::Noishe,
            });
            *animation = Some(token);
        }
        let from = std::mem::replace(&mut self.state.mount, target);
        cues.push(Cue::Started { from, to: target });
        self.transition = Some((from, phase));
        self.stop();
        self.turn = 0.;
        self.pitch = 0.;
        Ok(())
    }

    fn zoom(&mut self) -> bool {
        let p = &self.parameters;
        let distances = p
            .camera_distances
            .for_view(self.state.alternate_perspective);
        let goal = distances[usize::from(uses_long_range(self.state.mount))];
        let step = (distances[1] - distances[0]) / p.zoom_transition_ticks;
        self.camera_distance = approach(self.camera_distance, goal, step);
        self.camera_distance == goal
    }

    fn update_visibility(&mut self, long_range: bool) {
        // Mount visibility advances independently of camera perspective changes.
        self.enemy_radius = approach(
            self.enemy_radius,
            ENEMY_RADII[usize::from(long_range)],
            (ENEMY_RADII[1] - ENEMY_RADII[0]) / self.parameters.zoom_transition_ticks,
        );
        for (alpha, goal) in self
            .map_opacity
            .iter_mut()
            .zip(self.state.map_display.opacity())
        {
            *alpha = if *alpha < goal {
                alpha.saturating_add(16).min(goal)
            } else {
                alpha.saturating_sub(16).max(goal)
            };
        }
    }

    pub(super) fn step_mount_transition(&mut self, cues: &mut Vec<Cue>) {
        self.camera_turn_input = 0.;
        self.speed = 0.;
        self.update_visibility(uses_long_range(self.state.mount));
        self.advance_transition(cues);
    }

    fn advance_transition(&mut self, cues: &mut Vec<Cue>) {
        let (from, mut phase) = self.transition.take().expect("active transition");
        let zoomed = uses_long_range(from) == uses_long_range(self.state.mount) || self.zoom();
        let done = match &mut phase {
            Phase::Noishe(animation) => animation.is_none(),
            Phase::Flight => self.lift(),
            Phase::Ship(anchorage, ticks) => {
                *ticks = (*ticks + 1).min(30);
                if *ticks == 30 && self.state.mount == Mount::Ship {
                    self.state.position = *anchorage;
                    self.state.altitude = anchorage.map()[2];
                }
                *ticks == 30
            }
        };
        if done && zoomed {
            cues.push(Cue::Finished(self.state.mount));
        } else {
            self.transition = Some((from, phase));
        }
    }

    fn lift(&mut self) -> bool {
        let p = &self.parameters;
        let ground = self.state.position.map()[2];
        let height = self.state.altitude - ground;
        let eased = |angle: f32| {
            (p.lift_step * (angle * height / p.flight_clearance).sin()).max(p.minimum_lift_step)
        };
        if is_airborne(self.state.mount) {
            let top = ground + p.flight_clearance;
            self.state.altitude = (self.state.altitude + eased(PI)).min(top);
            self.state.altitude == top
        } else {
            let step = if height < p.descent_easing_height {
                eased(FRAC_PI_2)
            } else {
                p.lift_step
            };
            self.state.altitude = (self.state.altitude - step).max(ground);
            self.state.altitude == ground
        }
    }

    fn vehicle_motion(&mut self, input: Input) {
        let p = &self.parameters;
        let flying = self.state.mount == Mount::Rheairds;
        let (multiplier, drag, ticks, turn_step) = if flying {
            (
                p.flight_speed_multiplier,
                self.turn / p.flight_bank_divisor,
                p.flight_acceleration_ticks,
                p.flight_turn_step,
            )
        } else {
            (
                p.ship_speed_multiplier,
                self.turn * p.altitude_per_pitch,
                p.ship_acceleration_ticks,
                p.ship_turn_step,
            )
        };
        let straight_maximum = multiplier * (p.stick_maximum / stick_divisor(self.state.mount, p));
        let maximum = straight_maximum - drag.abs();
        let acceleration = maximum / ticks;
        self.vehicle_speed = if input.throttle {
            (self.vehicle_speed + acceleration).min(maximum)
        } else {
            (self.vehicle_speed - acceleration).max(0.)
        };
        self.speed = 0.;
        let steering = if input.stick[0] == 0. && !self.shoulders_locked {
            input.rotate_camera
        } else {
            input.stick[0]
        };
        let axis = |value: f32, limit| {
            if value == 0. {
                0.
            } else {
                value.signum() * limit
            }
        };
        self.turn = approach(self.turn, axis(steering, p.turn_limit), turn_step);
        if flying {
            let goal = axis(input.stick[1], p.pitch_limit);
            self.pitch = approach(self.pitch, goal, p.pitch_step);
            self.state.altitude -= self.pitch.trunc() * p.altitude_per_pitch;
            let floor = self.state.position.map()[2] + p.flight_clearance;
            self.state.altitude = self.state.altitude.min(p.maximum_altitude).max(floor);
        }
        // Ships use only the fore/aft axis. Preserve their exact cardinal
        // headings instead of deriving them from rounded controller angles.
        let [x, y] = input.secondary;
        let x = if flying { x } else { 0. };
        if x != 0. || y != 0. {
            let heading = if flying {
                x.atan2(-y)
            } else if y > 0. {
                PI
            } else {
                0.
            };
            self.state.heading = (heading - self.state.camera_yaw).rem_euclid(TAU);
            let magnitude = if flying { x.hypot(y) } else { y.abs() };
            let direct = magnitude * p.stick_maximum / p.direct_vehicle_stick_divisor;
            self.speed = direct.min(straight_maximum);
        }
        // Controller polling writes direct movement first. The inertial update
        // then replaces its speed while propulsion is still nonzero.
        if self.vehicle_speed != 0. {
            self.speed = self.vehicle_speed;
        }
    }
}

fn approach(current: f32, target: f32, step: f32) -> f32 {
    if current < target {
        (current + step).min(target)
    } else {
        (current - step).max(target)
    }
}

#[cfg(test)]
pub(super) mod tests;
