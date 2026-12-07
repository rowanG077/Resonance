//! Secondary-chain dynamics shared by battle and field models.
use super::{Chain, SegmentRotation};
use glam::{Quat, Vec3};

// Fixed-tick solver tuning in model units.
const GRAVITY_PER_TICK: f32 = 0.98;
const RECOVERY_DISTANCE: f32 = 100.;
const CONSTRAINT_PASSES: usize = 10;
const CONSTRAINT_RELAXATION: f32 = 0.45;

#[derive(Debug, Clone, Copy, Default)]
pub enum UpAxis {
    Y,
    #[default]
    Z,
}
impl UpAxis {
    fn index(self) -> usize {
        match self {
            Self::Y => 1,
            Self::Z => 2,
        }
    }
}

#[derive(Debug, Clone, Copy, Default)]
pub struct Environment {
    pub up: UpAxis,
    /// Acceleration in simulation coordinates, such as wind.
    pub acceleration: Vec3,
    /// Minimum height for free joints, applied after body-plane collision.
    pub floor: Option<(UpAxis, f32)>,
    /// Retain the last relaxation pass and collision response on fighters and their equipped models.
    pub relaxed_constraints: bool,
}

impl Environment {
    /// Relax neighboring joints and resolve contact before computing momentum.
    /// The renderer uses Bevy's vector type. Passing coordinates by value keeps
    /// both solvers on the same arithmetic without converting entire buffers.
    pub fn constrain<V>(self, positions: &mut [V], targets: &[V], plane: Option<(V, f32, f32)>)
    where
        V: Copy + Into<[f32; 3]> + From<[f32; 3]>,
    {
        let vec = |p: V| Vec3::from_array(p.into());
        let lengths: Vec<_> = targets
            .windows(2)
            .map(|p| vec(p[0]).distance(vec(p[1])))
            .collect();
        for _ in 0..CONSTRAINT_PASSES {
            positions[0] = targets[0];
            for (i, length) in lengths.iter().enumerate() {
                let (a, b) = (vec(positions[i]), vec(positions[i + 1]));
                let delta = b - a;
                let distance = delta.length();
                if distance > 1e-6 {
                    let correction =
                        delta * (CONSTRAINT_RELAXATION * (length - distance) / distance);
                    positions[i] = (a - correction).to_array().into();
                    positions[i + 1] = (b + correction).to_array().into();
                }
            }
        }
        if !self.relaxed_constraints {
            positions[0] = targets[0];
        }
        if let Some((normal, offset, strength)) = plane {
            let root = vec(positions[0]);
            let normal = vec(normal);
            for point in &mut positions[1..] {
                let position = vec(*point);
                let distance = (position - root).dot(normal) - offset;
                if distance < 0. {
                    *point = (position - normal * distance * strength).to_array().into();
                }
            }
        }
        if let Some((axis, floor)) = self.floor {
            for point in &mut positions[1..] {
                let mut coords = (*point).into();
                coords[axis.index()] = coords[axis.index()].max(floor);
                *point = coords.into();
            }
        }
        // Projection can stretch a rotating chain beyond its authored reach.
        if !self.relaxed_constraints {
            for (i, &length) in lengths.iter().enumerate() {
                let parent = vec(positions[i]);
                let delta = vec(positions[i + 1]) - parent;
                positions[i + 1] = (parent + delta.clamp_length_max(length)).to_array().into();
            }
        }
    }
}

/// Fighters hold acceleration constant. Field models replay each recorded
/// impulse while transporting segment rotations through the actor's turn.
#[derive(Clone, Copy)]
pub enum Forces<'a, V> {
    Battle(u32, Environment),
    Field(&'a [V], [f32; 4]),
}

/// Storage uses the caller's vector type, so the renderer and battle model
/// share the solver without converting their pose or impulse buffers.
#[derive(Debug, Clone, Default)]
pub struct Simulation<V = Vec3> {
    pub positions: Vec<V>,
    pub rotations: Vec<SegmentRotation>,
    pub velocity: Vec<V>,
    pub targets: Vec<V>,
    heading: Option<Quat>,
}

impl Simulation {
    /// Joint positions and their last actor-space rotation corrections.
    pub fn deformation(&mut self) -> (&[Vec3], &mut [SegmentRotation]) {
        (&self.positions, &mut self.rotations)
    }

    pub fn positions(&self) -> &[Vec3] {
        &self.positions
    }
    pub fn velocity(&self) -> &[Vec3] {
        &self.velocity
    }
}

impl<V: Copy + Into<[f32; 3]> + From<[f32; 3]>> Simulation<V> {
    pub fn reset(&mut self, targets: &[V]) {
        self.positions = targets.to_vec();
        self.rotations = vec![SegmentRotation::default(); targets.len()];
        self.velocity = vec![[0.; 3].into(); targets.len()];
        self.targets = targets.to_vec();
    }

    /// Keep a disabled chain on its animated pose without discarding momentum.
    pub fn pin(&mut self, targets: Vec<V>, heading: impl Into<[f32; 4]>) {
        if self.positions.len() != targets.len() {
            self.reset(&targets);
        }
        self.positions[1..].copy_from_slice(&targets[1..]);
        self.rotations.fill(Default::default());
        self.targets = targets;
        self.heading = Some(Quat::from_array(heading.into()));
    }

    pub fn advance(
        &mut self,
        chain: &Chain,
        targets: &[V],
        plane: Option<(V, f32, f32)>,
        attraction: f32,
        forces: Forces<V>,
    ) {
        let vec = |v: V| Vec3::from_array(v.into());
        let (steps, environment, heading) = match forces {
            Forces::Battle(steps, environment) => (steps as usize, environment, None),
            Forces::Field(impulses, heading) => (
                impulses.len(),
                Environment {
                    relaxed_constraints: true,
                    ..Default::default()
                },
                Some(Quat::from_array(heading)),
            ),
        };
        // A held fighter still needs valid placement after teleporting.
        if self.positions.len() != targets.len()
            || (heading.is_none()
                && steps == 0
                && !targets.is_empty()
                && vec(self.positions[0]).distance(vec(targets[0])) > RECOVERY_DISTANCE)
        {
            self.reset(targets);
        }
        let mut previous_targets = std::mem::take(&mut self.targets);
        let mut previous = Vec::new();
        let mut frame = Vec::new();
        for step in 0..steps {
            let force = match forces {
                Forces::Battle(..) => environment.acceleration,
                Forces::Field(impulses, _) => vec(impulses[step]),
            };
            // Interpolate authored targets for each catch-up tick. An extra
            // render with no simulation ticks leaves the chain at rest.
            let t = (step + 1) as f32 / steps as f32;
            frame.clear();
            frame.extend(
                previous_targets
                    .iter()
                    .zip(targets)
                    .map(|(&a, &b)| V::from(vec(a).lerp(vec(b), t).to_array())),
            );
            previous.clone_from(&self.positions);
            for (index, joint) in chain.joints.iter().enumerate() {
                let mut position = vec(self.positions[index]);
                let pull = (vec(frame[index]) - position) * attraction;
                let gravity = GRAVITY_PER_TICK * joint.gravity;
                // The field combines gravity with attraction before moving.
                // Battle rounds after each operation in the selected up axis.
                if heading.is_some() {
                    position += pull + Vec3::new(0., 0., -gravity);
                } else {
                    position += pull;
                    position[environment.up.index()] -= gravity;
                }
                self.positions[index] = position.to_array().into();
            }
            // Attraction can pull a large displacement within recovery range.
            if vec(self.positions[0]).distance(vec(frame[0])) > RECOVERY_DISTANCE {
                self.reset(&frame);
                previous.clone_from(&frame);
            } else {
                for (p, v) in self.positions.iter_mut().zip(&mut self.velocity) {
                    let velocity = vec(*v) + force;
                    *v = velocity.to_array().into();
                    *p = (vec(*p) + velocity).to_array().into();
                }
            }
            environment.constrain(&mut self.positions, &frame, plane);
            // Field pin velocity is measured from the current target.
            previous[0] = frame[0];
            for (i, joint) in chain.joints.iter().enumerate() {
                self.velocity[i] = ((vec(self.positions[i]) - vec(previous[i])) * joint.damping)
                    .to_array()
                    .into();
            }
            if let Some(heading) = heading {
                if !chain.preserve_rotation && chain.rotation_locks == [false; 2] {
                    let inverse = self.heading.unwrap_or(heading).slerp(heading, t).inverse();
                    for ((rotation, rest), solved) in self
                        .rotations
                        .iter_mut()
                        .zip(frame.windows(2))
                        .zip(self.positions.windows(2))
                    {
                        rotation.update(
                            chain,
                            inverse * (vec(rest[1]) - vec(rest[0])),
                            inverse * (vec(solved[1]) - vec(solved[0])),
                        );
                    }
                }
            } else {
                self.velocity[0] = [0.; 3].into();
            }
        }
        previous_targets.copy_from_slice(targets);
        self.targets = previous_targets;
        self.heading = heading;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn rest() -> [Vec3; 3] {
        [0., 8., 16.].map(|x| Vec3::new(x, 0., 30.))
    }

    fn advance(simulation: &mut Simulation, chain: &Chain, targets: &[Vec3], steps: u32) {
        simulation.advance(
            chain,
            targets,
            None,
            chain.attraction,
            Forces::Battle(steps, Environment::default()),
        );
    }

    fn chain(joints: u16, gravity: f32, damping: f32) -> Chain {
        Chain {
            attraction: 0.03,
            ..Chain::uniform(0..joints, gravity, damping)
        }
    }

    #[test]
    fn root_stays_attached_and_free_joints_respect_floor_in_both_coordinate_systems() {
        let chain = chain(3, 0.3, 0.7);
        for (up, direction) in [(UpAxis::Y, Vec3::Y), (UpAxis::Z, Vec3::Z)] {
            let targets = [direction * 20., direction * 30., direction * 40.];
            let mut simulation = Simulation::default();
            simulation.advance(
                &chain,
                &targets,
                Some((-direction, 0., 1.)),
                0.,
                Forces::Battle(
                    1,
                    Environment {
                        up,
                        acceleration: Vec3::X,
                        floor: Some((up, 25.)),
                        ..Default::default()
                    },
                ),
            );
            crate::observe!("finite simulation state";
                simulation.positions()[0] => targets[0];
                simulation.positions()[1..].iter().all(|p| p.is_finite() && p[up.index()] >= 25.);
                simulation.velocity().iter().all(|v| v.is_finite());
            );
        }
    }

    #[test]
    fn paused_draws_preserve_motion_and_catch_up_matches_individual_ticks() {
        let chain = chain(3, 0.3, 0.7);
        let targets = rest();
        let mut batched = Simulation::default();
        batched.reset(&targets);
        let mut individual = batched.clone();
        let moved = targets.map(|point| point + Vec3::X * 12.);
        advance(&mut batched, &chain, &moved, 12);
        for tick in 1..=12 {
            let current = targets.map(|point| point + Vec3::X * tick as f32);
            advance(&mut individual, &chain, &current, 1);
        }
        assert!(
            batched
                .positions()
                .iter()
                .zip(individual.positions())
                .all(|(a, b)| a.abs_diff_eq(*b, 0.001))
        );
        let before = batched.clone();
        for _ in 0..20 {
            advance(&mut batched, &chain, &moved, 0);
        }
        assert_eq!(batched.positions(), before.positions());
        assert_eq!(batched.velocity(), before.velocity());
    }

    #[test]
    fn spinning_long_chain_stays_within_authored_reach_after_collision() {
        let chain = chain(11, 0.333, 0.766);
        let mut simulation = Simulation::default();
        for tick in 0..120 {
            let angle = tick as f32 * std::f32::consts::PI / 6.;
            let direction = Vec3::new(angle.sin(), angle.cos(), 0.);
            let root = Vec3::new(tick as f32 * 4., 160., 0.) + direction * 70.;
            let targets: Vec<_> = (0..11)
                .map(|index| root + direction * (index as f32 * 8.))
                .collect();
            simulation.advance(
                &chain,
                &targets,
                Some((direction, 0., 1.)),
                chain.attraction,
                Forces::Battle(
                    1,
                    Environment {
                        up: UpAxis::Y,
                        floor: Some((UpAxis::Y, 5.)),
                        ..Default::default()
                    },
                ),
            );
            assert_eq!(simulation.positions()[0], root);
            for (actual, authored) in simulation.positions().windows(2).zip(targets.windows(2)) {
                assert!(actual[0].distance(actual[1]) <= authored[0].distance(authored[1]) + 0.001);
            }
            assert!(
                simulation
                    .positions()
                    .iter()
                    .all(|point| point.is_finite() && point.y >= 5.)
            );
        }
    }

    #[test]
    fn chains_stay_bounded_under_gravity_and_wind_and_reset_after_teleport() {
        let chain = chain(3, 0.3, 0.7);
        let targets = rest();
        let mut simulation = Simulation::default();
        simulation.advance(
            &chain,
            &targets,
            None,
            chain.attraction,
            Forces::Battle(
                500,
                Environment {
                    acceleration: Vec3::Y * 0.05,
                    ..Default::default()
                },
            ),
        );
        crate::observe!("pinned and free simulation points";
            simulation.positions()[0] => targets[0];
            simulation.positions().iter().all(|p| p.is_finite() && p.distance(targets[0]) < 32.);
            simulation.positions()[2].z < targets[2].z;
        );
        let moved = targets.map(|point| point + Vec3::X * 1000.);
        for steps in [0, 1] {
            let mut teleported = simulation.clone();
            advance(&mut teleported, &chain, &moved, steps);
            crate::observe!("motion after teleport";
                teleported.positions() => moved;
                teleported.velocity().iter().all(|&velocity| velocity == Vec3::ZERO);
            );
        }
    }
}
