//! Scene effects share particle births, analytic paths and bounded stage timing.
#[macro_use]
mod native;
mod burst;
mod column;
mod contract;
pub(crate) mod fire;
mod gathering;
mod mote;
pub(crate) mod orbiting;
mod patterns;
mod planes;
mod rays;
pub(crate) mod scatter;
mod seal;
mod stream;
use crate::effect::emission::normalized;
use crate::{
    Actor, GameWorld,
    effect::{
        BillboardController, BillboardEffect, Fade, NEUTRAL_TINT, RefractionPulse,
        SpriteOrientation,
    },
};

pub(crate) const PHASE_PROPERTY: i32 =
    symphonia_constants::ActorProperty::EmitterPhase.raw() as i32;

#[derive(Default)]
pub(crate) struct Assets {
    pub textures: [Option<(u32, u8)>; 2],
    pub rising_light_destination: Option<[f32; 3]>,
    pub single_tick_column_stacks: bool,
}

#[derive(Debug, Clone)]
pub(crate) struct Emitter {
    phase: u8,
    age: u32,
    kind: Kind,
}

#[derive(Debug, Clone)]
enum Kind {
    Moving(Moving),
    Burst(burst::Burst),
    Gathering(gathering::Gathering),
    Seal(seal::Seal),
    Column(column::Column),
    Contract(contract::Contract),
    Mote(mote::Mote),
    Stream(stream::Stream),
    TwinTrail {
        sprite: Template,
        radius: f32,
    },
    AttachedTrail {
        sprite: Template,
        offset: f32,
        interval: u32,
    },
    Flash {
        sparks: bool,
        lifetime: u32,
    },
    RadialSpray {
        palette: u16,
    },
    ChargedRay(rays::ChargedRay),
    Explosion(rays::Explosion),
    SoftBurst(rays::SoftBurst),
    Awakening {
        size: f32,
    },
    TwinGlow(patterns::TwinGlow),
    Shafts(rays::Shafts),
    Convergence(rays::Convergence),
    Rising(rays::Rising),
    RisingOrbs(rays::RisingOrbs),
    Bloom(rays::Bloom),
    Crown(patterns::Crown),
    Aura {
        palette: i32,
        offset: f32,
    },
    Fire {
        size: f32,
        smoke: bool,
    },
    Glow(patterns::Glow),
    Portal(patterns::Portal),
    Scatter(scatter::Scatter),
    Orbiting(orbiting::Orbiting),
    Cylinder(planes::Cylinder),
    Sheet(planes::Sheet),
    Quake,
    Inward(patterns::Inward),
    Cardinal(patterns::Cardinal),
}

#[derive(Debug, Clone)]
enum ProjectileColor {
    White,
    Violet,
    Selected(u16),
    Changing { fade: f32 },
}

// A recipe only stores editable birth parameters. Ownership, animation
// counters and controllers belong to an individual live billboard.
#[derive(Debug, Clone, Copy, Default)]
struct Template {
    palette: u16,
    diameter: f32,
    lifetime: u32,
    alpha: u8,
    /// None selects lifetime-dependent tail fading at birth.
    fade: Option<f32>,
    size_delta: f32,
    world: bool,
}
impl Template {
    fn new(lifetime: u32, fade: Option<f32>) -> Self {
        Self {
            lifetime,
            alpha: 255,
            fade,
            ..Self::default()
        }
    }
}

// One simulation visit, shared by every recipe. Birth time and the field
// effect clock can advance independently, including while a menu is open.
#[derive(Clone, Copy)]
struct Source {
    owner: i32,
    center: [f32; 3],
    born: u32,
    clock: u32,
    camera: [f32; 3],
    speed: f32,
    age: u32,
}

impl Source {
    fn trail(self, sprite: &Template, rng: &mut u32) -> BillboardEffect {
        let mut p = self.stamp(sprite);
        p.palette = Some(palette(i32::from(sprite.palette), rng));
        p
    }
    fn stamp(self, sprite: &Template) -> BillboardEffect {
        let mut p = self.particle(sprite.palette, sprite.lifetime);
        p.size = [sprite.diameter; 2];
        p.size_delta = sprite.size_delta;
        p.rgba[3] = sprite.alpha;
        if let Some(rate) = sprite.fade {
            p.fade = Fade::Linear(rate);
        }
        if sprite.world {
            p.orientation = SpriteOrientation::World;
        }
        p
    }

    fn glow(
        self,
        color: u16,
        lifetime: u32,
        diameter: f32,
        alpha: u8,
        fade: f32,
    ) -> BillboardEffect {
        let mut p = self.particle(color, lifetime);
        p.size = [diameter; 2];
        p.rgba[3] = alpha;
        p.fade = Fade::Linear(fade);
        p
    }

    fn particle(self, color: u16, lifetime: u32) -> BillboardEffect {
        particle(self.center, self.born, color, lifetime)
    }
}

struct Visit<'a> {
    src: Source,
    rng: &'a mut u32,
    out: &'a mut Births,
}

mod moving;
use moving::Moving;
impl Emitter {
    pub(crate) fn camera_offset(&self) -> Option<f32> {
        match &self.kind {
            Kind::AttachedTrail { offset, .. } | Kind::Aura { offset, .. } => Some(*offset),
            _ => None,
        }
    }
    pub(crate) fn clear_particles(&self) -> bool {
        match &self.kind {
            Kind::RisingOrbs(effect) => !effect.preserve_particles,
            Kind::Inward(effect) => effect.clear == 1,
            Kind::Stream(stream::Stream {
                shape: stream::Shape::Flame { cleanup, .. },
                ..
            }) => *cleanup,
            Kind::Scatter(scatter) => scatter.cloud.as_ref().is_none_or(|c| c.cleanup),
            _ => true,
        }
    }
    #[allow(
        clippy::too_many_arguments,
        reason = "Keep independent timing and mutable emission state explicit at the call site"
    )]
    fn step(
        &mut self,
        (owner, center): (i32, [f32; 3]),
        actor: &mut Actor,
        born: u32,
        clock: u32,
        camera: [f32; 3],
        random: &mut u32,
        out: &mut Births,
    ) -> Result<(), String> {
        let speed = actor.movement_speed();
        let phase = &mut self.phase;
        let tick = self.age;
        // Native emitters take one initial draw even when this visit produces
        // no particles. Awakening also uses that sample for its star.
        let first = crate::world::random(random);
        let src = Source {
            owner,
            center,
            born,
            clock,
            camera,
            speed,
            age: tick,
        };
        let visit = Visit {
            src,
            rng: random,
            out,
        };
        use Kind::*;
        match &mut self.kind {
            Moving(m) => m.step(visit, actor, phase)?,
            Awakening { size } => rays::awakening(visit, phase, size, first % 4),
            ChargedRay(ray) => ray.emit(visit, phase)?,
            Cylinder(c) => c.emit(visit, phase),
            Sheet(sheet) => sheet.emit(visit, phase),
            Burst(burst) => burst.emit(visit, phase),
            RadialSpray { palette } => rays::spray(visit, *palette),
            TwinGlow(glow) => glow.emit(visit, *phase),
            Orbiting(o) => o.emit(visit, actor, phase)?,
            Mote(m) => return m.emit(visit, actor, phase),
            Gathering(g) => g.emit(visit),
            Seal(seal) => seal.emit(visit),
            Column(column) => column.emit(visit, actor),
            Contract(contract) => contract.emit(visit, actor),
            Fire { size, smoke } => fire::emit(center, born, clock, *size, *smoke, random, out),
            Shafts(shafts) => {
                if clock.is_multiple_of(shafts.interval) {
                    shafts.emit(visit);
                }
            }
            Rising(lights) => lights.emit(visit),
            RisingOrbs(orbs) => match (orbs.destination, *phase) {
                (Some(target), 1) => {
                    out.release = Some(Release::Toward(owner, target));
                    *phase = 2;
                }
                (None, _) | (_, 0) => orbs.emit(visit, actor),
                _ => {}
            },
            Aura { palette, offset } => rays::aura(visit, *palette, *offset),
            Stream(stream) => stream.particles(visit, actor),
            TwinTrail { sprite, radius } => {
                if tick > 0 && *phase < 2 {
                    let (sin, cos) = (tick as f32 * speed / 100.).to_radians().sin_cos();
                    for side in [1., -1.] {
                        let mut p = src.trail(sprite, random);
                        p.position[0] += *radius * cos;
                        p.position[1] += *radius * sin * side;
                        out.push(p);
                    }
                }
            }
            AttachedTrail {
                sprite,
                offset,
                interval,
            } => {
                *phase = (*phase).max(1);
                if clock.is_multiple_of(*interval) {
                    let mut p = src.trail(sprite, random);
                    if matches!(p.orientation, SpriteOrientation::World) {
                        p.rotation =
                            std::array::from_fn(|_| (crate::world::random(random) % 360) as f32);
                    }
                    p.controller = Some(BillboardController::CameraOffset {
                        emitter: Some((owner, actor.instance)),
                        center,
                        distance: *offset,
                    });
                    inherit(&mut p, actor);
                    p.step();
                    out.push(p);
                }
            }
            Glow(glow) => glow.emit(visit),
            Portal(portal) => portal.emit(visit, actor),
            Scatter(scatter) => scatter.emit(visit, actor, *phase),
            Cardinal(c) => c.emit(visit, actor.heading, *phase),
            Inward(inward) => inward.emit(visit, phase)?,
            Quake => patterns::quake(visit, phase),
            // These recipes can only fire again after the script resets phase.
            SoftBurst(b) => once(phase, || b.emit(visit)),
            Flash { sparks, lifetime } => {
                once(phase, || patterns::flash(visit, *sparks, *lifetime))
            }
            Explosion(e) => once(phase, || e.emit(visit, actor)),
            Bloom(b) => once(phase, || b.emit(visit, actor)),
            Crown(c) => once(phase, || rays::crown(visit, c.palette, c.radius, c.spread)),
            Convergence(c) => once(phase, || c.emit(visit)),
        }
        self.age = self.age.saturating_add(1);
        Ok(())
    }
}

fn once(phase: &mut u8, emit: impl FnOnce()) {
    if *phase == 0 {
        emit();
        *phase = 1;
    }
}

enum Birth {
    Sprite(BillboardEffect, [Option<u8>; 3]),
    Model(crate::model_particle::ModelParticle),
    Refraction(RefractionPulse),
}

#[derive(Default)]
struct Births {
    items: Vec<Birth>,
    shake: Option<f32>,
    release: Option<Release>,
}
#[derive(Clone, Copy)]
enum Release {
    Guided(i32),
    Toward(i32, [f32; 3]),
}
impl Births {
    fn push(&mut self, sprite: BillboardEffect) {
        self.items.push(Birth::Sprite(sprite, [None; 3]));
    }
    fn push_tinted(&mut self, sprite: BillboardEffect, tint: [Option<u8>; 3]) {
        self.items.push(Birth::Sprite(sprite, tint));
    }
    fn push_model(&mut self, model: crate::model_particle::ModelParticle) {
        self.items.push(Birth::Model(model));
    }
    fn push_refraction(&mut self, pulse: RefractionPulse) {
        self.items.push(Birth::Refraction(pulse));
    }
}
impl GameWorld {
    pub(crate) fn step_emitter(
        &mut self,
        id: i32,
        resources: &crate::ResourceLibrary,
    ) -> Result<(), String> {
        let mut output = Births::default();
        let camera = self.field_camera.as_ref().map_or([0., -1., 0.], |c| {
            std::array::from_fn(|i| c.position[i] - c.target[i])
        });
        {
            let Some(actor) = self
                .actors
                .get(&id)
                .filter(|actor| actor.emitter.is_some() && !actor.appearance.model_hidden)
            else {
                return Ok(());
            };
            let center = if actor.attachment.is_some() {
                self.attached_position(resources, id)
                    .map_err(|e| e.to_string())?
            } else {
                actor.position
            };
            let actor = self.actors.get_mut(&id).unwrap();
            let mut emitter = actor.emitter.take().unwrap();
            let result = emitter.step(
                (id, center),
                actor,
                self.tick,
                self.effect_tick,
                camera,
                &mut self.random_state,
                &mut output,
            );
            actor.emitter = Some(emitter);
            result?;
        }
        let direction = normalized([camera[0], camera[1], 0.]);
        let mut slots = None;
        for birth in output.items {
            match birth {
                Birth::Sprite(mut p, tint) => {
                    p.place(0, direction);
                    let slots = slots.get_or_insert_with(|| self.effect_slots(|_| self.tick));
                    let id = self.emit_billboard_in(p, slots)?;
                    for (channel, color) in self.billboards.get_mut(&id).unwrap().rgba[..3]
                        .iter_mut()
                        .zip(tint)
                    {
                        if let Some(color) = color {
                            *channel = color;
                        }
                    }
                }
                Birth::Model(p) => {
                    self.emit_model_particle(p, self.tick)?;
                }
                Birth::Refraction(p) => {
                    let slots = slots.get_or_insert_with(|| self.effect_slots(|_| self.tick));
                    self.emit_refraction_in(p, slots)?;
                }
            }
        }
        if let Some(release) = output.release {
            let (Release::Guided(owner) | Release::Toward(owner, _)) = release;
            for p in self
                .billboards
                .values_mut()
                .filter(|p| p.owner == Some(owner))
            {
                match (release, &mut p.controller) {
                    (Release::Guided(_), Some(BillboardController::Guided(guided))) => {
                        guided.release()
                    }
                    (
                        Release::Toward(_, target),
                        Some(BillboardController::Drift {
                            speed,
                            motion: scatter::Drift::Horizontal | scatter::Drift::Spatial,
                            ..
                        }),
                    ) => {
                        if *speed <= 0. {
                            return Err("light convergence needs positive speed".into());
                        }
                        let delta = std::array::from_fn(|i| target[i] - p.position[i]);
                        let (velocity, ticks) = travel(delta, *speed);
                        p.velocity = velocity;
                        let lifetime = ticks + 1;
                        p.rgba[3] = p.alpha(self.tick).clamp(0., 255.) as u8;
                        p.born = self.tick;
                        p.lifetime = lifetime;
                        if matches!(p.fade, Fade::Tail { .. }) {
                            p.fade = Fade::tail(lifetime);
                        }
                        p.controller = None;
                    }
                    _ => {}
                }
            }
        }
        if let Some(amount) = output.shake {
            self.field_camera
                .get_or_insert_default()
                .shake
                // Expire the shake if this emitter stops updating.
                .configure(amount, 0, 1);
        }
        Ok(())
    }
}

#[derive(Debug, Clone)]
pub(crate) struct Orbit {
    center: [f32; 3],
    axis: [f32; 3],
    radial: [f32; 3],
    radius: f32,
    radial_speed: f32,
    angle: f32,
    angular_speed: f32,
    rise: f32,
    pub trail_palette: Option<i32>,
}
impl Orbit {
    pub(crate) fn trail_origin(&self) -> [f32; 3] {
        let direction = rotated(self.radial, self.axis, self.angle - self.angular_speed);
        std::array::from_fn(|i| self.center[i] + direction[i] * self.radius)
    }
    fn new(
        center: [f32; 3],
        axis: [f32; 3],
        radius: f32,
        radial_speed: f32,
        angle: f32,
        angular_speed: f32,
    ) -> Self {
        let radial = normalized(if axis[2].abs() > 0.9 {
            [axis[2], 0., -axis[0]]
        } else {
            [-axis[1], axis[0], 0.]
        });
        Self {
            center,
            axis,
            radial,
            radius,
            radial_speed,
            angle,
            angular_speed,
            rise: 0.,
            trail_palette: None,
        }
    }
    pub fn position(&self, age: u32) -> [f32; 3] {
        let age = age as f32;
        let radial = rotated(
            self.radial,
            self.axis,
            self.angle + age * self.angular_speed,
        );
        let radius = (self.radius + age * self.radial_speed).max(0.);
        std::array::from_fn(|i| {
            self.center[i] + radial[i] * radius + if i == 2 { age * self.rise } else { 0. }
        })
    }
}
fn arrival_flash(
    position: [f32; 3],
    born: u32,
    rotation: f32,
    texture: (u32, u8),
) -> BillboardEffect {
    let mut flash = particle(position, born, 33, 16);
    flash.texture = Some(texture);
    flash.blend = Some(crate::effect::Blend::Additive);
    flash.uv = Some([0., 0., 254. / 256., 254. / 256.]);
    flash.orientation = SpriteOrientation::World;
    flash.rotation = [90., 0., rotation];
    flash.size = [0.; 2];
    flash.size_delta = 25.;
    flash.rgba[3] = 100;
    flash
}

pub(crate) fn palette(color: i32, random: &mut u32) -> u16 {
    const RANDOM_PALETTES: [u16; 7] = [101, 85, 73, 89, 77, 97, 93];
    if color < 105 {
        color as u16
    } else {
        RANDOM_PALETTES[crate::world::random(random) as usize % RANDOM_PALETTES.len()]
            + (color - 105) as u16
    }
}
fn travel(delta: [f32; 3], speed: f32) -> ([f32; 3], u32) {
    let distance = crate::effect::emission::length(delta);
    (
        normalized(delta).map(|v| v * speed),
        (distance / speed) as u32,
    )
}
fn random_rotation(mut direction: [f32; 3], rng: &mut u32) -> [f32; 3] {
    for axis in [[1., 0., 0.], [0., 1., 0.], [0., 0., 1.]] {
        direction = rotated(direction, axis, (crate::world::random(rng) % 360) as f32);
    }
    direction
}

pub(crate) fn signed(rng: &mut u32, magnitude: f32) -> f32 {
    if crate::world::random(rng).is_multiple_of(2) {
        -magnitude
    } else {
        magnitude
    }
}

fn rotated(v: [f32; 3], axis: [f32; 3], degrees: f32) -> [f32; 3] {
    let (sin, cos) = degrees.to_radians().sin_cos();
    let cross = [
        axis[1] * v[2] - axis[2] * v[1],
        axis[2] * v[0] - axis[0] * v[2],
        axis[0] * v[1] - axis[1] * v[0],
    ];
    let dot = axis.iter().zip(v).map(|(a, b)| a * b).sum::<f32>();
    std::array::from_fn(|i| v[i] * cos + cross[i] * sin + axis[i] * dot * (1. - cos))
}
fn inherit(particle: &mut BillboardEffect, actor: &Actor) {
    for (color, value) in particle.rgba[..3].iter_mut().zip(actor.script_tint) {
        if value != NEUTRAL_TINT {
            *color = value;
        }
    }
    if actor.opacity != 255 {
        particle.rgba[3] = actor.opacity;
    }
    if let Some(blend) = actor.particle_blend() {
        particle.blend = Some(blend);
    }
}

fn particle(position: [f32; 3], born: u32, palette: u16, lifetime: u32) -> BillboardEffect {
    BillboardEffect {
        recipe: crate::effect::ORB_SPRITE,
        palette: Some(palette),
        born,
        lifetime,
        position,
        fade: Fade::tail(lifetime),
        ..Default::default()
    }
}
