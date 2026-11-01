//! Player travel and mount lifetime, independent of scene and audio ownership.
use super::{Position, Rules, collision};
use anyhow::{Result, ensure};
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

#[derive(Debug, Clone)]
enum Phase {
    Noishe,
    Flight,
    Ship {
        destination: Position,
        anchorage: Position,
        ticks: u8,
    },
}
#[derive(Debug, Clone)]
struct Transition {
    from: Mount,
    phase: Phase,
    animation: Option<u64>,
    zoom_done: bool,
    phase_done: bool,
}

/// All clocks advance on the ordinary simulation cadence. Menus/battle suspend
/// this owner; rendering observes it without moving the player or ending waits.
#[derive(Clone)]
pub struct Travel {
    state: State,
    parameters: Arc<MovementParameters>,
    transition: Option<Transition>,
    next_animation: u64,
    camera_distance: f32,
    enemy_radius: f32,
    camera_turn_input: f32,
    recentering: bool,
    shoulders_locked: bool,
    map_opacity: [u8; 2],
    stick_divisor: f32,
    speed: f32,
    vehicle_speed: f32,
    turn: f32,
    pitch: f32,
    surface: Option<TerrainSurface>,
    slope: [f32; 3],
}
impl Travel {
    pub fn new(state: State, parameters: Arc<MovementParameters>) -> Result<Self> {
        parameters.validate()?;
        state.validate_shape()?;
        let camera_distance = parameters
            .camera_distances
            .for_view(state.alternate_perspective)[usize::from(uses_long_range(state.mount))];
        let stick_divisor = if uses_long_range(state.mount) {
            parameters.mounted_stick_divisor
        } else {
            parameters.foot_stick_divisor
        };
        Ok(Self {
            map_opacity: state.map_display.opacity(),
            enemy_radius: ENEMY_RADII[usize::from(uses_long_range(state.mount))],
            state,
            parameters,
            transition: None,
            next_animation: 1,
            camera_distance,
            camera_turn_input: 0.,
            recentering: false,
            shoulders_locked: false,
            stick_divisor,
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
    /// Current camera steering in controller units, shared with the compass.
    pub fn camera_turn_input(&self) -> f32 {
        self.camera_turn_input
    }
    pub(super) fn clear_flight_obstacle(&mut self, floor: f32) -> Result<()> {
        self.state.position =
            self.state
                .position
                .translated([0., 0., floor - self.state.position.map()[2]])?;
        if self.transition.is_none() {
            self.state.altitude = self
                .state
                .altitude
                .max(floor + self.parameters.flight_clearance);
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
    pub fn speed(&self) -> f32 {
        self.speed
    }
    pub fn bank(&self) -> f32 {
        self.turn
    }
    pub fn pitch(&self) -> f32 {
        self.pitch
    }
    pub fn surface(&self) -> Option<TerrainSurface> {
        self.surface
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
        match self.state.mount {
            Mount::Ship => rules
                .disembark_destination(self.state.position)
                .map(|destination| (ShipAction::Disembark, destination)),
            Mount::Foot | Mount::Noishe
                if !(context.rheairds_owned
                    && context
                        .event_flags
                        .contains(&StoryFlag::RheairdsAvailable.raw())) =>
            {
                rules
                    .embark_destination(self.state.position, self.surface)
                    .map(|destination| (ShipAction::Embark, destination))
            }
            _ => None,
        }
    }
    pub fn slope(&self) -> [f32; 3] {
        self.slope
    }
    pub fn camera_distance(&self) -> f32 {
        self.camera_distance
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
    pub fn map_opacity(&self) -> [u8; 2] {
        self.map_opacity
    }
    pub fn displayed_mount(&self) -> Mount {
        match (&self.transition, self.state.mount) {
            // A short dismount clip can finish before the camera reaches foot distance.
            (Some(t), Mount::Foot) if t.from == Mount::Noishe && t.animation.is_none() => {
                Mount::Foot
            }
            (Some(t), Mount::Foot) => t.from,
            _ => self.state.mount,
        }
    }
    /// Boarding grows the ship at the sea endpoint while the player waits on
    /// land. Disembarking leaves it there to shrink after the player returns.
    pub fn ship_pose(&self) -> Option<(Position, f32)> {
        if let Some(Transition {
            phase: Phase::Ship {
                anchorage, ticks, ..
            },
            ..
        }) = &self.transition
        {
            let scale = if self.state.mount == Mount::Ship {
                f32::from(*ticks) / 30.
            } else {
                f32::from(30 - *ticks) / 30.
            };
            Some((*anchorage, 0.6 * scale))
        } else {
            (self.state.mount == Mount::Ship).then_some((self.state.position, 0.6))
        }
    }
    pub fn speed_fraction(&self) -> f32 {
        let multiplier = match self.displayed_mount() {
            Mount::Rheairds => self.parameters.flight_speed_multiplier,
            Mount::Ship => self.parameters.ship_speed_multiplier,
            _ => 1.,
        };
        (self.speed / (multiplier * self.parameters.stick_maximum / self.stick_divisor))
            .clamp(0., 1.)
    }
    pub fn checkpoint(&self) -> Result<State> {
        ensure!(
            self.transition.is_none(),
            "cannot save during a mount transition"
        );
        Ok(self.state.clone())
    }
    pub fn finish_animation(&mut self, token: u64) -> bool {
        if let Some(transition) = &mut self.transition
            && transition.animation == Some(token)
        {
            transition.animation = None;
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
        let mut candidate = self.clone();
        let cues = candidate.advance(input, context, terrain, rules)?;
        *self = candidate;
        Ok(cues)
    }

    fn advance(
        &mut self,
        input: Input,
        context: &Context<'_>,
        terrain: &collision::Terrain,
        rules: &Rules,
    ) -> Result<Vec<Cue>> {
        let mut cues = Vec::new();
        let query = terrain.query(self.state.position, self.parameters.collision.radius)?;
        let mode = if self.state.mount == Mount::Ship {
            collision::Mode::Ship
        } else {
            collision::Mode::Ground
        };
        self.surface = query.surface(mode).map(|s| s.kind);
        let mut forced_dismount = false;
        if self.transition.is_none() {
            if input.toggle_perspective {
                self.state.alternate_perspective = !self.state.alternate_perspective;
            }
            if input.cycle_map {
                self.state.map_display = self.state.map_display.next();
            }
            let from = self.state.mount;
            self.actions(input, context, rules, &query, &mut cues)?;
            // Check before movement so crossing into a locked region starts
            // dismounting on the following update.
            forced_dismount = self.state.mount == Mount::Noishe
                && self.transition.is_none()
                && !rules.noishe_available(
                    self.state.world,
                    self.state.position,
                    context.event_flags,
                );
            if is_airborne(from) && !is_airborne(self.state.mount) {
                // Descent ends on terrain, not the elevated flight floor.
                let floor = query.motion(0., self.state.heading, mode)?;
                self.state.position = self.state.position.translated([0., 0., floor.delta[2]])?;
            }
        }
        if self.transition.is_some() {
            self.step_mount_transition(&mut cues);
            return Ok(cues);
        }
        self.update_visibility(uses_long_range(self.state.mount) && !forced_dismount);

        let p = &self.parameters;
        let distances = p
            .camera_distances
            .for_view(self.state.alternate_perspective);
        if !forced_dismount {
            self.camera_distance = approach(
                self.camera_distance,
                distances[usize::from(uses_long_range(self.state.mount))],
                (distances[1] - distances[0]) / p.zoom_transition_ticks,
            );
        }
        // A two-shoulder press starts a turn that finishes even on release.
        // Ignore a remaining shoulder until both buttons have been released.
        self.recentering |= input.recenter_camera;
        self.shoulders_locked =
            input.recenter_camera || (self.shoulders_locked && input.rotate_camera != 0.);
        let camera_input = if matches!(self.state.mount, Mount::Foot | Mount::Noishe) {
            let [x, y] = input.stick;
            self.speed = (x.hypot(y).min(1.) * p.stick_maximum) / self.stick_divisor;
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
            delta[0] = self.speed * collision::sine(self.state.heading);
            delta[1] = -self.speed * collision::cosine(self.state.heading);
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
            self.begin(Mount::Foot, Phase::Noishe, &mut cues)?;
            self.advance_transition(&mut cues);
        }
        Ok(cues)
    }

    fn actions(
        &mut self,
        input: Input,
        context: &Context<'_>,
        rules: &Rules,
        query: &collision::Query<'_>,
        cues: &mut Vec<Cue>,
    ) -> Result<()> {
        if input.vehicle {
            match self.state.mount {
                Mount::Rheairds => {
                    if context.landing_clear
                        && rules.can_land(self.state.world, self.surface)
                        && query.has_clearance(collision::Mode::Ground)
                    {
                        self.begin(Mount::Foot, Phase::Flight, cues)?;
                    } else {
                        cues.push(Cue::Denied);
                    }
                }
                Mount::Ship => {
                    if let Some((_, destination)) = self.ship_action(context, rules) {
                        // The player returns to land immediately; the ship then
                        // scales away over thirty updates.
                        let anchorage = self.state.position;
                        self.state.position = destination;
                        self.state.altitude = destination.map()[2];
                        self.begin(
                            Mount::Foot,
                            Phase::Ship {
                                destination,
                                anchorage,
                                ticks: 0,
                            },
                            cues,
                        )?;
                    } else {
                        cues.push(Cue::Denied);
                    }
                }
                Mount::Foot | Mount::Noishe => {
                    if context.rheairds_owned
                        && context
                            .event_flags
                            .contains(&StoryFlag::RheairdsAvailable.raw())
                    {
                        self.state.altitude = self.state.position.map()[2];
                        self.begin(Mount::Rheairds, Phase::Flight, cues)?;
                    } else if let Some((_, destination)) = self.ship_action(context, rules) {
                        self.begin(
                            Mount::Ship,
                            Phase::Ship {
                                destination,
                                anchorage: destination,
                                ticks: 0,
                            },
                            cues,
                        )?;
                    } else {
                        cues.push(Cue::Denied);
                    }
                }
            }
        }
        if input.toggle_noishe
            && self.transition.is_none()
            && matches!(self.state.mount, Mount::Foot | Mount::Noishe)
        {
            let mounting = self.state.mount == Mount::Foot;
            if !mounting
                || rules.noishe_available(
                    self.state.world,
                    self.state.position,
                    context.event_flags,
                )
            {
                self.begin(
                    if mounting { Mount::Noishe } else { Mount::Foot },
                    Phase::Noishe,
                    cues,
                )?;
            } else {
                cues.push(Cue::Denied);
            }
        }
        Ok(())
    }

    pub(super) fn dismount_at_field(
        &mut self,
        landing_requested: bool,
        terrain: &collision::Terrain,
        cues: &mut Vec<Cue>,
    ) -> Result<bool> {
        let phase = match self.state.mount {
            Mount::Noishe => Phase::Noishe,
            Mount::Rheairds if landing_requested => {
                let position = self.state.position;
                let query = terrain.query(position, self.parameters.collision.radius)?;
                // Field entry can interrupt descent above a slope or a flight obstacle.
                // Keep the foot return pose on the surface directly below the rider.
                let height = query
                    .surface(collision::Mode::Ground)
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

    fn begin(&mut self, target: Mount, phase: Phase, cues: &mut Vec<Cue>) -> Result<()> {
        let from = self.state.mount;
        let animation = if matches!(phase, Phase::Noishe) {
            let token = self.next_animation;
            self.next_animation = token
                .checked_add(1)
                .ok_or_else(|| anyhow::anyhow!("world animation token overflow"))?;
            cues.push(Cue::Animation {
                token,
                mounting: target == Mount::Noishe,
            });
            Some(token)
        } else {
            None
        };
        cues.push(Cue::Started { from, to: target });
        self.state.mount = target;
        self.speed = 0.;
        self.vehicle_speed = 0.;
        self.turn = 0.;
        self.pitch = 0.;
        self.transition = Some(Transition {
            from,
            phase,
            animation,
            zoom_done: uses_long_range(from) == uses_long_range(target),
            phase_done: false,
        });
        Ok(())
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
        let p = &self.parameters;
        let transition = self.transition.as_mut().expect("active transition");
        if !transition.zoom_done {
            let distances = p
                .camera_distances
                .for_view(self.state.alternate_perspective);
            let goal = distances[usize::from(uses_long_range(self.state.mount))];
            self.camera_distance = approach(
                self.camera_distance,
                goal,
                (distances[1] - distances[0]) / p.zoom_transition_ticks,
            );
            transition.zoom_done = self.camera_distance == goal;
        }
        match &mut transition.phase {
            Phase::Noishe => {
                transition.phase_done = transition.animation.is_none();
            }
            Phase::Flight => {
                let ground = self.state.position.map()[2];
                let height = self.state.altitude - ground;
                if self.state.mount == Mount::Rheairds {
                    let step = (p.lift_step * (PI * height / p.flight_clearance).sin())
                        .max(p.minimum_lift_step);
                    self.state.altitude =
                        (self.state.altitude + step).min(ground + p.flight_clearance);
                    transition.phase_done = self.state.altitude == ground + p.flight_clearance;
                } else {
                    let step = if height < p.descent_easing_height {
                        (p.lift_step * (FRAC_PI_2 * height / p.flight_clearance).sin())
                            .max(p.minimum_lift_step)
                    } else {
                        p.lift_step
                    };
                    self.state.altitude = (self.state.altitude - step).max(ground);
                    transition.phase_done = self.state.altitude == ground;
                }
            }
            Phase::Ship {
                destination, ticks, ..
            } => {
                *ticks = (*ticks + 1).min(30);
                if *ticks == 30 {
                    self.state.position = *destination;
                    self.state.altitude = destination.map()[2];
                    transition.phase_done = true;
                }
            }
        }
        if transition.zoom_done && transition.animation.is_none() {
            self.stick_divisor = if uses_long_range(self.state.mount) {
                p.mounted_stick_divisor
            } else {
                p.foot_stick_divisor
            };
        }
        if transition.zoom_done && transition.phase_done && transition.animation.is_none() {
            self.transition = None;
            cues.push(Cue::Finished(self.state.mount));
        }
    }

    fn vehicle_motion(&mut self, input: Input) {
        let p = &self.parameters;
        let flying = self.state.mount == Mount::Rheairds;
        let multiplier = if flying {
            p.flight_speed_multiplier
        } else {
            p.ship_speed_multiplier
        };
        let straight_maximum = multiplier * (p.stick_maximum / self.stick_divisor);
        let maximum = straight_maximum
            - if flying {
                (self.turn / p.flight_bank_divisor).abs()
            } else {
                (self.turn * p.altitude_per_pitch).abs()
            };
        let acceleration = maximum
            / if flying {
                p.flight_acceleration_ticks
            } else {
                p.ship_acceleration_ticks
            };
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
        self.turn = approach(
            self.turn,
            if steering == 0. {
                0.
            } else {
                steering.signum() * p.turn_limit
            },
            if flying {
                p.flight_turn_step
            } else {
                p.ship_turn_step
            },
        );
        if flying {
            let desired_pitch = if input.stick[1] == 0. {
                0.
            } else {
                input.stick[1].signum() * p.pitch_limit
            };
            self.pitch = approach(self.pitch, desired_pitch, p.pitch_step);
            self.state.altitude -= self.pitch.trunc() * p.altitude_per_pitch;
            self.state.altitude = self
                .state
                .altitude
                .min(p.maximum_altitude)
                .max(self.state.position.map()[2] + p.flight_clearance);
        }
        let [x, y] = input.secondary;
        if flying && (x != 0. || y != 0.) {
            self.state.heading = (x.atan2(-y) - self.state.camera_yaw).rem_euclid(TAU);
            self.speed = (x.hypot(y) * p.stick_maximum / p.direct_vehicle_stick_divisor)
                .min(straight_maximum);
        } else if !flying && y != 0. {
            self.state.heading =
                ((if y > 0. { PI } else { 0. }) - self.state.camera_yaw).rem_euclid(TAU);
            self.speed =
                (y.abs() * p.stick_maximum / p.direct_vehicle_stick_divisor).min(straight_maximum);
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
