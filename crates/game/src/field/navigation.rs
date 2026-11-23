//! Field movement over cooked triangles, independent of rendering and scripts.
use super::separation_squared;
use CollisionQuery::{All, Block, Enemy, Player};
use Floor::{Nearest, Walk};
use Reach::{Below, Landing, Touch, Within};
use anyhow::{Result, ensure};
use resonance_content::field::{CollisionGroup, CollisionQuery};
use resonance_events::collision::{Plane, body_contact, segment_contact};
use resonance_events::{Actor, GameWorld};
use std::{array::from_fn, sync::Arc};

const MAX_STEP_HEIGHT: f32 = 32.;
// Adjacent floor pieces can leave fractional seams. Use world units so the
// clearance does not grow with the size of the supporting triangle.
const FLOOR_EDGE_TOLERANCE: f32 = 0.25;
// Join cracks narrower than one movement substep, only between two floor edges.
const MOVEMENT_SUBSTEP: f32 = 4.;
const BLOCK_FALL_STEP: f32 = 9.;
const NO_BLOCK_SUPPORT: u32 = 1 << 22;
const BLOCK_FLOOR_REACH: f32 = 60.;

/// Lines and circles touch the player's radius; polygons test the player's center.
/// Both include the authored vertical span and the player's vertical radius.
pub fn touches_trigger(trigger: &resonance_events::Trigger, p: Point, radius: f32) -> bool {
    trigger.touches(p, radius)
}

type Point = [f32; 3];
type Triangle = [Point; 3];

// Ramps can overlap the floor below. Walkers step onto the highest reachable
// surface; probes and enemies select the nearest, in catalogue order on ties.
enum Floor {
    Walk,
    Nearest(CollisionQuery),
}
enum Reach {
    Within(f32),
    Touch,
    Below,
    Landing,
}

// One collision face for both fixed ground and moving supports. Calculate
// normals when the geometry changes, not for every clearance probe.
#[derive(Clone, Copy)]
struct Surface {
    triangle: Triangle,
    attributes: u32,
    normal: Point,
}

impl Surface {
    fn new(triangle: Triangle, attributes: u32) -> Self {
        let normal = surface_normal(triangle);
        Self {
            triangle,
            attributes,
            normal,
        }
    }

    fn sample(&self, height: f32) -> GroundSurface {
        let normal = self.normal.map(|v| v * self.normal[2].signum());
        GroundSurface {
            height,
            normal,
            attributes: self.attributes,
        }
    }

    fn edges(&self, point: Point) -> impl Iterator<Item = Point> {
        edges(self.triangle)
            .into_iter()
            .filter_map(move |(a, b)| closest_edge_point(a, b, point))
    }
}

#[derive(Clone, Default)]
pub struct WalkMesh {
    triangles: Arc<[Surface]>,
    model_floors: Vec<(u64, Point, Surface)>,
    solids: Vec<Solid>,
    distance_culled_models: std::collections::BTreeMap<u64, Point>,
}
#[derive(Clone)]
struct Solid {
    owner: u64,
    surface: u32,
    planes: Vec<Plane>,
    body_planes: Option<Vec<Plane>>,
}
#[derive(Default, Clone)]
pub(super) enum PlayerFall {
    #[default]
    Supported,
    Falling {
        updates: u32,
    },
}
#[derive(Debug, Clone, Copy)]
pub struct GroundSurface {
    pub height: f32,
    pub attributes: u32,
    /// Upward-facing unit normal in the authored Z-up coordinate space.
    pub normal: Point,
}
impl WalkMesh {
    /// Carry grounded feet by their support's displacement, including attached floors.
    /// Turning the collision model must not swing riders around its origin.
    pub(super) fn carry_riders(&self, world: &mut GameWorld) {
        let mut riders = Vec::new();
        for (&id, actor) in &world.actors {
            if ((id == world.controlled_actor && actor.grounded)
                || (actor.pushable && actor.motion.is_none()))
                && actor.attachment.is_none()
                && !actor.interaction_anchor
                && let Some(position) = self.carried_position(world, actor)
            {
                riders.push((id, position));
            }
        }
        for (id, position) in riders {
            world.actors.get_mut(&id).unwrap().position = position;
        }
    }

    fn carried_position(&self, world: &GameWorld, actor: &Actor) -> Option<Point> {
        let point = actor.position;
        let mask = if actor.pushable {
            NO_BLOCK_SUPPORT
        } else {
            Player as u32
        };
        let supports = |face: &Surface| {
            face.attributes & mask == 0
                && height(face.triangle, point).is_some_and(|z| (z - point[2]).abs() <= 0.01)
        };
        let &(owner, previous, _) = self
            .models(point, Some(actor.instance))
            .find(|(_, _, face)| supports(face))?;
        let platform = world
            .actors
            .values()
            .find(|actor| actor.instance == owner && actor.model_collision.is_some())?;
        let current = platform.collision_point([0.; 3]);
        if current == previous {
            return None;
        }
        // Where a dock overlaps the platform, the fixed floor wins the same
        // height tie as normal walking. Stepping ashore ends the ride.
        if self.triangles.iter().any(supports) {
            return None;
        }
        Some(from_fn(|axis| {
            point[axis] + (current[axis] - previous[axis])
        }))
    }

    pub(super) fn update_enemy_sight(&self, world: &mut GameWorld) {
        let player = super::player(world).map(|a| a.position);
        let rate = world
            .party
            .as_ref()
            .and_then(|p| p.encounter_modifier.as_ref())
            .map_or(0, |m| m.rate);
        for actor in world.actors.values_mut() {
            if let Some(enemy) = &mut actor.enemy {
                enemy.alerted = player.is_some_and(|player| {
                    self.sees_player(
                        (actor.instance, actor.position),
                        actor.heading,
                        enemy.sight_angle,
                        enemy.sight_distance,
                        player,
                        rate,
                    )
                });
            }
        }
    }

    fn sees_player(
        &self,
        (owner, position): (u64, Point),
        heading: f32,
        angle: f32,
        range: f32,
        player: Point,
        rate: u8,
    ) -> bool {
        // Holy bottles suppress detection; dark bottles widen the sight cone.
        if rate == 1 {
            return false;
        }
        let delta = subtract(player, position);
        let distance = dot(delta, delta).sqrt();
        if distance >= range || delta[0].hypot(delta[1]) == 0. {
            return false;
        }
        let heading = heading.to_radians();
        let dot = (delta[0] * heading.sin() - delta[1] * heading.cos()) / distance;
        let angle = (angle * if rate == 2 { 2. } else { 1. }).clamp(0., 360.);
        if dot < (angle.to_radians() * 0.5).cos() {
            return false;
        }
        const EYE_HEIGHT: f32 = 100.;
        let eye = |mut point: Point| {
            point[2] += EYE_HEIGHT;
            point
        };
        let (start, end) = (eye(position), eye(player));
        !self.blocked_segment(start, end, Enemy, owner)
            && !self.triangles.iter().any(|face| {
                Enemy.accepts(face.attributes) && crosses_triangle(start, end, face.triangle)
            })
    }

    pub(super) fn settle_scenery(&self, world: &mut GameWorld) {
        for actor in world.actors.values_mut() {
            if !actor.pushable || actor.motion.is_some() {
                continue;
            }
            let next = actor.position[2] - BLOCK_FALL_STEP;
            actor.position[2] = self
                .support(actor)
                .map_or(next, |floor| next.max(floor.height));
        }
    }

    pub(super) fn block_supported(&self, actor: &Actor) -> bool {
        self.support(actor)
            .is_some_and(|floor| (floor.height - actor.position[2]).abs() < 0.01)
    }

    fn support(&self, actor: &Actor) -> Option<GroundSurface> {
        self.block_surface(
            actor.position,
            actor.instance,
            BLOCK_FLOOR_REACH,
            NO_BLOCK_SUPPORT,
        )
    }

    fn block_surface(
        &self,
        point: Point,
        owner: u64,
        drop: f32,
        excluded: u32,
    ) -> Option<GroundSurface> {
        self.surfaces_at(point, Some(owner))
            .filter(|s| {
                s.attributes & excluded == 0
                    && s.height <= point[2] + MAX_STEP_HEIGHT
                    && s.height >= point[2] - drop
            })
            .max_by(|a, b| a.height.total_cmp(&b.height))
    }

    pub(super) fn can_move_block(&self, block: &Actor, player: &Actor, delta: [f32; 2]) -> bool {
        [(block, Block), (player, Player)]
            .into_iter()
            .all(|(actor, query)| {
                let [x, y, z] = actor.position;
                let target = [x + delta[0], y + delta[1], z];
                let surface = if actor.instance == block.instance {
                    // Pit surfaces permit entry but do not support a block's weight.
                    self.block_surface(target, block.instance, f32::INFINITY, 0)
                } else {
                    self.floor(
                        target,
                        Some(block.instance),
                        Nearest(query),
                        Within(BLOCK_FLOOR_REACH),
                    )
                };
                let Some(surface) = surface else {
                    return false;
                };
                // A forbidden tile cannot be bypassed using a floor beneath it.
                if !query.accepts(surface.attributes) {
                    return false;
                }
                let (low, high) = actor.collision_bounds();
                let mut center = from_fn(|i| (low[i] + high[i]) * 0.5);
                let mut half_size = from_fn(|i| (high[i] - low[i]) * 0.5);
                if actor.instance == block.instance {
                    center[2] += (surface.height - target[2]).clamp(0., MAX_STEP_HEIGHT);
                }
                // Both bodies must clear a step at their leading edge, before their
                // centers reach it. Filled pits can sit just above the surrounding floor.
                center[2] += MAX_STEP_HEIGHT * 0.5;
                half_size[2] -= MAX_STEP_HEIGHT * 0.5;
                let end = [center[0] + delta[0], center[1] + delta[1], center[2]];
                !self.obstacles(end, query, block.instance).any(|s| {
                    let planes = s.body_planes.as_ref().unwrap_or(&s.planes);
                    s.owner != player.instance
                        && body_contact(planes.iter().copied(), center, end, half_size)
                })
            })
    }

    fn model_contact_enabled(&self, owner: u64, point: Point) -> bool {
        self.distance_culled_models
            .get(&owner)
            .is_none_or(|&origin| separation_squared(origin, point) <= 800_f32.powi(2))
    }

    fn obstacles(
        &self,
        point: Point,
        query: CollisionQuery,
        owner: u64,
    ) -> impl Iterator<Item = &Solid> {
        self.solids.iter().filter(move |s| {
            s.owner != owner
                && self.model_contact_enabled(s.owner, point)
                && query.accepts(s.surface)
        })
    }

    fn models(
        &self,
        point: Point,
        excluding: Option<u64>,
    ) -> impl Iterator<Item = &(u64, Point, Surface)> {
        self.model_floors.iter().filter(move |(owner, _, _)| {
            Some(*owner) != excluding && self.model_contact_enabled(*owner, point)
        })
    }

    fn surfaces(&self, point: Point, excluding: Option<u64>) -> impl Iterator<Item = &Surface> {
        self.models(point, excluding)
            .map(|(_, _, face)| face)
            .chain(self.triangles.iter())
    }

    /// Snapshot live model floors without copying the map. Hidden scenery also
    /// carries floors; native property 48 only masks projectile contact.
    pub(super) fn with_world_actors(&self, world: &GameWorld) -> Self {
        let mut mesh = Self {
            triangles: self.triangles.clone(),
            ..Default::default()
        };
        for actor in world.actors.values() {
            let Some(model) = &actor.model_collision else {
                continue;
            };
            let owner = actor.instance;
            if world.model_contact_distance_cull != 0 && actor.attachment.is_none() {
                mesh.distance_culled_models.insert(owner, actor.position);
            }
            let planes = |g| actor.collision_triangles(g).map(Plane::triangle).collect();
            for group in &model.solids {
                // Solid meshes already include walking clearance. When the floor
                // mesh describes a closed body, sweep against its physical faces.
                // This applies to fixed barriers as well as movable blocks.
                let body_planes = match model.floors.as_slice() {
                    [floor] if model.solids.len() == 1 && closed_volume(floor) => {
                        Some(planes(floor))
                    }
                    _ => actor
                        .block_mesh_bounds()
                        .map(|(low, high)| Plane::bounds(low, high).to_vec()),
                };
                mesh.solids.push(Solid {
                    owner,
                    surface: group.surface,
                    planes: planes(group),
                    body_planes,
                });
            }
            let origin = actor.collision_point([0.; 3]);
            for group in &model.floors {
                for triangle in actor.collision_triangles(group) {
                    let floor = Surface::new(triangle, group.surface);
                    if floor.normal[2] > 0. {
                        mesh.model_floors.push((owner, origin, floor));
                    }
                }
            }
        }
        mesh
    }

    pub fn new(groups: &[CollisionGroup]) -> Result<Self> {
        ensure!(!groups.is_empty(), "field has no walkable surface");
        let mut triangles = Vec::new();
        for group in groups {
            group.validate()?;
            for indices in &group.triangles {
                let face = indices.map(|i| group.vertices[usize::from(i)]);
                triangles.push(Surface::new(face, group.surface));
            }
        }
        Ok(Self {
            triangles: triangles.into(),
            ..Default::default()
        })
    }

    /// Keep an entrance on its floor, or use the nearest valid triangle when an
    /// unfinished setup script never placed the player.
    pub fn exploration_start(&self, point: Point) -> Option<Point> {
        if let Some(z) = self.height(point, f32::MAX) {
            return Some([point[0], point[1], z]);
        }
        self.surfaces(point, None)
            .filter(|f| Player.accepts(f.attributes))
            .filter_map(|f| {
                let center = from_fn(|axis| f.triangle.iter().map(|p| p[axis]).sum::<f32>() / 3.);
                height(f.triangle, center).map(|z| [center[0], center[1], z])
            })
            .min_by(|&a, &b| separation_squared(a, point).total_cmp(&separation_squared(b, point)))
    }
    /// Select the closest reachable floor, including ramps and raised platforms.
    pub fn height(&self, point: Point, max_step: f32) -> Option<f32> {
        self.floor(point, None, Nearest(Player), Within(max_step))
            .map(|s| s.height)
    }
    /// Ground reachable by a normal walking step, including raised platforms.
    pub fn ground_surface(&self, point: Point) -> Option<GroundSurface> {
        self.surface(point, MAX_STEP_HEIGHT)
    }
    /// Regional lighting and material apply within reach of their authored plane.
    pub(super) fn region_attributes(&self, point: Point) -> u32 {
        const REACH: f32 = 60.;
        self.triangles
            .iter()
            .filter_map(|face| {
                // Regions have an authored boundary and only cover their upward-facing side.
                let normal = face.normal;
                let attributes = face.attributes;
                let inside = edges(face.triangle).into_iter().all(|(a, b)| {
                    (b[0] - a[0]) * (point[1] - a[1]) >= (b[1] - a[1]) * (point[0] - a[0])
                });
                if !inside {
                    return None;
                }
                let distance = dot(subtract(face.triangle[0], point), normal);
                // The vertical component of the displacement onto the region plane sets its reach.
                let dz = distance * normal[2];
                (normal[2] > 0. && dz.abs() <= REACH).then_some((dz, attributes))
            })
            .max_by(|a, b| a.0.total_cmp(&b.0))
            .map_or(0, |(_, attributes)| attributes)
    }
    /// Place a horizontal destination on the closest reachable floor.
    pub fn resolve_motion(&self, proposed: Point) -> Option<Point> {
        let surface = self.floor(proposed, None, Walk, Within(MAX_STEP_HEIGHT))?;
        Some([proposed[0], proposed[1], surface.height])
    }
    /// Ground actor movement along the slope, including horizontal correction.
    pub fn resolve_actor_motion(&self, proposed: Point) -> Option<Point> {
        let surface = self.floor(proposed, None, Walk, Within(MAX_STEP_HEIGHT))?;
        let distance = (proposed[2] - surface.height) * surface.normal[2];
        Some(from_fn(|axis| {
            proposed[axis] - distance * surface.normal[axis]
        }))
    }
    /// An authored landing can end just outside the floor while the feet overlap it.
    pub(super) fn landing_near(&self, point: Point, radius: f32) -> Option<Point> {
        self.surfaces(point, None)
            .filter(|face| Player.accepts(face.attributes))
            .flat_map(|face| face.edges(point))
            .filter_map(|p| {
                let distance = (p[0] - point[0]).hypot(p[1] - point[1]);
                (distance <= radius && (p[2] - point[2]).abs() <= MAX_STEP_HEIGHT)
                    .then_some((distance, p))
            })
            .min_by(|a, b| a.0.total_cmp(&b.0))
            .map(|(_, p)| p)
    }
    pub(super) fn blocked(&self, point: Point, query: CollisionQuery, owner: u64) -> bool {
        self.blocked_segment(point, point, query, owner)
    }
    fn blocked_segment(&self, start: Point, end: Point, query: CollisionQuery, owner: u64) -> bool {
        self.obstacles(end, query, owner)
            .any(|s| segment_contact(s.planes.iter().copied(), start, end).is_some())
    }

    pub(super) fn enemy_floor_ahead(&self, point: Point) -> bool {
        self.floor(point, None, Nearest(Enemy), Within(60.))
            .is_some()
    }

    /// Footsteps use their actor's movement mask and overlapping-floor priority.
    pub(super) fn contact_surface(&self, actor: &Actor) -> Option<GroundSurface> {
        let priority = if actor.enemy.is_some() {
            Nearest(Enemy)
        } else {
            Walk
        };
        self.floor(actor.position, None, priority, Touch)
    }

    pub(super) fn resolve_enemy(&self, proposed: Point, owner: u64) -> Option<Point> {
        const BODY_PROBE_HEIGHT: f32 = 45.;
        if self.blocked(
            [proposed[0], proposed[1], proposed[2] + BODY_PROBE_HEIGHT],
            Enemy,
            owner,
        ) {
            return None;
        }
        let surface = self.floor(proposed, None, Nearest(Enemy), Within(MAX_STEP_HEIGHT))?;
        Some([proposed[0], proposed[1], surface.height])
    }
    pub(super) fn resolve_player(
        &self,
        start: Point,
        proposed: Point,
        fall: &mut PlayerFall,
        event_paused: bool,
    ) -> Option<Point> {
        const ACCELERATION: f32 = 9.;
        let reach = match fall {
            PlayerFall::Supported => Within(60.),
            PlayerFall::Falling { .. } => Landing,
        };
        if let Some(surface) = self.floor(proposed, None, Walk, reach) {
            *fall = PlayerFall::Supported;
            return Some([proposed[0], proposed[1], surface.height]);
        }
        let updates = match (event_paused, &*fall) {
            (true, _) => 0,
            (false, PlayerFall::Supported) => 1,
            (false, PlayerFall::Falling { updates }) => updates.saturating_add(1),
        };
        let position = [
            start[0],
            start[1],
            proposed[2] - ACCELERATION * updates as f32,
        ];
        if self.floor(position, None, Walk, Below).is_some() {
            *fall = if event_paused {
                PlayerFall::Supported
            } else {
                PlayerFall::Falling { updates }
            };
            Some(position)
        } else {
            *fall = PlayerFall::Supported;
            None
        }
    }
    pub fn surface(&self, point: Point, max_step: f32) -> Option<GroundSurface> {
        self.floor(point, None, Nearest(All), Within(max_step))
    }
    pub fn surface_below(&self, point: Point) -> Option<GroundSurface> {
        self.floor(point, None, Nearest(All), Below)
    }

    fn floor(
        &self,
        point: Point,
        excluding: Option<u64>,
        mode: Floor,
        reach: Reach,
    ) -> Option<GroundSurface> {
        let query = match mode {
            Walk => Player,
            Nearest(q) => q,
        };
        let distance = |height: f32| (height - point[2]).abs();
        let accepts = |z: f32| match reach {
            Within(radius) => distance(z) <= radius,
            Touch => distance(z) <= 0.01,
            Below => z <= point[2],
            Landing => (0. ..=60.).contains(&(z - point[2])),
        };
        let mut covered = false;
        let surfaces = self.surfaces_at(point, excluding).filter(|s| {
            covered |= distance(s.height) <= MAX_STEP_HEIGHT;
            query.accepts(s.attributes) && accepts(s.height)
        });
        let direct = match mode {
            Walk => surfaces.max_by(|a, b| a.height.total_cmp(&b.height)),
            Nearest(_) => surfaces.min_by(|a, b| distance(a.height).total_cmp(&distance(b.height))),
        };
        // A rejected authored surface isn't a crack to fill.
        if direct.is_some() || covered {
            return direct;
        }

        // A seam can join two different edge heights. Only its interpolated
        // height must touch the feet, not both sides of the step.
        let touch = matches!(reach, Touch);
        let edge_height = |z| {
            if touch {
                distance(z) <= MAX_STEP_HEIGHT
            } else {
                accepts(z)
            }
        };
        let distance_squared = |a: Point, b: Point| (a[0] - b[0]).powi(2) + (a[1] - b[1]).powi(2);
        let edge = |face: &Surface| {
            // Degenerate and vertical triangles cannot provide floor support.
            barycentric(face.triangle, face.triangle[0])?;
            let nearest = face.edges(point).min_by(|a, b| {
                distance_squared(*a, point).total_cmp(&distance_squared(*b, point))
            })?;
            (distance_squared(nearest, point) <= MOVEMENT_SUBSTEP.powi(2)
                && query.accepts(face.attributes)
                && edge_height(nearest[2]))
            .then_some((nearest, face.sample(nearest[2])))
        };
        let (a, surface) = self
            .surfaces(point, excluding)
            .filter_map(edge)
            .min_by(|a, b| distance_squared(a.0, point).total_cmp(&distance_squared(b.0, point)))?;
        self.surfaces(point, excluding)
            .filter_map(edge)
            .find_map(|(b, _)| {
                let width = distance_squared(a, b);
                if width == 0.
                    || width > MOVEMENT_SUBSTEP.powi(2)
                    || (a[2] - b[2]).abs() > MAX_STEP_HEIGHT
                {
                    return None;
                }
                // Both sides must support this point. A nearby outer edge alone
                // must not enlarge the walkable floor or bridge a real gap.
                let along =
                    ((point[0] - a[0]) * (b[0] - a[0]) + (point[1] - a[1]) * (b[1] - a[1])) / width;
                if !(0. ..=1.).contains(&along) {
                    return None;
                }
                let joined = from_fn(|i| a[i] + (b[i] - a[i]) * along);
                (distance_squared(joined, point) <= FLOOR_EDGE_TOLERANCE.powi(2)).then_some(
                    GroundSurface {
                        height: joined[2],
                        ..surface
                    },
                )
            })
            .filter(|s| !touch || accepts(s.height))
    }

    fn surfaces_at(
        &self,
        point: Point,
        excluding: Option<u64>,
    ) -> impl Iterator<Item = GroundSurface> + '_ {
        self.surfaces(point, excluding)
            .filter_map(move |face| height(face.triangle, point).map(|z| face.sample(z)))
    }
    /// Check floor clearance in each intended direction, allowing the other
    /// axis to slide when one reaches an edge. `blocked` supplies actor collision.
    pub fn move_by(
        &self,
        start: Point,
        delta: [f32; 2],
        radius: f32,
        blocked: impl Fn(Point) -> bool,
    ) -> Point {
        if !delta.iter().all(|v| v.is_finite()) {
            return start;
        }
        let distance = delta[0].hypot(delta[1]);
        let steps = (distance / MOVEMENT_SUBSTEP).ceil().clamp(1., 64.) as u32;
        let delta = delta.map(|v| v / steps as f32);
        let mut point = start;
        let fit = |p: Point| {
            let p = self.resolve_motion(p)?;
            (!blocked(p)).then_some(p)
        };
        for _ in 0..steps {
            let delta: [f32; 2] = from_fn(|axis| {
                if delta[axis] == 0. {
                    return 0.;
                }
                // Follow the floor through the clearance probe. Comparing a
                // whole body radius against one 32-unit step rejects continuous
                // steep stairs, even though each actual walking step is valid.
                let count = (radius / MOVEMENT_SUBSTEP).ceil().max(1.) as u32;
                let stride = radius.copysign(delta[axis]) / count as f32;
                let probe = (0..count).try_fold(point, |mut p, _| {
                    p[axis] += stride;
                    self.resolve_motion(p)
                });
                if probe.is_some() { delta[axis] } else { 0. }
            });
            if let Some(next) = fit([point[0] + delta[0], point[1] + delta[1], point[2]]) {
                point = next;
            } else {
                if let Some(next) = fit([point[0] + delta[0], point[1], point[2]]) {
                    point = next;
                }
                if let Some(next) = fit([point[0], point[1] + delta[1], point[2]]) {
                    point = next;
                }
            }
        }
        point
    }
}

fn edges<T: Copy>([a, b, c]: [T; 3]) -> [(T, T); 3] {
    [(a, b), (b, c), (c, a)]
}
fn closed_volume(group: &CollisionGroup) -> bool {
    !group.triangles.is_empty()
        && group
            .triangles
            .iter()
            .copied()
            .flat_map(edges)
            .all(|(a, b)| group.triangles.iter().any(|&t| edges(t).contains(&(b, a))))
}
fn subtract(a: Point, b: Point) -> Point {
    from_fn(|i| a[i] - b[i])
}
fn dot(a: Point, b: Point) -> f32 {
    (0..3).map(|i| a[i] * b[i]).sum()
}
fn cross([a, b, c]: Triangle) -> Point {
    let (u, v) = (subtract(b, a), subtract(c, a));
    [
        u[1] * v[2] - u[2] * v[1],
        u[2] * v[0] - u[0] * v[2],
        u[0] * v[1] - u[1] * v[0],
    ]
}
fn surface_normal(triangle: Triangle) -> Point {
    let normal = cross(triangle);
    let length = dot(normal, normal).sqrt();
    normal.map(|v| v / length)
}

// Segment/triangle intersection also handles vertical walls in the field mesh.
fn crosses_triangle(start: Point, end: Point, triangle: Triangle) -> bool {
    let normal = surface_normal(triangle);
    let side = |point| dot(subtract(point, triangle[0]), normal);
    let (from, to) = (side(start), side(end));
    if from * to >= 0. {
        return false;
    }
    let t = from / (from - to);
    let point = from_fn(|i| start[i] + (end[i] - start[i]) * t);
    edges(triangle)
        .into_iter()
        .all(|(a, b)| dot(cross([a, b, point]), normal) >= 0.)
}

fn height(triangle: [Point; 3], p: Point) -> Option<f32> {
    let [a, b, c] = triangle;
    let [u, v] = barycentric(triangle, p)?;
    Some(a[2] + u * (b[2] - a[2]) + v * (c[2] - a[2]))
}
fn closest_edge_point(a: Point, b: Point, point: Point) -> Option<Point> {
    let delta = subtract(b, a);
    let length_squared = delta[0] * delta[0] + delta[1] * delta[1];
    if length_squared == 0. {
        return None;
    }
    let t = (((point[0] - a[0]) * delta[0] + (point[1] - a[1]) * delta[1]) / length_squared)
        .clamp(0., 1.);
    Some(from_fn(|i| a[i] + delta[i] * t))
}
fn barycentric([a, b, c]: [Point; 3], p: Point) -> Option<[f32; 2]> {
    let cross = |a: [f32; 2], b: [f32; 2]| a[0] * b[1] - a[1] * b[0];
    let ab = [b[0] - a[0], b[1] - a[1]];
    let ac = [c[0] - a[0], c[1] - a[1]];
    let ap = [p[0] - a[0], p[1] - a[1]];
    let determinant = cross(ab, ac);
    if determinant.abs() < 0.0001 {
        return None;
    }
    let u = cross(ap, ac) / determinant;
    let v = cross(ab, ap) / determinant;
    if u >= 0. && v >= 0. && u + v <= 1. {
        return Some([u, v]);
    }
    let near_edge = edges([a, b, c]).into_iter().any(|(a, b)| {
        let edge = [b[0] - a[0], b[1] - a[1]];
        let point = [p[0] - a[0], p[1] - a[1]];
        let length_squared = edge[0] * edge[0] + edge[1] * edge[1];
        let t = ((point[0] * edge[0] + point[1] * edge[1]) / length_squared).clamp(0., 1.);
        let distance_squared = (point[0] - t * edge[0]).powi(2) + (point[1] - t * edge[1]).powi(2);
        distance_squared <= FLOOR_EDGE_TOLERANCE * FLOOR_EDGE_TOLERANCE
    });
    near_edge.then_some([u, v])
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::field::tests::{flat_floor, trigger};
    use resonance_events::TriggerShape;

    #[test]
    fn walking_ignores_block_only_planes_when_falling_and_landing() {
        let mesh = WalkMesh::new(
            &[(0, 0.), ((1 << 19) | NO_BLOCK_SUPPORT, 150.)]
                .map(|(surface, z)| flat_floor(surface, [0., 100.], [0., 100.], z)),
        )
        .unwrap();
        let mut position = [20., 20., 150.];
        assert_eq!(mesh.move_by(position, [4., 0.], 10., |_| false), position);
        let mut fall = PlayerFall::Supported;
        for z in [141., 123., 96., 60., 15., 15., 0.] {
            position = mesh
                .resolve_player(position, position, &mut fall, false)
                .unwrap_or(position);
            assert_eq!(position, [20., 20., z]);
        }
        assert_eq!(
            mesh.move_by(position, [4., 0.], 10., |_| false),
            [24., 20., 0.]
        );
    }
    #[test]
    fn event_pause_stops_a_fall_and_resumes_from_the_first_gravity_step() {
        let mesh = square();
        let mut fall = PlayerFall::Supported;
        let mut position = [0., 0., 200.];
        for (paused, height) in [(false, 191.), (false, 173.), (true, 173.), (false, 164.)] {
            position = mesh
                .resolve_player(position, position, &mut fall, paused)
                .unwrap();
            assert_eq!(position[2], height);
        }
    }
    #[test]
    fn unsupported_player_over_void_does_not_start_falling() {
        let mut fall = PlayerFall::default();
        let position = [200., 200., 100.];
        assert!(
            square()
                .resolve_player(position, position, &mut fall, false)
                .is_none()
        );
        assert!(matches!(fall, PlayerFall::Supported));
    }
    #[test]
    fn circular_trigger_uses_radius_and_vertical_span() {
        let trigger = trigger(
            1,
            TriggerShape::Circle {
                center: [0., 0., 10.],
                radius: 20.,
            },
            40.,
            None,
        );
        assert!(touches_trigger(&trigger, [24., 0., 10.], 5.));
        assert!(!touches_trigger(&trigger, [20., 20., 10.], 5.));
        assert!(!touches_trigger(&trigger, [25., 0., 10.], 5.));
        assert!(touches_trigger(&trigger, [0., 0., 50.], 5.));
        assert!(!touches_trigger(&trigger, [0., 0., 51.], 5.));
        assert!(!touches_trigger(&trigger, [0., 0., 4.], 5.));
    }
    #[test]
    fn triangular_triggers_use_the_polygon_instead_of_its_bounding_box() {
        let mut trigger = trigger(
            1,
            TriggerShape::Triangle([[0., 0., 10.], [100., 0., 10.], [0., 100., 10.]]),
            50.,
            Some([18, 0, 243]),
        );
        for _ in 0..2 {
            assert!(touches_trigger(&trigger, [20., 20., 10.], 5.));
            assert!(!touches_trigger(&trigger, [80., 80., 10.], 5.));
            assert!(!touches_trigger(&trigger, [20., 20., 61.], 5.));
            assert!(!touches_trigger(&trigger, [20., 20., 4.], 5.));
            if let TriggerShape::Triangle(points) = &mut trigger.shape {
                points.reverse();
            }
        }
    }
    #[test]
    fn walking_follows_slopes_without_horizontal_drift() {
        let mesh = square();
        let target = [50., 50., 0.];
        let expected = [target[0], target[1], mesh.height(target, 32.).unwrap()];
        assert_eq!(mesh.resolve_motion(target), Some(expected));
        assert_eq!(mesh.resolve_enemy(target, 0), Some(expected));
        assert_eq!(
            mesh.resolve_player([50., 40., 8.], target, &mut PlayerFall::default(), false),
            Some(expected)
        );
    }
    #[test]
    fn walking_climbs_and_descends_a_ramp_above_an_overlapping_floor() {
        let mut floor = flat_floor(0, [0., 200.], [-100., 300.], 0.);
        let ramp = CollisionGroup {
            vertices: vec![
                [0., 0., 0.],
                [200., 0., 0.],
                [200., 200., 200.],
                [0., 200., 200.],
            ],
            ..floor.clone()
        };
        let ground = floor.clone();
        for point in &mut floor.vertices {
            point[2] = 300.;
        }
        let mesh = WalkMesh::new(&[ground, ramp, floor]).unwrap();
        // A step down onto the lower floor can leave the ramp within the next step's reach.
        let lower = mesh
            .resolve_player(
                [100., 15., -50.],
                [100., 15., -50.],
                &mut PlayerFall::default(),
                false,
            )
            .unwrap();
        assert_eq!(lower[2], 0.);
        assert_eq!(
            mesh.contact_surface(&resonance_events::Actor::new(1, lower))
                .unwrap()
                .height,
            0.
        );
        let mut position = [100., 0., 0.];
        for direction in [1., -1.] {
            for _ in 0..30 {
                let next = mesh.move_by(position, [0., 4. * direction], 40., |_| false);
                assert!((next[1] - position[1] - 4. * direction).abs() < 0.001);
                assert!((next[2] - next[1]).abs() < 0.001, "{next:?}");
                assert_eq!(mesh.resolve_motion(next), Some(next));
                position = next;
            }
        }
    }
    #[test]
    fn doorway_height_does_not_expand_its_horizontal_reach() {
        let trigger = trigger(
            3001,
            TriggerShape::Line([[-540., -264., 0.], [-540., -380., 0.]]),
            200.,
            None,
        );
        assert!(!touches_trigger(&trigger, [-440., -320., 0.], 42.));
        assert!(touches_trigger(&trigger, [-499., -320., 0.], 42.));
        assert!(!touches_trigger(&trigger, [-499., -440., 0.], 42.));
        assert!(!touches_trigger(&trigger, [-499., -320., 201.], 42.));
        assert!(!touches_trigger(&trigger, [-499., -320., -43.], 42.));
    }
    #[test]
    fn area_trigger_uses_its_polygon_and_vertical_span() {
        let points = [
            [0., 0., 10.],
            [100., 0., 10.],
            [80., 60., 20.],
            [20., 60., 20.],
        ];
        let mut trigger = trigger(2002, TriggerShape::Quad(points), 200., None);
        assert!(touches_trigger(&trigger, [50., 30., 0.], 42.));
        assert!(!touches_trigger(&trigger, [10., 59., 10.], 42.));
        assert!(!touches_trigger(&trigger, [50., 30., 221.], 42.));
        assert!(!touches_trigger(&trigger, [50., 30., -33.], 42.));
        let mut reversed = points;
        reversed.reverse();
        trigger.shape = TriggerShape::Quad(reversed);
        assert!(touches_trigger(&trigger, [50., 30., 10.], 42.));
    }
    fn square() -> WalkMesh {
        WalkMesh::new(&[CollisionGroup {
            surface: 96,
            vertices: vec![
                [0., 0., 0.],
                [100., 0., 0.],
                [100., 100., 20.],
                [0., 100., 20.],
            ],
            triangles: vec![[0, 1, 2], [0, 2, 3]],
        }])
        .unwrap()
    }
    #[test]
    fn model_contact_distance_cull_keeps_800_boundary_attached_models_and_static_floor() {
        use resonance_events::{Actor, Attachment, GameWorld};
        let floor_at = |z| flat_floor(0, [-1000., 1000.], [-1000., 1000.], z);
        let mesh = WalkMesh::new(&[floor_at(-10.)]).unwrap();
        let floor = floor_at(0.);
        let distant_height = |world: &GameWorld| {
            mesh.with_world_actors(world)
                .surface([801., 0., 0.], 1000.)
                .unwrap()
                .height
        };
        let mut world = GameWorld::default();
        let mut actor = Actor::new(2, [0.; 3]);
        actor.model_collision = Some(Arc::new(resonance_content::field::ModelCollision {
            floors: vec![floor],
            ..Default::default()
        }));
        world.insert_actor(2, actor);
        // A deliberately large model surface proves origin culling rather than
        // relying on a distant triangle that would already fail the point test.
        assert_eq!(distant_height(&world), 0.);
        world.model_contact_distance_cull = 1;
        let mut culled = mesh.with_world_actors(&world);
        assert_eq!(culled.surface([800., 0., 0.], 1000.).unwrap().height, 0.);
        assert_eq!(culled.surface([801., 0., 0.], 1000.).unwrap().height, -10.);
        assert_eq!(culled.surface([0., 0., 801.], 1000.).unwrap().height, -10.);
        // Exercise the existing model-solid contact path with the same large
        // owner, rather than only checking the floor's triangle selection.
        culled.solids.push(Solid {
            owner: world.actors[&2].instance,
            surface: 0,
            planes: Plane::bounds([-1000., -1., -1.], [1000., 1., 1.]).to_vec(),
            body_planes: None,
        });
        assert!(culled.blocked([800., 0., 0.], CollisionQuery::Player, 0));
        assert!(!culled.blocked([801., 0., 0.], CollisionQuery::Player, 0));
        world.actors.get_mut(&2).unwrap().attachment = Some(Attachment {
            actor: 1,
            bone: "root".into(),
        });
        assert_eq!(distant_height(&world), 0.);
        world.actors.get_mut(&2).unwrap().attachment = None;
        world.model_contact_distance_cull = 0;
        assert_eq!(distant_height(&world), 0.);
    }
    #[test]
    fn enemy_sight_respects_range_and_cone() {
        let floor = |y, surface| flat_floor(surface, [-700., 700.], y, 0.);
        let mesh = WalkMesh::new(&[floor([-700., 700.], 0)]).unwrap();
        let sees = |point, rate| mesh.sees_player((0, [0.; 3]), 0., 90., 600., point, rate);
        assert!(sees([0., -300., 0.], 0));
        assert!(!sees([0., -300., 0.], 1));
        assert!(!sees([0., 300., 0.], 0));
        assert!(!sees([0., -600., 0.], 0));
        assert!(!sees([300., -100., 0.], 0));
        assert!(!sees([250., -150., 0.], 0));
        assert!(sees([150., -250., 0.], 0));
        assert!(sees([300., -100., 0.], 2));
        assert!(!mesh.sees_player((0, [0.; 3]), 0., 90., 600., [0., -100., 500.], 0));
        assert!(crosses_triangle(
            [0., 0., 100.],
            [0., -300., 100.],
            [[-100., -150., 0.], [100., -150., 0.], [0., -150., 300.]]
        ));
    }
    #[test]
    fn ramp_height_and_shared_edge_are_continuous() {
        let mesh = square();
        assert_eq!(mesh.height([50., 50., 0.], 32.), Some(10.));
        assert_eq!(mesh.height([101., 50., 0.], 32.), None);
        assert_eq!(mesh.height([50., 50., 100.], 32.), None);
        assert_eq!(mesh.surface_below([50., 50., 100.]).unwrap().height, 10.);
        assert!(mesh.surface_below([50., 50., 9.]).is_none());
        // The vertical component of the projection onto this incline crosses 60 between these heights.
        assert_eq!(mesh.region_attributes([50., 50., 72.]), 96);
        assert_eq!(mesh.region_attributes([50., 50., 73.]), 0);
        let normal = mesh.surface([50., 50., 0.], 32.).unwrap().normal;
        assert!((normal[2] - 1. / 1.04f32.sqrt()).abs() < 0.00001);
        assert!((normal[1] + 0.2 / 1.04f32.sqrt()).abs() < 0.00001);
        let projected = mesh.resolve_actor_motion([50., 50., 0.]).unwrap();
        assert!((projected[1] - 48.076923).abs() < 0.00001);
        assert!((projected[2] - 9.615385).abs() < 0.00001);
        assert!((mesh.height(projected, 32.).unwrap() - projected[2]).abs() < 0.00001);
    }
    #[test]
    fn clearance_crosses_floor_seams_without_extending_edges_or_bridging_gaps() {
        for width in [50., 3000.] {
            for angle in [0_f32, 0.61, 1.57] {
                let rotate = |[x, y, z]: [f32; 3]| {
                    [
                        x * angle.cos() - y * angle.sin(),
                        x * angle.sin() + y * angle.cos(),
                        z,
                    ]
                };
                for gap in [0.2, 2., 3.5, 8.] {
                    let floor = |low, high, z, surface| {
                        let mut floor = flat_floor(surface, [-width, width], [low, high], z);
                        for point in &mut floor.vertices {
                            *point = rotate(*point);
                        }
                        floor
                    };
                    let a = floor(-200., -gap * 0.5, 0., 1);
                    let b = floor(gap * 0.5, 200., 0., 2);
                    for reverse in [false, true] {
                        let mut groups = [a.clone(), b.clone()];
                        if reverse {
                            for group in &mut groups {
                                for triangle in &mut group.triangles {
                                    triangle.reverse();
                                }
                            }
                        }
                        let mesh = WalkMesh::new(&groups).unwrap();
                        for direction in [-1., 1.] {
                            let mut position = rotate([0., -60. * direction, 0.]);
                            let delta = rotate([0., 4. * direction, 0.]);
                            for _ in 0..30 {
                                position =
                                    mesh.move_by(position, [delta[0], delta[1]], 40., |_| false);
                            }
                            let along = (-position[0] * angle.sin() + position[1] * angle.cos())
                                * direction;
                            if gap <= MOVEMENT_SUBSTEP {
                                assert!((along - 60.).abs() < 0.01, "{gap} {angle} {position:?}");
                                let surface =
                                    mesh.ground_surface(rotate([0., -gap * 0.2, 0.])).unwrap();
                                assert_eq!(surface.attributes, 1);
                                assert!(surface.normal.iter().all(|n| n.is_finite()));
                            } else {
                                assert!(along < 0.);
                            }
                        }
                        assert!(
                            mesh.ground_surface(rotate([width + 1., -100., 0.]))
                                .is_none()
                        );
                    }
                    if gap > FLOOR_EDGE_TOLERANCE * 2. {
                        let barrier = floor(-gap * 0.5, gap * 0.5, 0., 1 << 19);
                        let mesh = WalkMesh::new(&[a.clone(), b, barrier]).unwrap();
                        assert!(mesh.resolve_motion(rotate([0., 0., 0.])).is_none());
                    }
                    if gap == 2. {
                        let incline =
                            WalkMesh::new(&[a.clone(), floor(gap * 0.5, 200., 1., 2)]).unwrap();
                        let joined = incline.resolve_motion(rotate([0., 0., 0.])).unwrap();
                        assert!((joined[2] - 0.5).abs() < 0.01);
                        let actor = resonance_events::Actor::new(1, joined);
                        assert!(
                            (incline.contact_surface(&actor).unwrap().height - joined[2]).abs()
                                < 0.01
                        );
                    }
                    // A high ledge and a forbidden floor cannot complete a seam.
                    for b in [
                        floor(gap * 0.5, 200., 100., 2),
                        floor(gap * 0.5, 200., 0., 1 << 19),
                    ] {
                        let mesh = WalkMesh::new(&[a.clone(), b]).unwrap();
                        if gap > FLOOR_EDGE_TOLERANCE * 2. {
                            assert!(mesh.resolve_motion(rotate([0., 0., 0.])).is_none());
                        }
                    }
                }
            }
        }
        let floor = flat_floor(0, [-100., 0.], [-100., 100.], 0.);
        let line = CollisionGroup {
            surface: 0,
            vertices: vec![[3., -20., 0.], [3., 0., 0.], [3., 20., 0.]],
            triangles: vec![[0, 1, 2]],
        };
        assert!(
            WalkMesh::new(&[floor, line])
                .unwrap()
                .ground_surface([1.5, 0., 0.])
                .is_none()
        );
        // A tolerance must not extend an acute corner into a long strip.
        assert!(
            height(
                [[0., 0., 0.], [3000., 0., 0.], [3000., 1., 0.]],
                [-1., 0., 0.]
            )
            .is_none()
        );
    }
    #[test]
    fn directional_clearance_preserves_small_slides_and_movement_away() {
        let mesh = square();
        let end = mesh.move_by([91., 20., 4.], [4., 0.4], 10., |_| false);
        assert_eq!(end[0], 91.);
        assert!((end[1] - 20.4).abs() < 0.001);
        assert!((end[2] - 4.08).abs() < 0.001);
        let away = mesh.move_by(end, [-4., 0.], 10., |_| false);
        assert_eq!(away[0], 87.);
        assert_eq!(away[1], end[1]);
    }
    #[test]
    fn actor_obstacle_is_respected_during_sweep() {
        let end = square().move_by([20., 50., 10.], [60., 0.], 5., |p| {
            (p[0] - 50.).hypot(p[1] - 50.) < 15.
        });
        assert!(end[0] <= 35. && end[0] >= 30.);
    }
}
