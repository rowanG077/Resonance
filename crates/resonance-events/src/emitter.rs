//! Scene effects share particle births, analytic paths and bounded stage timing.
mod burst;
mod column;
mod contract;
pub(crate) mod fire;
mod gathering;
mod mote;
mod native;
pub(crate) mod orbiting;
mod patterns;
mod planes;
mod rays;
pub(crate) mod scatter;
mod seal;
mod stream;
use crate::effect::emission::{ParticleRandom, normalized, rotated};
use crate::effect::{BillboardEffect, Fade, NEUTRAL_TINT, RefractionPulse, SpriteOrientation};
use crate::prelude::*;
use symphonia_constants::EmitterRecipe;

pub(crate) const PHASE_PROPERTY: i32 =
    symphonia_constants::ActorProperty::EmitterPhase.raw() as i32;

#[derive(Debug, Clone, Default)]
pub(crate) struct Assets {
    pub textures: [Option<(u32, u8)>; 2],
    pub rising_light_destination: Option<[f32; 3]>,
    pub single_tick_column_stacks: bool,
}

// Only script parameters are writable. Each emitter retains a single live
// bank in native order. Flight, rotation and birth counters survive updates
// and are reset only by the phase changes that own them.
scene_state! {
#[derive(Debug, Clone)]
pub(crate) struct Emitter {
    recipe: EmitterRecipe = recipe,
    args: [i32; 10],
    assets: Assets = assets,
    phase: u8,
    age: u32,
    angle: f32,
    emitted: u32,
    charge_size: f32,
    charge_ticks: u32,
    remaining: u32,
    velocity: Option<[f32; 3]>,
    path: Option<(crate::effect::emission::ArcPath, u32)>,
}
fn new(recipe: EmitterRecipe, assets: Assets) -> Self;
}

// One simulation visit, shared by every recipe. Birth time and the field
// effect clock can advance independently, including while a menu is open.
#[derive(Clone, Copy)]
struct Source {
    owner: i32,
    center: [f32; 3],
    clock: u32,
    camera: [f32; 3],
    speed: f32,
    age: u32,
}

impl Source {
    /// Lights share the same palette and tail fade. Stars
    /// start at a diagonal, before any recipe-specific spin is applied.
    fn light(self, image: u16, color: u16, lifetime: u32, size: f32, alpha: u8) -> BillboardEffect {
        let mut p = self.particle(color, lifetime);
        p.recipe = image;
        p.size = [size; 2];
        p.rgba[3] = alpha;
        if image == crate::effect::STAR_SPRITE {
            p.rotation[2] = 45.;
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
        let mut p = self.light(crate::effect::ORB_SPRITE, color, lifetime, diameter, alpha);
        p.fade = Fade::Linear(fade);
        p
    }

    fn particle(self, color: u16, lifetime: u32) -> BillboardEffect {
        particle(self.center, color, lifetime)
    }
}

struct Visit<'a, 'pool> {
    src: Source,
    rng: &'a mut u32,
    out: &'a mut crate::effect::Batch<'pool>,
}

mod moving;
impl Emitter {
    fn floats(&self) -> [f32; 10] {
        self.args.map(|v| v as f32)
    }
    fn words(&self) -> [u32; 10] {
        self.args.map(|v| v as u32)
    }
    /// Authored sizes, radii and streak dimensions are adjacent pairs
    /// of base and variation. A zero range still consumes a full draw.
    fn vary(&self, slot: usize, rng: &mut u32) -> f32 {
        self.args[slot] as f32 + rng.spread(self.args[slot + 1] as u32) as f32
    }
    fn vector(&self, slot: usize) -> [f32; 3] {
        std::array::from_fn(|i| self.args[slot + i] as f32)
    }
    pub(crate) fn camera_offset(&self) -> Option<f32> {
        matches!(
            self.recipe,
            EmitterRecipe::Aura | EmitterRecipe::AttachedTrail
        )
        .then_some(self.args[1] as f32)
    }
    pub(crate) fn clear_particles(&self) -> bool {
        use EmitterRecipe::*;
        match self.recipe {
            RisingOrbs => self.args[9] == 1,
            Inward => self.args[8] == 1,
            Flame | Cloud => self.args[9] != 0,
            _ => true,
        }
    }
}

impl GameWorld {
    pub(crate) fn step_emitter(
        &mut self,
        id: i32,
        resources: &crate::ResourceLibrary,
    ) -> Result<(), String> {
        let camera = self.field_camera.as_ref().map_or([0., -1., 0.], |c| {
            std::array::from_fn(|i| c.position[i] - c.target[i])
        });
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
        let src = Source {
            owner: id,
            center,
            camera,
            clock: self.effect_tick,
            age: emitter.age,
            speed: actor.movement_speed(),
        };
        let mut output = self.effects.batch(self.tick);
        output.direction = normalized([camera[0], camera[1], 0.]);
        let visit = Visit {
            src,
            rng: &mut self.story.random_state,
            out: &mut output,
        };
        let result = emitter.step(actor, visit);
        actor.emitter = Some(emitter);
        result?;
        if let Some(error) = output.error {
            return Err(error);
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
fn arrival_flash(position: [f32; 3], rotation: f32, texture: (u32, u8)) -> BillboardEffect {
    let mut flash = particle(position, 33, 16);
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

fn travel(delta: [f32; 3], speed: f32) -> ([f32; 3], u32) {
    let distance = crate::effect::emission::length(delta);
    (
        normalized(delta).map(|v| v * speed),
        (distance / speed) as u32,
    )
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

fn particle(position: [f32; 3], palette: u16, lifetime: u32) -> BillboardEffect {
    BillboardEffect {
        recipe: crate::effect::ORB_SPRITE,
        palette: Some(palette),
        lifetime,
        position,
        fade: Fade::tail(lifetime),
        ..Default::default()
    }
}
