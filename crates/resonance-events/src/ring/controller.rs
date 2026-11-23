//! One owner for ring timing, contacts, recovery and visual lifetimes.
use super::{BubblePhase, CallColor, ElectricOrbKind, Hit, SorcerersRing as Ability};
use crate::animation::slot;
use crate::effect::{StunEffect, ring::Visuals};
use crate::projectile::{ChainImpulse, Shot, VisualLift};
use crate::{Actor, Animation, EventRuntime, GameWorld, Operation, PlayerSize, ResourceLibrary};
use crate::{ResourceKind, camera::FogEffect, model_particle::ModelParticle};
use anyhow::{Context, Result};
use resonance_content::field::{RING_BEAM_RESOURCE, RING_BOMB_RESOURCE};
use resonance_content::{
    field::{RingScenery, ServiceMotion},
    field_audio::ServiceCue,
};

const WINDUP_TICKS: u32 = 8;
const BOMB_PLACEMENT_TICKS: u32 = 9;
const SHRINK_TRANSFORM_TICKS: u32 = 3;
const RECOVERY_AFTER_LAUNCH_TICKS: u32 = 24;
const MIST_RECOVERY_TICKS: u32 = 62;
const MUZZLE_HEIGHT: f32 = 100.;
const CONTACT_RADIUS: f32 = 20.;
const ORB_FLIGHT_TICKS: u32 = 20;
const ORB_RADIUS: f32 = 30.;
const SUNLIGHT_EXPOSURE: u32 = 240;
// Each obstacle reserves eight actor IDs for its light-contact markers.
const SUNLIGHT_TARGET_GROUP_SIZE: i32 = 8;
const SUNLIGHT_MUZZLE_OFFSET: [f32; 3] = [0., -20., 0.];
const BUBBLE_RISE_TICKS: u32 = 60;
const BUBBLE_OPACITY: f32 = 96.;
const BUBBLE_FADE_IN_STEP: f32 = 4.;
const BUBBLE_FADE_OUT_STEP: f32 = 2.;
const BUBBLE_CENTER_HEIGHT: f32 = 90.;
const BUBBLE_FLOAT_HEIGHT: f32 = 40.;
const BUBBLE_LANDING_MARGIN: f32 = 5.;
const BUBBLE_TURN_PER_TICK: f32 = 4.;
const BOMB_FUSE_TICKS: u32 = 180;
const BOMB_BLAST_TICKS: u32 = 60;
const RADAR_TICKS: u32 = 600;
const RADAR_INTERRUPTION_TICKS: u32 = 15;
const RADAR_CALLBACK_TICK: u32 = RADAR_TICKS - FADE_TICKS / 2 + 1;
const FADE_TICKS: u32 = 30;
const RING_LAUNCH_FLAG: u16 = 21;
const PROJECTILE_STUN_TICKS: i16 = 240;
const BOMB_RADIUS: f32 = 130.;
const BOMB_STAGGER_RADIUS: f32 = 120.;
const BOMB_STAGGER_TICKS: u32 = 62;
const EARTHQUAKE_COLUMN_TICKS: u32 = 20;
const QUAKE_TICKS: u32 = 120;
const QUAKE_FADE_TICKS: u32 = 40;
const QUAKE_END: u32 = EARTHQUAKE_COLUMN_TICKS + QUAKE_TICKS;

#[derive(Default, Clone)]
pub(crate) struct Controller {
    casts: Vec<Cast>,
}

impl Controller {
    pub(crate) fn fork(&self, fork: &mut crate::OperationFork) -> Self {
        let mut result = self.clone();
        for cast in &mut result.casts {
            cast.operation = fork.fork(&cast.operation);
            cast.callbacks = cast.callbacks.iter().map(|op| fork.fork(op)).collect();
        }
        result
    }
}

#[derive(Clone, Copy, PartialEq)]
enum Phase {
    Windup,
    Flight(Projectile),
    OrbHeld(Projectile),
    BubbleRising,
    BubbleFloating,
    BubbleFalling,
    Call,
    Earthquake,
    Done,
    BombFuse(i32),
    BombBlast(i32),
    /// The interruption tick fixes the ramp origin while the cast clock keeps running.
    Radar(i32, Option<u32>),
    SunlightBeam(SunlightExposure),
    SunlightFade(u32),
}

#[derive(Clone, Copy, Default, PartialEq)]
struct SunlightExposure {
    group: Option<i32>,
    charge: u32,
    hit: bool,
    cleared: bool,
}

#[derive(Clone, Copy, PartialEq)]
enum Pause {
    Freeze,
    Animate,
    Continue,
}
#[derive(Clone)]
struct Cast {
    ability: Ability,
    actor: i32,
    source_instance: u64,
    phase: Phase,
    age: u32,
    recovery: u32,
    pose: Option<Pose>,
    shot: Shot,
    models: Vec<i32>,
    operation: Operation,
    callbacks: Vec<Operation>,
}

#[derive(Clone)]
struct Pose {
    previous: Option<Animation>,
    scripted: bool,
    started: u32,
    slot: u16,
    flash: bool,
}

#[derive(Clone, Copy, PartialEq)]
struct Projectile {
    lifetime: u32,
    speed: f32,
    sound: ServiceCue,
    volume: u8,
    stun: Option<(StunEffect, i16)>,
    hold: Option<u32>,
}

impl Ability {
    fn recovery(self) -> u32 {
        match self {
            Self::Mana | Self::Darkness => MIST_RECOVERY_TICKS,
            Self::Earthquake => QUAKE_END,
            Self::AnimalCall(_) => 40,
            Self::Bubble(_) => 180,
            Self::Bomb => BOMB_PLACEMENT_TICKS + RECOVERY_AFTER_LAUNCH_TICKS,
            _ => WINDUP_TICKS + RECOVERY_AFTER_LAUNCH_TICKS,
        }
    }

    fn projectile(self) -> Option<Projectile> {
        use Ability::*;
        use ServiceCue::*;
        // A fire shot stuns without a visual reaction. No stun is a separate choice.
        let stun = |effect| Some((effect, PROJECTILE_STUN_TICKS));
        let orb = |cue, speed, hold, effect, duration| Projectile {
            lifetime: ORB_FLIGHT_TICKS,
            speed,
            sound: cue,
            volume: 127,
            stun: Some((effect, duration)),
            hold: Some(hold),
        };
        let (lifetime, range, sound, volume, stun) = match self {
            Fire => (20, 300., RingFire, 127, stun(StunEffect::None)),
            Water => (20, 300., RingWater, 40, None),
            Wind => (30, 300., RingWind, 127, None),
            LongRangeFire => (30, 500., RingFire, 0, stun(StunEffect::None)),
            Mana => (60, 150., RingMana, 64, None),
            Lightning(_) => (30, 400., RingLightning, 127, stun(StunEffect::Lightning)),
            Ice => (30, 300., RingIce, 127, stun(StunEffect::Ice)),
            Darkness => (60, 300., RingDarkness, 127, stun(StunEffect::Darkness)),
            ElectricOrb(ElectricOrbKind::Sylvarant) => {
                return Some(orb(RingElectric, 22.5, 300, StunEffect::Electric, 420));
            }
            ElectricOrb(ElectricOrbKind::Tethealla) => {
                return Some(orb(
                    RingElectricTethealla,
                    15.,
                    120,
                    StunEffect::TetheallaElectric,
                    300,
                ));
            }
            _ => return None,
        };
        Some(Projectile {
            lifetime,
            speed: range / lifetime as f32,
            sound,
            volume,
            stun,
            hold: None,
        })
    }
}

impl EventRuntime {
    /// Activate from field input; saved party state is the only ability selection.
    pub fn activate_ring(&mut self, pressed: bool) -> Result<()> {
        let world = &self.world;
        let sliding = |actor: &Actor| {
            actor.ground_attributes & resonance_content::field::SLIDING_SURFACE != 0
        };
        if !self.player_has_control()
            || world
                .actors
                .get(&world.controlled_actor)
                .is_some_and(sliding)
        {
            return Ok(());
        }
        let held = world.input.held.contains(crate::input::Button::Ring);
        let Some(party) = self.world.party.as_mut().filter(|p| !p.items.is_empty()) else {
            return Ok(());
        };
        let selector = symphonia_script::vm::NativeValue::Scalar(i32::from(super::ITEM));
        let item = self
            .resources
            .key_if_bound::<resonance_content::items::Entry>(&selector)
            .map_err(anyhow::Error::msg)?;
        if !item.is_some_and(|id| party.items.get(&id).is_some_and(|n| *n > 0)) {
            return Ok(());
        }
        let mut ability = party.travel.sorcerers_ring;
        if !pressed && !(held && ability == Ability::Sunlight) {
            return Ok(());
        }
        if ability == Ability::Disabled {
            ability = Ability::Fire;
            party.travel.sorcerers_ring = ability;
        }
        let capacity = 1 + usize::from(matches!(ability, Ability::ElectricOrb(_)));
        let active = self
            .world
            .ring
            .casts
            .iter()
            .filter(|c| c.phase != Phase::Done);
        if active.count() >= capacity
            || ability == Ability::Bomb && self.world.ring_scenery != RingScenery::Bomb
            || ability == Ability::Sunlight && !sunlight_ready(&self.world)
        {
            return Ok(());
        }
        let cast = Cast::start(self, ability)?;
        self.world.ring.casts.push(cast);
        Ok(())
    }
    pub(crate) fn step_effects(&mut self) -> Result<()> {
        let mut ring = std::mem::take(&mut self.world.ring);
        let result = ring.step(self);
        if result.is_err() {
            ring.cancel(&mut self.world);
        }
        self.world.ring = ring;
        result
    }
}

impl Controller {
    pub(crate) fn bomb(&self) -> Option<i32> {
        self.casts
            .iter()
            .filter(|c| c.operation.is_pending())
            .find_map(Cast::bomb)
    }
    pub(crate) fn blocks_control(&self) -> bool {
        self.casts.iter().any(|cast| match cast.ability {
            Ability::Bubble(_) => matches!(cast.phase, Phase::Windup | Phase::BubbleRising),
            _ => cast.pose.is_some() || matches!(cast.phase, Phase::Windup),
        })
    }
    pub(crate) fn blocks_menu(&self) -> bool {
        self.casts.iter().any(|c| {
            c.phase != Phase::Done && matches!(c.ability, Ability::Sunlight | Ability::Bubble(_))
        })
    }
    pub(crate) fn pose_tint(&self, actor: i32, tick: u32) -> Option<[u8; 3]> {
        self.casts
            .iter()
            .find(|c| c.shot.source == actor && c.pose.as_ref().is_some_and(|p| p.flash))
            .map(|_| {
                if (tick / 4).is_multiple_of(2) {
                    [66, 66, 255]
                } else {
                    [191; 3]
                }
            })
    }
    fn step(&mut self, events: &mut EventRuntime) -> Result<()> {
        // Recovery can outlive the cast's scene actor.
        for cast in self.casts.iter_mut().filter(|c| c.phase == Phase::Done) {
            cast.update(events)?;
        }
        // Casts and scripted emitters share the scene's stable update order.
        for id in events.world.actor_order.clone() {
            if let Some(cast) = self
                .casts
                .iter_mut()
                .find(|c| c.actor == id && c.phase != Phase::Done)
            {
                cast.update(events)?;
            } else {
                events
                    .world
                    .step_emitter(id, &events.resources)
                    .map_err(anyhow::Error::msg)?;
            }
        }
        self.casts.retain(|cast| cast.operation.is_pending());
        events.world.reap_authored_resources();
        Ok(())
    }
    pub(crate) fn cancel(&mut self, world: &mut GameWorld) {
        for cast in &mut self.casts {
            cast.cancel(world);
        }
        self.casts.clear();
    }
}

impl Cast {
    fn bomb(&self) -> Option<i32> {
        match self.phase {
            Phase::BombFuse(id) | Phase::BombBlast(id) => Some(id),
            _ => None,
        }
    }
    fn start(events: &mut EventRuntime, ability: Ability) -> Result<Self> {
        let world = &mut events.world;
        let actor = world
            .actors
            .get(&world.controlled_actor)
            .context("ring actor is missing")?;
        let source = world.controlled_actor;
        let mut cast = Self {
            ability,
            actor: world
                .unaddressable_actor_key()
                .map_err(anyhow::Error::msg)?,
            source_instance: actor.instance,
            phase: Phase::Windup,
            age: 0,
            recovery: ability.recovery(),
            pose: None,
            shot: Shot {
                source,
                position: actor.position,
                velocity: [0.; 3],
                radius: CONTACT_RADIUS,
            },
            models: Vec::new(),
            operation: world.operations.begin().map_err(anyhow::Error::msg)?,
            callbacks: Vec::new(),
        };
        if ability == Ability::Mana {
            const TP_COST: u16 = 10;
            let owner = actor
                .character
                .as_ref()
                .context("Mana ring actor has no playable owner")?;
            let party = world.party.as_mut().context("Mana ring requires a party")?;
            let index = party.member_index(owner).map_err(anyhow::Error::msg)?;
            let member = &mut party.members[index];
            let Some(tp) = member.tp.checked_sub(TP_COST) else {
                cast.callback(events, Hit::Pulse, true)?;
                cast.finish(&mut events.world);
                return Ok(cast);
            };
            member.tp = tp;
        }
        if ability == Ability::Shrink {
            // The transformation pose starts next update, after actors move.
            world.actors.get_mut(&source).unwrap().interrupt_motion();
        } else {
            cast.play_pose(&mut events.world, &events.resources, true)?;
        }
        events.world.service_sound(ServiceCue::RingPrepare, 127);
        let mut actor = Actor::empty(cast.shot.position);
        actor.operation = Some(cast.operation.clone());
        actor.visible = false;
        actor.grounded = false;
        actor.collidable = false;
        actor.contact = crate::ActorContact::None;
        actor.casts_shadow = false;
        events.world.insert_actor(cast.actor, actor);
        Ok(cast)
    }
    fn transition(&mut self, phase: Phase) {
        self.phase = phase;
        self.age = 0;
    }
    fn callback(&mut self, events: &mut EventRuntime, hit: Hit, secondary: bool) -> Result<()> {
        self.callbacks
            .extend(events.queue_ring_callback(hit, secondary)?);
        Ok(())
    }

    fn pause(&self) -> Pause {
        match self.phase {
            Phase::Earthquake if self.age >= QUAKE_END - QUAKE_FADE_TICKS => Pause::Continue,
            Phase::BubbleFloating
            | Phase::BubbleFalling
            | Phase::BombBlast(_)
            | Phase::Radar(..)
            | Phase::SunlightFade(_) => Pause::Continue,
            Phase::Flight(p) if p.hold.is_some() => Pause::Animate,
            Phase::OrbHeld(_) | Phase::SunlightBeam(_) | Phase::BubbleRising => Pause::Animate,
            _ => Pause::Freeze,
        }
    }

    fn update(&mut self, events: &mut EventRuntime) -> Result<()> {
        let exists = events
            .world
            .actors
            .get(&self.shot.source)
            .is_some_and(|a| a.instance == self.source_instance);
        if exists {
            if events.world.mapped_input_disabled
                && let Phase::Radar(handle, None) = self.phase
            {
                if self.age < RADAR_CALLBACK_TICK {
                    self.callbacks.extend(events.queue_radar_end_callback()?);
                }
                self.phase = Phase::Radar(handle, Some(self.age));
            }
            let pause = self.pause();
            let advancing = !events.world.mapped_input_disabled || pause == Pause::Continue;
            if advancing {
                if self.ability != Ability::Sunlight {
                    self.recovery = self.recovery.saturating_sub(1);
                }
                if self.recovery == 0 {
                    self.restore_pose(&mut events.world);
                }
                self.advance(events)?;
            }
            if advancing || pause == Pause::Animate {
                self.present(events, advancing)?;
            }
        } else if self.callbacks.iter().any(Operation::is_pending) {
            // A hit callback owns its remaining work after replacing its caster.
            self.finish(&mut events.world);
            self.pose = None;
        } else {
            self.cancel(&mut events.world);
        }
        if self.operation.is_pending()
            && self.phase == Phase::Done
            && self.pose.is_none()
            && !self.callbacks.iter().any(Operation::is_pending)
            && !self.has_particles(&events.world)
        {
            self.operation.complete(None).map_err(anyhow::Error::msg)?;
        }
        Ok(())
    }
    fn advance(&mut self, events: &mut EventRuntime) -> Result<()> {
        if self.phase == Phase::Done {
            return Ok(());
        }
        self.age += 1;
        match self.phase {
            Phase::Windup if self.ability == Ability::Shrink => {
                if self.age == 1 {
                    self.play_pose(&mut events.world, &events.resources, true)?;
                } else if self.age == SHRINK_TRANSFORM_TICKS {
                    events.world.player_size = match events.world.player_size {
                        PlayerSize::Normal => {
                            events.world.service_sound(ServiceCue::RingShrink, 127);
                            PlayerSize::Small
                        }
                        PlayerSize::Small => PlayerSize::Normal,
                    };
                    self.callback(events, Hit::Pulse, false)?;
                    self.finish(&mut events.world);
                }
            }
            Phase::Windup => {
                let windup = match self.ability {
                    Ability::Radar => 20,
                    Ability::Bomb => BOMB_PLACEMENT_TICKS,
                    _ => WINDUP_TICKS,
                };
                if self.age >= windup {
                    self.launch(events)?;
                }
            }
            Phase::Flight(profile) | Phase::OrbHeld(profile) => {
                self.step_projectile(events, profile)?
            }
            Phase::BombFuse(bomb) if self.age >= BOMB_FUSE_TICKS => {
                events.world.actors.get_mut(&bomb).unwrap().visible = false;
                for id in self.enemies(&events.world, BOMB_RADIUS) {
                    events.world.remove_actor(id);
                }
                if self
                    .shot
                    .touches_actor(&events.world.actors[&self.shot.source], BOMB_STAGGER_RADIUS)
                {
                    self.play_pose(&mut events.world, &events.resources, false)?;
                    self.recovery = BOMB_STAGGER_TICKS;
                }
                events.world.service_sound(ServiceCue::RingBombBlast, 127);
                rumble(&mut events.world, 8)?;
                self.transition(Phase::BombBlast(bomb));
                self.callback(events, Hit::Pulse, false)?;
            }
            Phase::BombBlast(_) => {
                let remaining = BOMB_BLAST_TICKS + 1 - self.age;
                shake(&mut events.world, (remaining / 4) as f32);
                if self.age <= 21 {
                    self.emit(&mut events.world, |fx| fx.bomb(self.age == 1))?;
                } else if self.age == BOMB_BLAST_TICKS {
                    self.finish(&mut events.world);
                }
            }
            Phase::Radar(handle, interrupted) => {
                if interrupted.is_none() && self.age == RADAR_CALLBACK_TICK {
                    self.callbacks.extend(events.queue_radar_end_callback()?);
                }
                // Event control shortens the remaining lifetime, preserving the
                // current strength and fade rate even during the initial ramp.
                let elapsed = interrupted.map_or(0, |tick| self.age - tick);
                if self.age == RADAR_TICKS || elapsed == RADAR_INTERRUPTION_TICKS {
                    self.finish(&mut events.world);
                } else if interrupted.is_some() || self.age != RADAR_TICKS - FADE_TICKS {
                    // Frame zero of the ordinary fade keeps the submitted scan.
                    // Early interruption carries the start past the fog end,
                    // producing the original green pulse until cleanup.
                    let amount = radar_amount(interrupted.unwrap_or(self.age))
                        - fraction(elapsed, FADE_TICKS + 1);
                    events.world.fog_effects.insert(
                        handle,
                        FogEffect {
                            fog: radar_fog(amount),
                            operation: self.operation.clone(),
                        },
                    );
                }
            }
            Phase::SunlightBeam(_) if !sunlight_ready(&events.world) => {
                self.transition(Phase::SunlightFade(self.age));
            }
            Phase::SunlightFade(_) if self.age >= FADE_TICKS => {
                self.finish(&mut events.world);
                self.restore_pose(&mut events.world);
            }
            Phase::BubbleRising if self.age >= BUBBLE_RISE_TICKS => {
                self.transition(Phase::BubbleFloating);
                self.callback(events, Hit::Pulse, false)?;
            }
            Phase::BubbleFloating
                if events.world.party.as_ref().unwrap().travel.sorcerers_ring
                    != Ability::Bubble(BubblePhase::Float) =>
            {
                self.transition(Phase::BubbleFalling);
            }
            Phase::BubbleFalling if self.age >= BUBBLE_RISE_TICKS => self.finish(&mut events.world),
            Phase::Call if self.age == 1 => {
                let color = match self.ability {
                    Ability::AnimalCall(CallColor::Pink) => Some([248, 96, 184]),
                    Ability::AnimalCall(CallColor::White) => Some([255; 3]),
                    Ability::AnimalCall(CallColor::Blue) => Some([32, 32, 255]),
                    _ => None,
                };
                self.emit(&mut events.world, |fx| fx.pulse(color))?;
            }
            Phase::Call if self.age >= 30 => {
                self.finish(&mut events.world);
                self.callback(events, Hit::Pulse, false)?;
            }
            Phase::Earthquake => {
                if self.age >= EARTHQUAKE_COLUMN_TICKS {
                    shake(&mut events.world, ((QUAKE_END - self.age) / 10) as f32);
                }
                if self.age <= EARTHQUAKE_COLUMN_TICKS {
                    self.emit(&mut events.world, |fx| {
                        fx.ground_ring((EARTHQUAKE_COLUMN_TICKS + 1 - self.age) as f32 * 6.);
                        if self.age == EARTHQUAKE_COLUMN_TICKS {
                            fx.ground_ripple();
                        }
                    })?;
                } else if self.age == EARTHQUAKE_COLUMN_TICKS + 1 {
                    rumble(&mut events.world, 50)?;
                } else if self.age == QUAKE_END - QUAKE_FADE_TICKS {
                    self.callback(events, Hit::Pulse, false)?;
                } else if self.age == QUAKE_END {
                    self.finish(&mut events.world);
                }
            }
            _ => {}
        }
        Ok(())
    }
    fn emit(&self, world: &mut GameWorld, recipe: impl FnOnce(&mut Visuals<'_>)) -> Result<()> {
        Visuals::emit(&self.shot, &self.operation, world, recipe).map_err(anyhow::Error::msg)
    }

    fn step_projectile(&mut self, events: &mut EventRuntime, profile: Projectile) -> Result<()> {
        let world = &mut events.world;
        if profile.hold.is_none() {
            world.event_flags.remove(&RING_LAUNCH_FLAG);
            self.emit(world, |fx| fx.shot(self.ability, self.age as i32, false))?;
        }
        if self.ability == Ability::Wind {
            let mut acceleration = self.shot.velocity.map(|v| v * 0.02);
            acceleration[2] -= 0.1;
            let impulse = ChainImpulse {
                acceleration,
                operation: self.operation.clone(),
            };
            let actor = world.actors.get_mut(&self.shot.source).unwrap();
            actor.chain_impulses.insert(world.tick + 1, impulse);
        }
        if let Some((reaction, ticks)) = profile.stun {
            for id in self.enemies(world, self.shot.radius) {
                let actor = world.actors.get_mut(&id).unwrap();
                let enemy = actor.enemy.as_mut().unwrap();
                enemy.pause_ticks = ticks;
                enemy.reaction = reaction;
                actor.interrupt_motion();
            }
        }
        if let Some(hold) = profile.hold {
            if matches!(self.phase, Phase::OrbHeld(_)) {
                let caster = &world.actors[&self.shot.source];
                if self.age > hold || self.shot.touches_actor(caster, CONTACT_RADIUS) {
                    self.finish(world);
                }
                return Ok(());
            }
            if self.age < profile.lifetime {
                self.emit(world, |fx| fx.electric(true, self.age - 1))?;
            }
        }
        let contact = contact(events, &mut self.shot)?;
        // Orbs travel the last step before coming to rest. Other shots
        // burst at the start of their final step.
        if contact.is_none() {
            if self.age < profile.lifetime || profile.hold.is_some() {
                self.shot.advance();
            }
            if self.age < profile.lifetime {
                return Ok(());
            }
        }
        if profile.hold.is_some() {
            self.transition(Phase::OrbHeld(profile));
            self.shot.velocity = [0.; 3];
        } else {
            self.emit(&mut events.world, |fx| {
                fx.shot(self.ability, self.age as i32, true)
            })?;
            if self.ability == Ability::Water {
                events.world.service_sound(ServiceCue::RingSplash, 127);
            }
            self.finish(&mut events.world);
        }
        if let Some(Some(actor)) = contact {
            self.callback(events, Hit::Actor(actor as i16), false)?;
        }
        Ok(())
    }

    fn launch(&mut self, events: &mut EventRuntime) -> Result<()> {
        let world = &mut events.world;
        let actor = &world.actors[&self.shot.source];
        let profile = self.ability.projectile();
        let speed = profile.map_or(0., |p| p.speed);
        let height = match self.ability {
            Ability::Bomb | Ability::Earthquake | Ability::Radar => 0.,
            _ => muzzle_height(world, &events.resources, self.shot.source, [0.; 3])?,
        };
        let (sin, cos) = actor.heading.to_radians().sin_cos();
        self.shot.position = actor.position;
        self.shot.position[2] += height;
        self.shot.velocity = [sin * speed, -cos * speed, 0.];
        self.age = 0;
        if let Some(profile) = profile {
            if profile.hold.is_some() {
                self.shot.radius = ORB_RADIUS;
            }
            self.phase = Phase::Flight(profile);
            world.service_sound(profile.sound, profile.volume);
            if self.ability == Ability::Fire {
                world.event_flags.insert(RING_LAUNCH_FLAG);
            }
            return Ok(());
        }
        match self.ability {
            Ability::Bomb => {
                let resource = ring_model(&events.resources, RING_BOMB_RESOURCE)?;
                let model = events
                    .resources
                    .model(resource)
                    .context("bomb model is not prepared")?;
                let mut bomb = Actor::new(resource, self.shot.position);
                bomb.operation = Some(self.operation.clone());
                bomb.collidable = false;
                bomb.contact = crate::ActorContact::None;
                bomb.animation = model.local_animation(resource, &[slot::IDLE], world.tick);
                let id = world
                    .unaddressable_actor_key()
                    .map_err(anyhow::Error::msg)?;
                world.insert_actor(id, bomb);
                self.phase = Phase::BombFuse(id);
                world.service_sound(ServiceCue::RingBombPlace, 127);
            }
            Ability::Sunlight => self.phase = Phase::SunlightBeam(SunlightExposure::default()),
            Ability::Bubble(_) => {
                self.phase = Phase::BubbleRising;
                world.service_sound(ServiceCue::RingBubble, 127);
            }
            Ability::Earthquake => {
                self.phase = Phase::Earthquake;
                world.service_sound(ServiceCue::RingEarthquake, 127);
            }
            Ability::Sound | Ability::AnimalCall(_) => {
                self.phase = Phase::Call;
                if self.ability == Ability::Sound {
                    world.service_sound(ServiceCue::RingSound, 127);
                }
            }
            Ability::Radar => {
                world.service_sound(ServiceCue::RingRadar, 64);
                let handle = world.allocate_effect().map_err(anyhow::Error::msg)?;
                self.phase = Phase::Radar(handle, None);
                self.callback(events, Hit::Pulse, false)?;
            }
            _ => {}
        }
        Ok(())
    }
    fn enemies(&self, world: &GameWorld, radius: f32) -> Vec<i32> {
        self.shot
            .targets(world, radius)
            .filter_map(|(id, _)| world.actors[&id].enemy.as_ref().map(|_| id))
            .collect()
    }
    fn follow(&mut self, world: &GameWorld, height: f32) {
        let mut position = world.actors[&self.shot.source].position;
        position[2] += height;
        self.shot.position = position;
    }
    fn present(&mut self, events: &mut EventRuntime, advancing: bool) -> Result<()> {
        let world = &mut events.world;
        let resources = &events.resources;
        match self.phase {
            Phase::OrbHeld(_) => self.emit(world, |fx| fx.electric(false, self.age))?,
            Phase::SunlightBeam(_) | Phase::SunlightFade(_) => {
                let offset = if matches!(self.phase, Phase::SunlightBeam(_)) && self.age == 0 {
                    [0.; 3]
                } else {
                    SUNLIGHT_MUZZLE_OFFSET
                };
                self.follow(
                    world,
                    muzzle_height(world, resources, self.shot.source, offset)?,
                );
                if advancing
                    && self.age != 0
                    && let Phase::SunlightBeam(mut exposure) = self.phase
                {
                    if let Some((id, contacts)) = target_ahead(world, &self.shot, 200., 100.) {
                        let group = id.div_euclid(SUNLIGHT_TARGET_GROUP_SIZE);
                        if exposure.group != Some(group) {
                            exposure.group = Some(group);
                            exposure.charge = 0;
                        }
                        exposure.charge = exposure.charge.saturating_add(contacts);
                        let hit = Hit::Actor(id as i16);
                        if !exposure.hit {
                            self.callback(events, hit, false)?;
                            exposure.hit = true;
                        }
                        if exposure.charge >= SUNLIGHT_EXPOSURE && !exposure.cleared {
                            self.callback(events, hit, true)?;
                            exposure.cleared = true;
                        }
                    }
                    self.phase = Phase::SunlightBeam(exposure);
                }
                let world = &mut events.world;
                let resources = &events.resources;
                let (radius, reach, opacity, rotation_tick) =
                    if let Phase::SunlightFade(beam_ticks) = self.phase {
                        let remaining = FADE_TICKS.saturating_sub(self.age + 1);
                        (
                            (2. * remaining as f32 / FADE_TICKS as f32).max(0.01),
                            2.,
                            180 * remaining / FADE_TICKS,
                            beam_ticks + self.age,
                        )
                    } else {
                        let growth = fraction(self.age, 10);
                        let opacity = if self.age == 0 {
                            0
                        } else {
                            (16 + 15 * self.age).min(180)
                        };
                        ((0.1 + 2. * growth).min(2.), 1. + growth, opacity, self.age)
                    };
                let position = self.shot.position;
                let heading = world.actors[&self.shot.source].heading;
                for (layer, width, length, twist, alpha, blue) in
                    [(0, 1., 1., -1., 180, 64), (1, 1.2, 1.1, 1., 108, 16)]
                {
                    let model = self.model(world, resources, layer)?;
                    model.position = position;
                    model.rotation = [-90., twist * rotation_tick as f32, heading];
                    model.scale = [width * radius, width * radius, length * reach];
                    model.rgba = [64, 64, blue, (alpha * opacity / 180) as u8];
                    model.blend = crate::effect::Blend::Additive;
                }
            }
            Phase::BubbleRising | Phase::BubbleFloating | Phase::BubbleFalling => {
                let angle = (world.effect_tick as f32 * BUBBLE_TURN_PER_TICK).to_radians();
                let previous_lift = world.actors[&self.shot.source]
                    .visual_lift
                    .as_ref()
                    .map_or(0., |lift| lift.height);
                let lift = match self.phase {
                    Phase::BubbleRising => {
                        BUBBLE_FLOAT_HEIGHT * fraction(self.age, BUBBLE_RISE_TICKS)
                    }
                    Phase::BubbleFloating if self.age == 0 => BUBBLE_FLOAT_HEIGHT,
                    Phase::BubbleFloating if self.age > 0 => previous_lift + angle.sin(),
                    Phase::BubbleFalling if self.age > 0 => {
                        let remaining = BUBBLE_RISE_TICKS.saturating_sub(self.age);
                        (previous_lift - (previous_lift + BUBBLE_LANDING_MARGIN) / remaining as f32)
                            .max(0.)
                    }
                    _ => previous_lift,
                };
                world.actors.get_mut(&self.shot.source).unwrap().visual_lift = Some(VisualLift {
                    height: lift,
                    operation: self.operation.clone(),
                });
                self.follow(world, BUBBLE_CENTER_HEIGHT + previous_lift);
                let position = self.shot.position;
                let model = self.model(world, resources, 0)?;
                model.position = position;
                model.scale = [1.1 + angle.sin() * 0.2, 1., 1.1 + angle.cos() * 0.2];
                let opacity = match self.phase {
                    Phase::BubbleRising => {
                        (self.age as f32 * BUBBLE_FADE_IN_STEP).min(BUBBLE_OPACITY)
                    }
                    Phase::BubbleFalling => {
                        (BUBBLE_OPACITY - self.age as f32 * BUBBLE_FADE_OUT_STEP).max(0.)
                    }
                    _ => BUBBLE_OPACITY,
                };
                model.rgba = [128, 192, 192, opacity as u8];
                model.orientation = crate::effect::SpriteOrientation::Camera;
            }
            _ => {}
        }
        Ok(())
    }
    fn play_pose(
        &mut self,
        world: &mut GameWorld,
        resources: &ResourceLibrary,
        cast: bool,
    ) -> Result<()> {
        let actor = world
            .actors
            .get_mut(&self.shot.source)
            .context("ring actor is missing")?;
        let model = resources
            .actor_model(actor)
            .context("ring actor model is missing")?;
        let mut animation = if cast {
            model
                .service_animation(ServiceMotion::CastRing, world.tick)
                .map_err(anyhow::Error::msg)?
        } else {
            let handle = actor.model_resource().context("ring actor has no model")?;
            model
                .local_animation(handle, &[slot::STAGGER, slot::IDLE], world.tick)
                .context("ring recovery animation is missing")?
        };
        let slot = animation.slot;
        animation.repeat = false;
        animation.blend_ticks = if cast { 4 } else { 0 };
        self.pose = Some(Pose {
            previous: actor.animation.take(),
            scripted: actor.scripted_animation,
            started: world.tick,
            slot,
            flash: !cast,
        });
        actor.animation = Some(animation);
        actor.scripted_animation = true;
        actor.interrupt_motion();
        Ok(())
    }
    fn restore_pose(&mut self, world: &mut GameWorld) {
        if let Some(pose) = self.pose.take()
            && let Some(actor) = world
                .actors
                .get_mut(&self.shot.source)
                .filter(|a| a.instance == self.source_instance)
            && actor
                .animation
                .as_ref()
                .is_some_and(|a| a.start_tick == pose.started && a.slot == pose.slot)
        {
            if !pose.scripted {
                actor.animation = pose.previous;
            }
            actor.scripted_animation = pose.scripted;
            if let Some(ai) = &mut actor.autonomy {
                ai.activity = crate::Activity::Idle;
                ai.initialized = false;
            }
        }
    }
    fn finish(&mut self, world: &mut GameWorld) {
        let phase = self.phase;
        self.transition(Phase::Done);
        world.remove_actor(self.actor);
        for handle in self.models.drain(..) {
            world.model_particles.remove(&handle);
        }
        match phase {
            Phase::Radar(handle, _) => {
                world.fog_effects.remove(&handle);
            }
            Phase::BombFuse(id) | Phase::BombBlast(id) => {
                world.remove_actor(id);
            }
            _ => {}
        }
        if let Some(actor) = world.actors.get_mut(&self.shot.source)
            && actor
                .visual_lift
                .as_ref()
                .is_some_and(|lift| lift.operation.id() == self.operation.id())
        {
            actor.visual_lift = None;
        }
    }
    fn has_particles(&self, world: &GameWorld) -> bool {
        let mine = |op: &Operation| op.id() == self.operation.id();
        world
            .billboards
            .values()
            .any(|p| p.operation.as_ref().is_some_and(mine))
            || world
                .refractions
                .values()
                .any(|p| p.operation.as_ref().is_some_and(mine))
    }
    fn model<'a>(
        &mut self,
        world: &'a mut GameWorld,
        resources: &ResourceLibrary,
        layer: usize,
    ) -> Result<&'a mut ModelParticle> {
        if self.models.len() <= layer {
            let resource = ring_model(resources, RING_BEAM_RESOURCE)?;
            let particle = ModelParticle::scoped(resource, self.operation.clone());
            let handle = world
                .emit_model_particle(particle, world.tick + 1)
                .map_err(anyhow::Error::msg)?;
            anyhow::ensure!(handle != 0, "ring model effect pool is full");
            self.models.push(handle);
        }
        world
            .model_particles
            .get_mut(&self.models[layer])
            .context("ring model is missing")
    }
    fn cancel(&mut self, world: &mut GameWorld) {
        self.operation.cancel();
        for callback in &self.callbacks {
            callback.cancel();
        }
        self.restore_pose(world);
        self.phase = Phase::Done;
        world.reap_authored_resources();
    }
}

fn ring_model(resources: &ResourceLibrary, id: u32) -> Result<u32> {
    resources
        .resolve(id as i32, ResourceKind::Model)
        .map_err(anyhow::Error::msg)
}

fn fraction(age: u32, duration: u32) -> f32 {
    (age as f32 / duration as f32).min(1.)
}
fn shake(world: &mut GameWorld, amount: f32) {
    world
        .field_camera
        .get_or_insert_default()
        .shake
        .configure(amount, 8, 8);
}
fn rumble(world: &mut GameWorld, duration: i32) -> Result<()> {
    world.rumble = Some(
        crate::rumble::Rumble::new(0, duration, true, world.tick).map_err(anyhow::Error::msg)?,
    );
    Ok(())
}

fn radar_amount(age: u32) -> f32 {
    let fade_start = RADAR_TICKS - FADE_TICKS;
    if age < fade_start {
        fraction(age, FADE_TICKS + 1)
    } else {
        1. - fraction(age.saturating_sub(fade_start + 1), FADE_TICKS + 1)
    }
}
fn radar_fog(amount: f32) -> crate::camera::Fog {
    const CLEAR_START: f32 = 9900.;
    const SCAN_START: f32 = -226.667;
    crate::camera::Fog {
        start: CLEAR_START + (SCAN_START - CLEAR_START) * amount,
        end: 10000.,
        color: [10, 255, 10],
    }
}
fn sunlight_ready(world: &GameWorld) -> bool {
    world.ring_scenery == RingScenery::Sunlight
        && world.party.as_ref().is_some_and(|p| {
            p.travel.sorcerers_ring == Ability::Sunlight && p.travel.ring_timer > 0
        })
        && world.input.held.contains(crate::input::Button::Ring)
}
fn contact(events: &mut EventRuntime, shot: &mut Shot) -> Result<Option<Option<i32>>> {
    let target = shot.nearest_target(&events.world, shot.radius);
    let impact = target
        .map(|(_, time)| time)
        .or_else(|| shot.barrier(&events.world));
    if let Some(time) = impact {
        shot.position = std::array::from_fn(|i| shot.position[i] + shot.velocity[i] * time);
        return Ok(Some(target.map(|(actor, _)| actor)));
    }
    let (position, radius) = (shot.position, shot.radius);
    for index in 0..events.world.triggers.len() {
        let trigger = &mut events.world.triggers[index];
        if !trigger.ring_barrier {
            continue;
        }
        if !trigger.touches(position, radius) {
            trigger.activations = 0;
            continue;
        }
        if events.contact_trigger(index)? {
            return Ok(Some(None));
        }
    }
    Ok(None)
}
fn target_ahead(world: &GameWorld, shot: &Shot, distance: f32, radius: f32) -> Option<(i32, u32)> {
    let actor = &world.actors[&shot.source];
    let (sin, cos) = actor.heading.to_radians().sin_cos();
    let position = [
        shot.position[0] + sin * distance,
        shot.position[1] - cos * distance,
        shot.position[2],
    ];
    let targets = world
        .actors
        .iter()
        .filter(|(_, a)| a.role == crate::ActorRole::Interaction && a.projectile_target())
        .filter(|(_, a)| a.projectile_contact(position, [0.; 3], radius).is_some());
    let distance = |actor: &Actor| crate::world::distance_squared(actor.position, position);
    let (&id, _) = targets
        .clone()
        .min_by(|(_, a), (_, b)| distance(a).total_cmp(&distance(b)))?;
    let group = id.div_euclid(SUNLIGHT_TARGET_GROUP_SIZE);
    let contacts = targets
        .filter(|(id, _)| id.div_euclid(SUNLIGHT_TARGET_GROUP_SIZE) == group)
        .count();
    Some((id, contacts as u32))
}
fn muzzle_height(
    world: &GameWorld,
    resources: &ResourceLibrary,
    id: i32,
    offset: [f32; 3],
) -> Result<f32> {
    const BONE: &str = "spine-03";
    let actor = &world.actors[&id];
    let model = resources
        .actor_model(actor)
        .context("ring actor model is missing")?;
    if !model.names.iter().any(|name| name == BONE) {
        return Ok(MUZZLE_HEIGHT);
    }
    let animation = actor
        .animation
        .as_ref()
        .context("ring animation is missing")?;
    let pose = resources
        .attachment_pose(actor)
        .context("ring attachment pose is missing")?;
    let sample = animation.sample(
        world.tick,
        model.attachment_pose_delay,
        animation.duration_ticks as f32,
    );
    Ok(pose.sample_offset(BONE, sample, offset)?[2] * actor.scale_percent[2] as f32 / 100.)
}
