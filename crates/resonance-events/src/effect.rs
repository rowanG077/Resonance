//! Billboard effects expressed as ordinary position, size, rotation and lifetime.
pub use crate::emitter::fire::sprites as fire_sprites;
pub(crate) mod emission;
mod footstep;
pub(crate) mod property;
pub(crate) mod ring;
pub(crate) mod station;
pub(crate) const BILLBOARD_LIMIT: usize = 2048;
use emission::ParticleRandom;
use resonance_content::effect::VerticalAnchor;
use symphonia_constants::SorcerersRingMode as RingMode;
pub const NEUTRAL_TINT: u8 = 64;
pub const NEUTRAL_PALETTE: u8 = 0;
pub(crate) use resonance_content::effect::sprite::*;
// The order of each native choice is part of the seeded effect sequence.
pub(crate) const TRAIL_SPRITES: [u16; 3] = [ORB_SPRITE, SEAL_SPARK_SPRITE, TRAIL_GLOW_SPRITE];
pub(crate) const MOTE_SPRITES: [u16; 3] = [ORB_SPRITE, TRAIL_GLOW_SPRITE, SEAL_SPARK_SPRITE];

#[derive(Clone, Debug)]
pub struct Palette(pub Vec<[u8; 4]>);
impl Default for Palette {
    fn default() -> Self {
        Self(vec![
            [NEUTRAL_TINT, NEUTRAL_TINT, NEUTRAL_TINT, 255];
            resonance_content::effect::FIELD_PALETTE_COLORS
        ])
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, serde::Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Blend {
    Alpha,
    Additive,
    Subtractive,
    /// Weight source RGB by the destination color.
    DestinationColor,
    InverseDestinationColor,
    /// Weight destination RGB by the source color, retaining source opacity.
    SourceColor,
    InverseSourceColor,
    AdditiveUnscaled,
    Previous,
}
impl From<resonance_content::battle_effect::ParticleBlend> for Blend {
    fn from(mode: resonance_content::battle_effect::ParticleBlend) -> Self {
        Self::ALL[mode as usize]
    }
}
impl TryFrom<i32> for Blend {
    type Error = String;
    fn try_from(value: i32) -> Result<Self, String> {
        match value & 3 {
            0 => Ok(Self::Alpha),
            1 => Ok(Self::Additive),
            2 => Ok(Self::Subtractive),
            _ => Err("inherited blend requires a preceding draw".into()),
        }
    }
}
impl Blend {
    pub const ALL: [Self; 3] = [Self::Alpha, Self::Additive, Self::Subtractive];
    pub const ACTOR_MODES: [Self; 8] = [
        Self::Alpha,
        Self::Additive,
        Self::Subtractive,
        Self::DestinationColor,
        Self::InverseDestinationColor,
        Self::SourceColor,
        Self::InverseSourceColor,
        Self::AdditiveUnscaled,
    ];

    /// Emitters copy a two-bit particle mode; actor mode 3 leaves it unchanged.
    pub fn particle_override(self) -> Option<Self> {
        match self {
            Self::DestinationColor => None,
            Self::InverseDestinationColor => Some(Self::Alpha),
            Self::SourceColor => Some(Self::Additive),
            Self::InverseSourceColor => Some(Self::Subtractive),
            Self::AdditiveUnscaled => Some(Self::Previous),
            mode => Some(mode),
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[cfg_attr(test, derive(Default))]
#[repr(i32)]
pub enum StunEffect {
    #[cfg_attr(test, default)]
    None = RingMode::Disabled as i32,
    Electric = RingMode::SylvarantElectricOrb as i32,
    Lightning = RingMode::Lightning as i32,
    Ice = RingMode::Ice as i32,
    Darkness = RingMode::Darkness as i32,
    TetheallaElectric = RingMode::TetheAllaElectricOrb as i32,
}
impl StunEffect {
    pub fn tint(self, tick: u32) -> [u8; 3] {
        match self {
            Self::Electric | Self::Lightning if tick % 10 < 5 => [128; 3],
            Self::Electric | Self::Lightning => [80, 64, 160],
            Self::None | Self::Ice | Self::Darkness | Self::TetheallaElectric => [40, 40, 255],
        }
    }
}

// Keep the public flat records used by scene initializers and presentation.
// Motion is shared; each family still owns its lifetime, opacity and growth.
macro_rules! particle {
    ($(#[$attr:meta])*
     $kind:ident($vis:vis, $orientation:ident, $position:expr, $born:expr, $delta:ident)
     { $($fields:tt)* } $($ctor:tt)*) => {
        scene_state! {
            $(#[$attr])*
            #[derive(Debug, Clone)]
            pub struct $kind {
                $vis operation: Option<crate::Operation>,
                pub born: u32 = $born,
                pub orientation: crate::effect::SpriteOrientation =
                    crate::effect::SpriteOrientation::$orientation,
                pub position: [f32; 3] = $position,
                pub rotation: [f32; 3],
                $vis velocity: [f32; 3],
                $vis angular_velocity: [f32; 3],
                $vis speed: f32,
                $vis normalize_velocity: bool,
                $($fields)*
            }
            $($ctor)*
        }
        impl $kind {
            fn advance_motion(&mut self) {
                let delta = $delta(self.velocity, self.speed, self.normalize_velocity);
                for (i, translation) in delta.into_iter().enumerate() {
                    self.position[i] += translation;
                    self.rotation[i] += self.angular_velocity[i];
                }
            }
        }
    };
}
pub(crate) use particle;
particle! {
/// An expanding world-space ripple that refracts the scene behind its plane.
RefractionPulse(pub, World, position, born, motion_delta) {
    pub draw_order: usize,
    /// Cleanup group; preserved tails remain in this group after the actor leaves.
    pub owner: Option<i32>,
    pub image: RefractionImage = RefractionImage::Ripple,
    pub palette: u8,
    pub tint: [Option<u8>; 3],
    pub rotation_order: RotationOrder,
    pub lifetime: u32 = lifetime,
    pub size: f32,
    pub growth: f32,
    pub alpha: f32 = 255.,
    pub fade: Fade = Fade::tail(lifetime),
}
/// A stationary ripple starts in the ground plane. Emitters can attach
/// ownership, rotate it toward the camera or animate the pulse's size.
pub fn ripple(position: [f32; 3], born: u32, lifetime: u32) -> Self;
}
#[derive(Debug, Clone, Copy)]
#[repr(u8)]
pub enum RefractionImage {
    Ripple,
    Air,
}
impl RefractionPulse {
    pub(crate) fn step(&mut self, tick: u32) -> bool {
        if tick > self.born {
            self.advance_motion();
            self.size += self.growth;
        }
        self.alive(tick)
    }

    fn alive(&self, tick: u32) -> bool {
        tick.saturating_sub(self.born) < self.lifetime && self.size >= 0. && self.alpha(tick) >= 0.
    }

    pub fn alpha(&self, tick: u32) -> f32 {
        if tick < self.born {
            0.
        } else {
            self.fade.alpha(self.alpha, tick - self.born)
        }
    }
}

impl crate::GameWorld {
    pub(crate) fn emit_encounter_evasion(&mut self) -> Result<(), String> {
        let Some(actor) = self.actors.get(&self.controlled_actor) else {
            return Ok(());
        };
        let mut position = actor.position;
        position[2] += 100.;
        self.effects.emit_billboard(BillboardEffect {
            palette: Some(u16::from(NEUTRAL_PALETTE)),
            // Contact runs before the field advances to its first draw.
            born: self.tick.saturating_add(1),
            position,
            size_delta: -32.,
            fade: Fade::Linear(4.5),
            ..emission::sprite(CAMERA_DISC_SPRITE, 372., 8)
        })?;
        Ok(())
    }

    pub(crate) fn emit_stun_effect(
        &mut self,
        id: i32,
        resources: &crate::ResourceLibrary,
    ) -> Result<(), String> {
        let actor = &self.actors[&id];
        if !actor
            .enemy
            .as_ref()
            .and_then(crate::Enemy::stun_effect)
            .is_some_and(|effect| matches!(effect, StunEffect::Electric | StunEffect::Lightning))
        {
            return Ok(());
        }
        let count = resources.actor_model(actor).map_or(0, |m| m.names.len());
        if count == 0 {
            return Ok(());
        }
        let node = self.random() as usize % count;
        let position = self.attachment_point(resources, id, node)?;
        const SPARK_LIFETIME: u32 = 9;
        let width = (16 + (self.random() & 15)) as f32;
        // Sparks extend downward from their attachment point.
        let height = (64 + (self.random() & 15)) as f32;
        let rotation = std::array::from_fn(|_| self.random() as f32);
        self.effects.emit_billboard(BillboardEffect {
            recipe: ELECTRIC_SPARK_SPRITE,
            orientation: SpriteOrientation::World,
            anchor: resonance_content::effect::VerticalAnchor::Top,
            palette: None,
            born: self.tick,
            lifetime: SPARK_LIFETIME,
            position,
            rotation,
            size: [width, height],
            rgba: [32, 32, 255, 247],
            fade: Fade::Linear(-8.),
            blend: Some(crate::effect::Blend::Additive),
            ..Default::default()
        })?;
        Ok(())
    }

    pub(crate) fn step_ring_stations(&mut self) -> Result<(), String> {
        if self.station_transfers.is_empty() && !self.actors.values().any(|a| a.ring_station) {
            return Ok(());
        }
        let mut transfers = std::mem::take(&mut self.station_transfers);
        let mut slots = self.effects.batch(self.tick);
        let rng = &mut self.story.random_state;
        for transfer in &mut transfers {
            transfer.update(&self.actors, self.effect_tick, rng, &mut slots)?;
        }
        let turn = self.effect_tick as f32 * 4.;
        let angle = (self.effect_tick % 360) as f32;
        // Station poses are committed before any of their particles can fail.
        for actor in self.actors.values_mut().filter(|a| a.ring_station) {
            actor.visible = true;
            actor.opacity = 64;
            actor.face(angle);
        }
        for actor in self.actors.values().filter(|a| a.ring_station) {
            let mut position = actor.position;
            position[2] += angle.to_radians().sin() * 10. + 150.;
            let [r, g, b] = actor.script_tint;
            for (life, size, mask, alpha, fade, blend) in [
                (2, 48, 7, 64, -16., None),
                (3, 40, 3, 128, -64., Some(Blend::Alpha)),
            ] {
                let size = (size + (crate::world::random(rng) & mask)) as f32;
                let mut glow = emission::sprite(STATION_GLOW_SPRITE, size, life);
                glow.position = position;
                glow.rgba = [r, g, b, alpha];
                glow.fade = Fade::Linear(fade);
                glow.blend = blend;
                slots.emit(glow)?;
            }
            for spin in [turn, -turn * 2.] {
                let size = (80 + (crate::world::random(rng) & 3)) as f32;
                let mut halo = emission::sprite(STATION_HALO_SPRITE, size, 5);
                halo.position = position;
                halo.palette = Some(u16::from(NEUTRAL_PALETTE));
                halo.rotation[2] = spin;
                halo.rgba[3] = 255;
                halo.fade = Fade::Linear(-48.);
                slots.emit(halo)?;
            }
        }
        for transfer in &transfers {
            transfer.draw(&self.actors, self.effect_tick, rng, &mut slots)?;
        }
        transfers.retain(|transfer| transfer.operation.is_pending());
        self.station_transfers = transfers;
        Ok(())
    }
}

scene_state! {
/// The three particle families share script handles and an update boundary.
/// Sprites and refraction pulses also compete for the same draw slots.
pub struct Pool {
    pub billboards: std::collections::BTreeMap<i32, BillboardEffect> => fork,
    pub refractions: std::collections::BTreeMap<i32, RefractionPulse> => fork,
    pub model_particles: std::collections::BTreeMap<i32, crate::model_particle::ModelParticle> => fork,
    pub palette: Palette => clone,
    pub(crate) effect_changes: Vec<(i32, u32, property::Change)> => clone,
    pub(crate) particles_before_update: i32 => copy,
    pub(crate) next_particle: i32 => copy,
}
}
/// A batch shares a simulation tick and a single free-slot scan. Draw order
/// advances monotonically, except when a birth is already invisible.
pub(crate) struct Batch<'a> {
    pool: &'a mut Pool,
    pub tick: u32,
    slots: Option<Slots>,
    pub direction: [f32; 3],
    pub error: Option<String>,
    pub shake: Option<f32>,
}
struct Slots {
    free: [u64; BILLBOARD_LIMIT / 64],
    cursor: usize,
    available: usize,
}

impl Pool {
    fn slots(&self, tick: u32) -> Slots {
        let sprites = self
            .billboards
            .values()
            .filter_map(|p| p.alive(tick).then_some(p.draw_order));
        let pulses = self
            .refractions
            .values()
            .filter_map(|p| p.alive(tick).then_some(p.draw_order));
        let mut free = [u64::MAX; BILLBOARD_LIMIT / 64];
        let mut available = BILLBOARD_LIMIT;
        for order in sprites.chain(pulses) {
            free[order / 64] &= !(1 << (order % 64));
            available = available.saturating_sub(1);
        }
        Slots {
            free,
            available,
            cursor: 0,
        }
    }
}

impl Batch<'_> {
    fn slots(&mut self) -> &mut Slots {
        self.slots.get_or_insert_with(|| self.pool.slots(self.tick))
    }

    fn available(&mut self) -> usize {
        self.slots().available
    }

    fn reserve(&mut self, alive: bool) -> Result<(i32, usize), String> {
        let slots = self.slots();
        while slots.free.get(slots.cursor) == Some(&0) {
            slots.cursor += 1;
        }
        let word = slots
            .free
            .get_mut(slots.cursor)
            .ok_or("billboard effect limit exceeded")?;
        let order = slots.cursor * 64 + word.trailing_zeros() as usize;
        if alive {
            *word &= *word - 1;
            slots.available = slots.available.saturating_sub(1);
        }
        Ok((self.pool.allocate_effect()?, order))
    }

    fn trails(mut self, trails: Vec<(BillboardEffect, usize)>) -> Result<(), String> {
        if trails.is_empty() {
            return Ok(());
        }
        // Traverse the draw list once. A slot behind the draw head can be
        // reused if it will be free at the next presentation, including
        // afterimages submitted in this pass.
        let next = self.tick.wrapping_add(1);
        let mut future = self.pool.slots(next).free;
        let mut drawn = 0;
        for (trail, head) in trails {
            let slots = self.slots();
            for order in drawn..head {
                let i = order / 64;
                let bit = 1 << (order % 64);
                if future[i] & bit != 0 {
                    slots.free[i] |= bit;
                    slots.cursor = slots.cursor.min(i);
                } else {
                    slots.free[i] &= !bit;
                }
            }
            drawn = head;
            let handle = self.emit(trail)?;
            let trail = self.pool.billboards.get_mut(&handle).unwrap();
            trail.born += u32::from(trail.draw_order <= head);
            if trail.alive(next) {
                future[trail.draw_order / 64] &= !(1 << (trail.draw_order % 64));
            }
        }
        Ok(())
    }

    pub fn emit(&mut self, p: BillboardEffect) -> Result<i32, String> {
        self.sprite(p, [0; 3])
    }

    fn sprite(&mut self, mut p: BillboardEffect, tint: [u8; 3]) -> Result<i32, String> {
        if let Some(index) = p.palette.take() {
            let rgb = self
                .pool
                .palette
                .0
                .get(usize::from(index))
                .ok_or("effect palette is outside the field palette")?;
            for (color, &inherited) in p.rgba[..3].iter_mut().zip(rgb) {
                if *color == NEUTRAL_TINT {
                    *color = inherited;
                }
            }
        }
        // Flame overrides the resolved palette, even at neutral intensity.
        for (channel, value) in p.rgba.iter_mut().zip(tint) {
            if value != 0 {
                *channel = value;
            }
        }
        p.born = self.tick;
        let (handle, order) = self.reserve(p.alive(self.tick))?;
        p.draw_order = order;
        self.pool.billboards.insert(handle, p);
        Ok(handle)
    }

    pub fn refract(&mut self, mut p: RefractionPulse) -> Result<i32, String> {
        p.born = self.tick;
        let (handle, order) = self.reserve(p.alive(self.tick))?;
        p.draw_order = order;
        self.pool.refractions.insert(handle, p);
        Ok(handle)
    }
}

/// Actor and ring recipes continue sampling their random stream after a
/// failed allocation, preserving the already submitted prefix.
impl Batch<'_> {
    pub fn owned(&mut self, id: i32) -> impl Iterator<Item = &mut BillboardEffect> {
        self.pool
            .billboards
            .values_mut()
            .filter(move |p| p.owner == Some(id))
    }
    pub fn push(&mut self, sprite: BillboardEffect) {
        self.push_tinted(sprite, [0; 3]);
    }
    pub fn push_tinted(&mut self, mut sprite: BillboardEffect, tint: [u8; 3]) {
        if self.error.is_none() {
            sprite.pose(0, self.direction);
            self.error = self.sprite(sprite, tint).err();
        }
    }
    pub fn push_model(&mut self, model: crate::model_particle::ModelParticle) {
        if self.error.is_none() {
            self.error = self.pool.emit_model_particle(model, self.tick).err();
        }
    }
    pub fn push_refraction(&mut self, pulse: RefractionPulse) {
        if self.error.is_none() {
            self.error = self.refract(pulse).err();
        }
    }
}

impl Pool {
    pub fn emit_billboard(&mut self, p: BillboardEffect) -> Result<i32, String> {
        self.batch(p.born).emit(p)
    }
    pub fn emit_refraction(&mut self, p: RefractionPulse) -> Result<i32, String> {
        self.batch(p.born).refract(p)
    }
    pub(crate) fn batch(&mut self, tick: u32) -> Batch<'_> {
        Batch {
            pool: self,
            tick,
            direction: [0.; 3],
            slots: None,
            error: None,
            shake: None,
        }
    }
    pub(crate) fn allocate_effect(&mut self) -> Result<i32, String> {
        self.next_particle = self
            .next_particle
            .checked_add(1)
            .ok_or("effect handle overflow")?;
        Ok(self.next_particle)
    }
}

/// Wind-blown leaves tumble around three world axes, rather than facing the camera.
#[derive(Debug, Clone)]
pub(crate) struct Flutter {
    rising: bool,
    fall_speed: f32,
    initial_variation: Option<f32>,
    spin: f32,
    heading: f32,
    turn_after: f32,
}

impl Flutter {
    pub(crate) fn pending(recipe: &resonance_content::effect::FlutterRecipe, rising: bool) -> Self {
        let direction = if rising { -1. } else { 1. };
        Self {
            rising,
            fall_speed: recipe.fall_speed * direction,
            initial_variation: Some(recipe.fall_variation * direction),
            spin: recipe.spin,
            heading: 0.,
            turn_after: 0.,
        }
    }
    fn initialize(&mut self, rotation: &mut [f32; 3], rng: &mut u32) {
        let Some(variation) = self.initial_variation.take() else {
            return;
        };
        let duration = rng.sample(32) + 5.;
        self.turn_after = -rng.signed(duration);
        self.fall_speed -= rng.sample(32) * variation;
        *rotation = std::array::from_fn(|_| crate::world::random(rng) as f32);
    }
    fn step(&mut self, position: &mut [f32; 3], rotation: &mut [f32; 3], tick: u32, rng: &mut u32) {
        self.initialize(rotation, rng);
        self.turn_after -= 1.;
        if self.turn_after < 0. {
            self.turn_after = rng.sample(64) + 5.;
            self.heading += rng.sample(90) - 45.;
            rotation[1] -= rng.sample(4);
            rotation[0] += rng.sample(4);
        }
        rotation[2] += self.spin;
        // Integrate wind over the interval beginning at the preceding update.
        let sway = (tick.wrapping_sub(1) as f32).to_radians().sin();
        let (sin, cos) = self.heading.to_radians().sin_cos();
        position[0] += sway * cos;
        position[1] += sway * sin;
        position[2] -= self.fall_speed;
    }
}

#[cfg(test)]
mod flutter_tests {
    use super::*;

    fn leaf(turn_after: f32) -> Flutter {
        Flutter {
            rising: false,
            fall_speed: 2.,
            initial_variation: None,
            spin: 0.2,
            heading: 0.,
            turn_after,
        }
    }

    #[test]
    fn reusing_a_particle_slot_preserves_random_motion_order() {
        let flutter = BillboardEffect {
            lifetime: 30,
            controller: Some(BillboardController::Flutter(leaf(0.))),
            ..Default::default()
        };
        let mut ordered = crate::GameWorld::default();
        for _ in 0..3 {
            ordered.effects.emit_billboard(flutter.clone()).unwrap();
        }
        let mut reused = crate::GameWorld::default();
        let hole = reused
            .effects
            .emit_billboard(BillboardEffect {
                lifetime: 1,
                ..Default::default()
            })
            .unwrap();
        reused.effects.emit_billboard(flutter.clone()).unwrap();
        reused.effects.billboards.remove(&hole);
        // A single burst fills slot 0, skips the live particle and takes slot 2.
        let mut batch = reused.effects.batch(reused.tick);
        batch.emit(flutter.clone()).unwrap();
        batch.emit(flutter).unwrap();
        for tick in 1..=20 {
            for world in [&mut ordered, &mut reused] {
                world.tick = tick;
                world.step_billboards(tick);
            }
            let poses = |world: &crate::GameWorld| {
                let mut poses = world
                    .effects
                    .billboards
                    .values()
                    .map(|p| (p.draw_order, p.position, p.rotation))
                    .collect::<Vec<_>>();
                poses.sort_by_key(|p| p.0);
                poses
            };
            assert_eq!(poses(&ordered), poses(&reused), "tick {tick}");
        }
    }

    #[test]
    fn leaves_fall_sway_and_spin() {
        let mut motion = leaf(10.);
        let mut position = [0., 0., 100.];
        let mut rotation = [0.; 3];
        let mut seed = 1;
        for tick in 1..=30 {
            motion.step(&mut position, &mut rotation, tick, &mut seed);
        }
        assert!(position[2] < 100.);
        assert!(position[0].hypot(position[1]) > 0.);
        assert!(rotation[2] > 0.);
        rotation = [90.; 3];
        motion.step(&mut position, &mut rotation, 31, &mut seed);
        assert!(
            rotation[2] > 90.,
            "flutter continues from the changed rotation"
        );
    }
}

scene_state! {
#[derive(Debug, Clone, PartialEq)]
pub struct CharacterLight {
    pub position: LightPosition = LightPosition::Relative([60000., -60000., 140.]),
    pub strength: u8 = 192,
    pub shade: [u8; 3] = [48; 3],
    pub bright: [u8; 3] = [64; 3],
    pub color_step: u16 = 4,
    pub mode: u8,
}
}
#[derive(Debug, Clone, PartialEq)]
pub enum LightPosition {
    Relative([f32; 3]),
    World([f32; 3]),
    Actor { id: i32, height: f32 },
}
impl CharacterLight {
    pub(crate) fn set(&mut self, operation: i32, value: [i32; 3]) -> Result<(), String> {
        let color = || value.map(|v| (v / 4) as u8);
        match operation {
            0 => {
                self.bright = color();
                // GameCube derives shade from the full quotient before byte truncation.
                self.shade = value.map(|v| (v / 4 * 3 / 4) as u8);
            }
            1 => self.mode = value[0] as u8,
            2 => self.strength = value[0] as u8,
            3 => self.position = LightPosition::Relative(value.map(|v| v as f32)),
            4 => self.position = LightPosition::World(value.map(|v| v as f32)),
            5 => {
                let (sx, cx) = (value[0] as f32).to_radians().sin_cos();
                let (sz, cz) = (value[2] as f32).to_radians().sin_cos();
                self.position =
                    LightPosition::Relative([10000. * sz, -10000. * cz * cx, -10000. * cz * sx]);
            }
            6 => {
                self.position = LightPosition::Actor {
                    id: value[0],
                    height: value[1] as f32,
                }
            }
            7 => self.bright = color(),
            8 => self.shade = color(),
            9 => self.color_step = value[0] as u16,
            _ => return Err("character light operation is not implemented".into()),
        }
        Ok(())
    }
    pub fn approach(&mut self, target: &Self) {
        let step = i32::from(target.color_step);
        let approach = |current: [u8; 3], next: [u8; 3]| {
            std::array::from_fn(|i| {
                let delta = i32::from(next[i]) - i32::from(current[i]);
                (i32::from(current[i]) + delta.clamp(-step, step)) as u8
            })
        };
        let shade = approach(self.shade, target.shade);
        let bright = approach(self.bright, target.bright);
        *self = target.clone();
        self.shade = shade;
        self.bright = bright;
    }
}

particle! {
BillboardEffect(pub, Camera, [0.; 3], 0, motion_delta) {
    /// Vacated positions are reused in the shared update and translucent draw order.
    pub draw_order: usize,
    /// Cleanup group; preserved tails remain in this group after the actor leaves.
    pub owner: Option<i32>,
    pub owner_tail: OwnerTail,
    pub field_fog: bool = true,
    pub recipe: u16,
    /// Starting age within the sprite's texture animation.
    pub texture_phase: u32 = 1,
    /// Atlas rectangle for a fixed crop.
    pub uv: Option<[f32; 4]>,
    /// Scene texture resource and image index.
    pub texture: Option<(u32, u8)>,
    pub anchor: VerticalAnchor = VerticalAnchor::Center,
    /// Birth recipe: resolves neutral RGB channels before the particle is stored.
    pub palette: Option<u16>,
    pub lifetime: u32,
    pub(crate) controller: Option<BillboardController>,
    pub gravity: f32,
    pub rotation_order: RotationOrder,
    pub size: [f32; 2],
    pub size_delta: f32,
    pub rgba: [u8; 4] = [NEUTRAL_TINT, NEUTRAL_TINT, NEUTRAL_TINT, 255],
    /// A direct opacity write affects one presentation while the fade continues.
    pub(crate) alpha_override: Option<(u32, u8)>,
    pub fade: Fade = Fade::Linear(0.),
    pub blend: Option<Blend>,
}
}

#[derive(Debug, Clone, Copy, Default)]
pub enum OwnerTail {
    #[default]
    Keep,
    Fade(u32),
}
#[derive(Debug, Clone, Copy)]
pub enum SpriteOrientation {
    Camera,
    World,
    /// World-space quad with rotations authored in a Y-up coordinate system.
    WorldYUp,
}

#[derive(Debug, Clone, Copy, Default)]
pub enum RotationOrder {
    #[default]
    Zyx,
    Zxy,
    Xyz,
    Xzy,
    Yxz,
    Yzx,
}

#[derive(Debug, Clone)]
pub(crate) enum BillboardController {
    Orbit(crate::emitter::Orbit),
    Guided(crate::emitter::orbiting::Guided),
    Stretch([f32; 2]),
    Drift {
        direction: [f32; 3],
        speed: f32,
        rise: f32,
        motion: crate::emitter::scatter::Drift,
    },
    Accelerate {
        multiplier: f32,
        delta: [f32; 3],
    },
    Flutter(Flutter),
    TextureStrip {
        columns: u32,
        ticks: u32,
    },
    CameraOffset {
        emitter: Option<(i32, u64)>,
        center: [f32; 3],
        distance: f32,
    },
}

#[derive(Debug, Clone, Copy)]
pub enum Fade {
    Linear(f32),
    RiseFall {
        rise_ticks: u32,
        step: f32,
    },
    /// Reduce the current byte opacity according to the remaining lifetime.
    Proportional,
    /// Fade by eight alpha units per tick, retaining the last positive level until expiry.
    Tail {
        after: u32,
    },
}
impl Fade {
    pub(crate) const TAIL_UPDATES: u32 = 32;

    pub const fn tail(lifetime: u32) -> Self {
        Self::Tail {
            after: lifetime.saturating_sub(Self::TAIL_UPDATES),
        }
    }
    fn alpha(self, alpha: f32, age: u32) -> f32 {
        match self {
            Self::Linear(delta) => (alpha + delta * age as f32).floor(),
            Self::RiseFall { rise_ticks, step } => {
                let ramp = if age <= rise_ticks {
                    age as f32
                } else {
                    (2 * rise_ticks + 1) as f32 - age as f32
                };
                (ramp * step).floor()
            }
            Self::Proportional => alpha,
            Self::Tail { after } => Self::tail_alpha(alpha, age.saturating_sub(after)),
        }
    }

    pub(crate) fn tail_alpha(alpha: f32, updates: u32) -> f32 {
        const STEP: f32 = 8.;
        let minimum = if alpha > 0. {
            (alpha - 1.).rem_euclid(STEP) + 1.
        } else {
            0.
        };
        (alpha - STEP * updates as f32).max(minimum)
    }
}
#[derive(Debug, Clone, Copy, serde::Serialize)]
pub struct Paralysis {
    pub actor: i32,
    pub frame: u8,
}

impl BillboardEffect {
    /// The first pose and later updates share one controller. A stretch or
    /// guide moves at birth, while an orbit or aura only sets its origin.
    fn pose(&mut self, age: u32, direction: [f32; 3]) {
        use BillboardController::*;
        match &mut self.controller {
            Some(Stretch(growth)) => {
                for (size, growth) in self.size.iter_mut().zip(growth) {
                    *size += *growth;
                }
            }
            Some(Guided(guide)) => {
                if let Some((velocity, lifetime)) = guide.step(&mut self.position) {
                    self.controller = None;
                    self.velocity = velocity;
                    self.born += age;
                    self.lifetime = lifetime;
                    self.fade = Fade::tail(lifetime);
                }
            }
            Some(Orbit(orbit)) => {
                self.position = orbit.position(age);
                if age == 0 {
                    return;
                }
            }
            Some(CameraOffset {
                center,
                distance,
                emitter,
            }) => {
                let position = std::array::from_fn(|i| center[i] - direction[i] * *distance);
                if age == 0 && emitter.is_some() {
                    self.step();
                }
                self.position = position;
                if age == 0 {
                    return;
                }
            }
            _ if age == 0 => return,
            Some(TextureStrip { columns, ticks }) => {
                let left = age / *ticks % *columns;
                let width = 1. / *columns as f32;
                self.uv = Some([
                    left as f32 * width,
                    0.,
                    (left + 1) as f32 * width - 1. / 256.,
                    254. / 256.,
                ]);
            }
            Some(Accelerate { multiplier, delta }) => {
                for (velocity, delta) in self.velocity.iter_mut().zip(delta) {
                    *velocity = *velocity * *multiplier + *delta;
                }
            }
            _ => {}
        }
        self.step();
    }

    pub fn poison(position: [f32; 3], size: f32, speed: f32, born: u32) -> Self {
        Self {
            recipe: ORB_SPRITE,
            born,
            lifetime: 21,
            position,
            velocity: [0., 0., speed],
            size: [size; 2],
            rgba: [13, 63, 4, 255],
            ..Default::default()
        }
    }

    pub fn rising_spark(
        position: [f32; 3],
        size: f32,
        speed: f32,
        born: u32,
        effect_tick: u32,
    ) -> Self {
        Self {
            recipe: SPINNING_STAR_SPRITE,
            born,
            lifetime: 61,
            position,
            velocity: [0., 0., speed],
            rotation: [0., 0., (effect_tick & 127) as f32],
            angular_velocity: [0., 0., 1.],
            size: [size; 2],
            ..Default::default()
        }
    }

    pub fn step(&mut self) {
        self.advance_motion();
        self.velocity[2] += self.gravity;
        for size in &mut self.size {
            *size += self.size_delta;
        }
    }
    fn alive(&self, tick: u32) -> bool {
        tick.saturating_sub(self.born) < self.lifetime
            && self.size_alive(tick)
            && self.alpha(tick) >= 0.
    }
    fn size_alive(&self, tick: u32) -> bool {
        // Scripted strips can reverse their quad with a signed dimension. The
        // birth is presented before motion performs its size retirement check.
        tick <= self.born || self.size.iter().all(|size| *size >= 0.)
    }
    pub fn alpha(&self, tick: u32) -> f32 {
        if let Some((at, alpha)) = self.alpha_override
            && tick == at
        {
            return f32::from(alpha);
        }
        self.fade
            .alpha(f32::from(self.rgba[3]), tick.saturating_sub(self.born))
    }
}

fn motion_delta(velocity: [f32; 3], speed: f32, normalized: bool) -> [f32; 3] {
    if normalized {
        emission::normalized(velocity).map(|component| component * speed)
    } else {
        velocity
    }
}

// Motion and trail sampling must consume random draws in visual slot order.
fn draw_order<T>(items: impl Iterator<Item = (usize, T)>) -> impl Iterator<Item = T> {
    let mut effects: Vec<_> = items.collect();
    effects.sort_unstable_by_key(|e| e.0);
    effects.into_iter().map(|(_, item)| item)
}

impl crate::GameWorld {
    pub(crate) fn initialize_billboards(&mut self) {
        self.flutter(None);
    }

    /// Only flutter needs a random draw during ordinary motion. Late births
    /// take their first sample after the scripts have run.
    fn flutter(&mut self, clock: Option<u32>) {
        let leaves = self.effects.billboards.values_mut().filter_map(|p| {
            let BillboardController::Flutter(f) = p.controller.as_mut()? else {
                return None;
            };
            let due = match clock {
                Some(_) => p.born < self.tick,
                None => p.born <= self.tick && f.initial_variation.is_some(),
            };
            due.then_some((p.draw_order, (f, &mut p.position, &mut p.rotation)))
        });
        let rng = &mut self.story.random_state;
        for (f, position, rotation) in draw_order(leaves) {
            match clock {
                Some(tick) => f.step(position, rotation, tick, rng),
                None => f.initialize(rotation, rng),
            }
        }
    }

    pub(crate) fn step_wandering_billboards(&mut self) {
        let wandering = self.effects.billboards.values_mut().filter_map(|p| {
            matches!(p.controller, Some(BillboardController::Drift { .. }))
                .then_some((p.draw_order, p))
        });
        for effect in draw_order(wandering) {
            let Some(BillboardController::Drift {
                direction,
                speed,
                rise,
                motion,
            }) = &mut effect.controller
            else {
                continue;
            };
            let born = effect.born == self.tick;
            let turns = !matches!(motion, crate::emitter::scatter::Drift::Fixed);
            let velocity = |v| emission::normalized(v).map(|v| v * *speed);
            // Wandering particles take one extra step before presentation.
            if born && turns {
                motion.turn(direction, &mut self.story.random_state);
                for (p, v) in effect.position.iter_mut().zip(velocity(*direction)) {
                    *p += v;
                }
            }
            if !born || turns {
                direction[2] += *rise;
                motion.turn(direction, &mut self.story.random_state);
            }
            effect.velocity = velocity(*direction);
        }
    }

    pub(crate) fn step_billboards(&mut self, effect_tick: u32) {
        let direction = self.field_camera.as_ref().map_or([0.; 3], |camera| {
            let delta = [
                camera.position[0] - camera.target[0],
                camera.position[1] - camera.target[1],
                0.,
            ];
            let length = delta[0].hypot(delta[1]);
            delta.map(|v| if length == 0. { 0. } else { v / length })
        });
        self.effects.billboards.retain(|_, effect| {
            if !effect.alive(self.tick) {
                return false;
            }
            if self.tick <= effect.born {
                return true;
            }
            if matches!(effect.fade, Fade::Proportional) {
                let remaining = effect.lifetime.saturating_sub(self.tick - effect.born);
                if remaining > 1 {
                    effect.rgba[3] -= (u32::from(effect.rgba[3]) / remaining) as u8;
                }
            }
            if matches!(effect.controller, Some(BillboardController::Flutter(_))) {
                return true;
            }
            effect.pose(self.tick - effect.born, direction);
            // Attached trails use the offset captured on the preceding visit.
            if let Some(BillboardController::CameraOffset {
                emitter: Some((id, instance)),
                distance,
                ..
            }) = &mut effect.controller
                && let Some(actor) = self.actors.get(id)
                && actor.instance == *instance
                && let Some(offset) = actor.emitter.as_ref().and_then(|e| e.camera_offset())
            {
                *distance = offset;
            }
            effect.size_alive(self.tick)
        });
        self.flutter(Some(effect_tick));
    }

    pub(crate) fn emit_orbit_trails(&mut self) -> Result<(), String> {
        let sources = self.effects.billboards.values().filter_map(|p| {
            let BillboardController::Orbit(orbit) = p.controller.as_ref()? else {
                return None;
            };
            Some((p.draw_order, (p, orbit, orbit.trail_palette?)))
        });
        // Sample every afterimage before allocation, even if the pool fills.
        let mut trails = Vec::new();
        for (effect, orbit, palette) in draw_order(sources) {
            for batch in 0..if self.tick == effect.born { 2 } else { 1 } {
                let mut trail = effect.clone();
                trail.controller = None;
                trail.owner = None;
                if self.tick == effect.born && batch == 0 {
                    trail.position = orbit.trail_origin();
                }
                trail.recipe = self.story.random_state.pick(TRAIL_SPRITES);
                trail.palette = Some(self.story.random_state.palette(palette));
                trail.rgba[..3].fill(NEUTRAL_TINT);
                trail.lifetime = 61;
                trail.rgba[3] = 255;
                trail.rotation = [0.; 3];
                trail.angular_velocity[2] = self.story.random_state.signed(3.);
                trail.fade = Fade::Linear(-10.);
                trails.push((trail, effect.draw_order));
            }
        }
        self.effects.batch(self.tick).trails(trails)
    }
}
