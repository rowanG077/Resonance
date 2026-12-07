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
use crate::effect::emission::{ParticleRandom, normalized, rotated};
use crate::{
    Actor, GameWorld,
    effect::{BillboardEffect, Fade, NEUTRAL_TINT, RefractionPulse, SpriteOrientation},
};
use symphonia_constants::EmitterRecipe;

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

// Group selectors only where they share the live state and its editable
// slots. Plain recipes start empty; variants can require scene assets or
// choose a different initial configuration before script settings apply.
macro_rules! recipes {
    ($recipe:ident, $assets:ident;
     simple { $($module:ident::$simple:ident,)* }
     variants { $($group:ident::$kind:ident($selectors:pat) => $init:expr,)* }
    ) => {
        #[derive(Debug, Clone)]
        enum Kind {
            $($simple($module::$simple),)*
            $($kind($group::$kind),)*
        }
        impl Kind {
            fn new($recipe: EmitterRecipe, $assets: Assets) -> Result<Self, String> {
                use EmitterRecipe::*;
                Ok(match $recipe {
                    $($simple => Self::$simple(Default::default()),)*
                    $($selectors => Self::$kind($init),)*
                })
            }
            fn property(&mut self, slot: usize, value: Option<i32>) -> Result<i32, String> {
                match self {
                    $(Self::$simple(p) => p.property(slot, value),)*
                    $(Self::$kind(p) => p.property(slot, value),)*
                }
            }
        }
    };
}

recipes! {
    recipe, assets;
    simple {
        burst::Burst, contract::Contract, gathering::Gathering, seal::Seal,
        patterns::Cardinal, patterns::Crown, patterns::Glow, patterns::Inward,
        patterns::Portal, patterns::TwinGlow, rays::Bloom, rays::ChargedRay,
        rays::Convergence, rays::Explosion, rays::Rising, rays::Shafts, rays::SoftBurst,
    }
    variants {
        planes::Cylinder(Cylinder) => planes::Cylinder {
            palette: 0,
            textures: [
                assets.textures[0].ok_or("cylinder texture 0 is not bound")?,
                assets.textures[1].ok_or("cylinder texture 1 is not bound")?,
            ],
        },
        planes::Sheet(Sheet | BurstSheet) => planes::Sheet {
            burst: recipe == BurstSheet,
            ..Default::default()
        },
        column::Column(Column | ExpandingColumn) => column::Column {
            expands: recipe == ExpandingColumn,
            single_tick_stack: assets.single_tick_column_stacks,
            ..Default::default()
        },
        scatter::Scatter(Scatter | Cloud) => if recipe == Cloud {
            scatter::Scatter::cloud()
        } else {
            scatter::Scatter::default()
        },
        orbiting::Orbiting(Orbiting | ExpandingOrbit) => orbiting::Orbiting {
            expanding: recipe == ExpandingOrbit,
            ..Default::default()
        },
        rays::RisingOrbs(RisingOrbs | DriftingOrbs | DestinationOrbs) => rays::RisingOrbs {
            drifting: recipe != RisingOrbs,
            alpha: 255,
            fade: -1.,
            field_fog: true,
            destination: if recipe == DestinationOrbs {
                Some(assets.rising_light_destination.ok_or("light destination is not cooked")?)
            } else {
                None
            },
            ..Default::default()
        },
        stream::Stream(
            Aura | AttachedTrail | TwinTrail | Flash | SparkFlash | RadialSpray | Quake
            | Awakening | Fire | FireWithSmoke | Splash | Rain | ConvergingShafts | Spiral
            | Smoke | Flame | TargetedStars | Lightning | RisingSmoke | FilledStars | Stars
            | PlanarLights | Embers | RisingCircle | FilledSplash
        ) => stream::Stream { recipe, args: [0; 10], emitted: 0 },
        moving::Moving(
            TravelWithAfterimages | Travel | LinearTrail | ModelTrail | ChargedTrail | Ray
            | Charge | Fireball
        ) => moving::Moving::new(recipe, assets.textures[0]),
        mote::Arcing(
            Mote | VioletProjectile | PaletteProjectile | WhiteProjectile
            | ColorChangingProjectile | ColorChangingProjectileWithImpact
        ) => {
            let texture = assets.textures[0];
            if recipe == WhiteProjectile && texture.is_none() {
                return Err("projectile impact texture is not bound".into());
            }
            mote::Arcing::new(recipe, texture)
        },
    }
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
    pub(crate) fn camera_offset(&self) -> Option<f32> {
        match &self.kind {
            Kind::Stream(s)
                if matches!(s.recipe, EmitterRecipe::Aura | EmitterRecipe::AttachedTrail) =>
            {
                Some(s.args[1] as f32)
            }
            _ => None,
        }
    }
    pub(crate) fn clear_particles(&self) -> bool {
        match &self.kind {
            Kind::RisingOrbs(effect) => !effect.preserve_particles,
            Kind::Inward(effect) => effect.clear == 1,
            Kind::Stream(s) if s.recipe == EmitterRecipe::Flame => s.args[9] != 0,
            Kind::Scatter(scatter) => scatter.cloud.as_ref().is_none_or(|c| c.cleanup),
            _ => true,
        }
    }
    fn step(&mut self, actor: &mut Actor, visit: Visit<'_, '_>) -> Result<(), String> {
        let phase = &mut self.phase;
        // Native emitters take one initial draw even when this visit produces
        // no particles. Awakening also uses that sample for its star.
        let first = crate::world::random(visit.rng);
        use Kind::*;
        match &mut self.kind {
            Arcing(m) => return m.arc(visit, actor, phase),
            Moving(m) => m.step(visit, actor, phase)?,
            Stream(s) => s.particles(visit, actor, phase, first),
            ChargedRay(ray) => ray.emit(visit, phase)?,
            Cylinder(c) => c.emit(visit, phase),
            Sheet(sheet) => sheet.emit(visit, phase),
            Burst(burst) => burst.emit(visit, phase),
            TwinGlow(glow) => glow.emit(visit, *phase),
            Orbiting(o) => o.emit(visit, actor, phase)?,
            Gathering(g) => g.emit(visit, phase),
            Seal(seal) => seal.emit(visit, phase),
            Column(column) => column.emit(visit, actor, phase),
            Contract(contract) => contract.emit(visit, actor, phase),
            Shafts(shafts) => {
                if visit.src.clock.is_multiple_of(shafts.interval) {
                    shafts.emit(visit);
                }
            }
            Rising(lights) => lights.emit(visit),
            RisingOrbs(orbs) => orbs.emit(visit, actor, phase),
            Glow(glow) => glow.emit(visit),
            Portal(portal) => portal.emit(visit, actor),
            Scatter(scatter) => scatter.emit(visit, actor, *phase),
            Cardinal(c) => c.emit(visit, actor.heading, *phase),
            Inward(inward) => inward.emit(visit, phase)?,
            // These recipes can only fire again after the script resets phase.
            SoftBurst(b) => once(phase, || b.emit(visit)),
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
            rng: &mut self.random_state,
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
