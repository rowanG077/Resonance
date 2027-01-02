//! Independent cosmetic timelines; emitted particles may outlive their emitter.
use crate::action::{finite, nonnegative};
use crate::prelude::*;
use crate::{BattleClock, UnisonPhase};
use crate::{BattleFrame, EffectAppearance, Element, ParticleId, Random, ResourceId};
pub use resonance_content::battle_effect::EffectTint;
use resonance_content::diagnostics::Diagnostics;
use std::collections::VecDeque;
const HOLY_SONG_INTERVAL: u16 = 180;
const HOLY_SONG_PHASE: u16 = 120;
const ACTOR_EFFECT_CYCLE: u16 = 360;
const OVERLIMIT_AURA_INTERVAL: u16 = 4;

mod prepared;
#[cfg(feature = "test-support")]
mod recorded;
mod scheduler;
pub use prepared::EffectLibrary;
#[cfg(feature = "test-support")]
pub use recorded::FixtureEffectBirth;
mod stun;
use resonance_content::battle_effect::{ScheduledEvent, SourceBank};

/// Resolved joint and actor-local offset used by stun and poison effects.
#[derive(Debug, Clone, Copy)]
pub struct HeadAnchor {
    pub bone: u8,
    pub offset: [f32; 3],
}

#[derive(Debug, Clone)]
pub struct EffectBank {
    pub(crate) resource: ResourceId,
    pub(crate) models: BTreeMap<u8, crate::PreparedEffectModel>,
    members: BTreeMap<u16, Arc<EffectDefinition>>,
    weapon_models: BTreeMap<(ActorId, u8), WeaponModel>,
    /// Cues bound for this encounter. Absent ids are muted.
    sounds: BTreeMap<u16, crate::Sound>,
}

state_record! {
    /// Shared by every encounter using this program. Sound resolution stays
    /// bank-local and ordered. Draw and spawn slots include invisible equipment.
    #[derive(Debug)]
    pub struct EffectDefinition {
        fn new(source: &Arc<SourceBank>, member: u16) -> Self {}

        source: Arc<SourceBank> = source.clone(),
        member: u16 = member,
        particles: BTreeMap<u8, crate::ParticleDefinition>,
        checked_models: BTreeMap<u8, Arc<crate::EffectModelDefinition>>,
        sounds: Vec<u16>,
        spawns: usize,
        draws: usize,
    }
}

impl EffectDefinition {
    fn read(source: &Arc<SourceBank>, member: u16) -> Result<Self> {
        let mut program = Self::new(source, member);
        for event in source.program(usize::from(member))? {
            program.index(event);
        }
        Ok(program)
    }

    fn index(&mut self, event: &ScheduledEvent) {
        use resonance_content::battle_effect::EffectOperation::*;
        match &event.operation {
            Sound { id, .. } if *id != 0 => self.sounds.push(*id),
            Spawn {
                particle, birth, ..
            } => {
                self.spawns += 1;
                // Validation reports overflow in authored order.
                self.draws = self.draws.saturating_add(birth.random_draws as usize);
                self.particles
                    .entry(*particle)
                    .or_insert_with(|| crate::ParticleDefinition::bind(&self.source, *particle));
            }
            _ => {}
        }
    }

    pub fn events(&self) -> &[ScheduledEvent] {
        &self.source.programs[usize::from(self.member)]
    }

    pub fn particles(&self) -> &BTreeMap<u8, crate::ParticleDefinition> {
        &self.particles
    }
}

#[derive(Debug, Clone)]
struct WeaponModel {
    weapon_slot: crate::WeaponSlot,
    variants: Arc<BTreeMap<ResourceId, crate::PreparedEffectModel>>,
}

impl EffectBank {
    /// Each candidate says whether its timeline was already validated against
    /// these models with every cue bound, which covers any muted subset.
    /// Cues resolve once per bank, in first-use order.
    pub(crate) fn select(
        resource: ResourceId,
        models: BTreeMap<u8, crate::PreparedEffectModel>,
        candidates: impl IntoIterator<Item = (u16, Arc<EffectDefinition>, bool)>,
        sound: &mut impl FnMut(u16) -> Result<Option<crate::Sound>>,
        diagnostics: &Diagnostics,
    ) -> Result<Self> {
        use std::collections::btree_map::Entry;
        let mut admitted = BTreeMap::new();
        let mut sounds = BTreeMap::new();
        for (member, program, validated) in candidates {
            let definition = (|| {
                for &id in &program.sounds {
                    if let Entry::Vacant(slot) = sounds.entry(id) {
                        slot.insert(sound(id)?);
                    }
                }
                if !validated {
                    program.validate(&mut |slot| models.get(&slot), &|id| {
                        matches!(sounds.get(&id), Some(Some(_)))
                    })?;
                }
                Ok(program)
            })();
            if let Some(definition) =
                diagnostics.attempt(&format!("battle effect {resource}:{member}"), definition)?
            {
                admitted.insert(member, definition);
            }
        }
        loop {
            let missing: Vec<_> = admitted
                .iter()
                .filter_map(|(&member, program)| {
                    program
                        .particles
                        .values()
                        .flat_map(|particle| particle.template().children())
                        .find(|child| !admitted.contains_key(child))
                        .map(|child| (member, child))
                })
                .collect();
            if missing.is_empty() {
                break;
            }
            for (member, child) in missing {
                diagnostics.report(
                    "battle child effect",
                    anyhow::anyhow!(
                        "effect {resource}:{member} requires unprepared child effect {child}"
                    ),
                )?;
                admitted.remove(&member);
            }
        }
        Ok(Self {
            resource,
            models,
            members: admitted,
            weapon_models: BTreeMap::new(),
            sounds: sounds
                .into_iter()
                .filter_map(|(id, sound)| Some((id, sound?)))
                .collect(),
        })
    }

    pub fn resource(&self) -> ResourceId {
        self.resource
    }

    /// Select a thrown weapon from the same equipped models used by its owner.
    pub fn bind_weapon_models(
        &mut self,
        model_slot: u8,
        owner: ActorId,
        weapon_slot: crate::WeaponSlot,
        variants: Arc<BTreeMap<ResourceId, crate::PreparedEffectModel>>,
    ) {
        self.weapon_models.insert(
            (owner, model_slot),
            WeaponModel {
                weapon_slot,
                variants,
            },
        );
    }

    pub fn sound(&self, id: u16) -> Option<crate::Sound> {
        self.sounds.get(&id).copied()
    }

    pub fn member(&self, member: u16) -> Option<&Arc<crate::EffectDefinition>> {
        self.members.get(&member)
    }
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub enum EffectFollow {
    Actor(ActorId),
    Center(ActorId),
    Bone {
        actor: ActorId,
        bone: u8,
    },
    Weapon {
        actor: ActorId,
        resource: ResourceId,
        bone: Option<u8>,
    },
    Projectile(crate::ProjectileId),
    Spell(ActionId),
    SpellPath {
        action: ActionId,
        path: u16,
    },
}
#[derive(Debug, Clone, PartialEq)]
pub struct EffectRequest {
    pub owner: ActorId,
    pub target: ActorId,
    pub appearance: EffectAppearance,
    pub origin: [f32; 3],
    pub heading: f32,
    /// Omit for an emitter anchored at the supplied world position.
    pub follow: Option<EffectFollow>,
    pub scale: f32,
    pub tint: EffectTint,
    /// Originating spell or hit, independent of the actor carrying the artwork.
    pub element: Option<Element>,
}

impl ResourceId {
    pub fn effect(self, member: u16) -> EffectAppearance {
        EffectAppearance {
            resource: self,
            member,
        }
    }
}

impl EffectAppearance {
    /// An independent, world-space emission. Actor-owned emitters can supply
    /// a live follow binding without changing the birth transform.
    pub fn at(
        self,
        owner: ActorId,
        target: ActorId,
        origin: [f32; 3],
        heading: f32,
    ) -> EffectRequest {
        EffectRequest {
            owner,
            target,
            appearance: self,
            origin,
            heading,
            follow: None,
            scale: 1.,
            tint: Default::default(),
            element: None,
        }
    }

    pub fn centered(self, actor: ActorId, owner: &crate::Actor) -> EffectRequest {
        self.at(actor, actor, owner.effect_origin(), owner.heading)
            .tracked(EffectFollow::Center(actor), owner.effect_scale)
    }
}

impl EffectRequest {
    pub fn with_element(mut self, element: Option<Element>) -> Self {
        self.element = element;
        self
    }

    pub fn tracked(mut self, follow: EffectFollow, scale: f32) -> Self {
        self.follow = Some(follow);
        self.scale = scale;
        self
    }

    pub(crate) fn cue(self, deferred: bool) -> Cue {
        if deferred {
            Cue::DeferredEffect(self)
        } else {
            Cue::Effect(self)
        }
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum Emission {
    Normal,
    DuringPause,
    Passive,
    Ambient,
    AfterParticles,
}

state_record! {
    #[derive(Clone)]
    struct Active {
        fn new(program: &Arc<EffectDefinition>, spawn: &EffectRequest, action: Option<ActionId>) -> Self {}

        request: EffectRequest = spawn.clone(),
        definition: Arc<EffectDefinition> = program.clone(),
        action: Option<ActionId> = action,
        age: u32,
        next: usize,
        direction: Option<[f32; 3]>,
        emission: Emission = Emission::Normal,
        paused_by_spell: bool,
        samples: Vec<f32> = Vec::with_capacity(program.draws),
        spawned: Vec<Option<ParticleId>> = Vec::with_capacity(program.spawns),
    }
}
impl Active {
    fn retain_anchor(&mut self, frame: &BattleFrame) -> bool {
        if let Some(follow) = self.request.follow
            && follow.position(frame).is_none()
        {
            // Finite bursts keep their last anchor after a projectile ends.
            if !matches!(follow, EffectFollow::Projectile(_))
                || !self.definition.particles.values().all(|particle| {
                    !particle.template().follow_origin && particle.template().lifetime.is_some()
                })
            {
                return false;
            }
            self.request.follow = None;
        }
        self.action
            .is_none_or(|id| frame.actions.iter().any(|(action, _, _)| *action == id))
    }

    fn visit(&mut self, effects: &mut Effects, frame: &BattleFrame) -> Result<bool> {
        let follow = self.request.follow;
        let origin = follow
            .and_then(|f| f.position(frame))
            .unwrap_or(self.request.origin);
        self.direction = follow.and_then(|f| f.direction(frame));
        let Some(action) = self.action else {
            self.request.origin = origin;
            return self.step(effects, frame, None);
        };
        let paused = frame.clock == BattleClock::SpellTransition
            || frame.paused_actors.contains(self.request.owner)
            || frame.cues.contains(&Cue::PauseActionEffects(action));
        let result = if paused {
            Ok(true)
        } else {
            self.step(effects, frame, None)
        };
        // Action effects emit before movement and sample the next root afterward.
        self.request.origin = origin;
        self.request.heading = frame.actors[self.request.owner].heading;
        result
    }
}

state_record! {
    /// Cosmetic animation owned by the scene, independent of mutable gameplay state.
    #[derive(Clone)]
    pub struct Effects {
        pub fn new(
            banks: Vec<EffectBank>,
            poison: Option<EffectAppearance>,
            seed: u64,
            diagnostics: Diagnostics,
        ) -> Result<Self> {
            let mut prepared = BTreeMap::new();
            for bank in banks {
                prepared.insert(bank.resource, bank).is_none().require("duplicate battle effect bank")?;
            }
        }

        /// Immutable encounter resources are shared even when a prediction changes equipment.
        pub(crate) banks: Arc<BTreeMap<ResourceId, EffectBank>> = Arc::new(prepared),
        equipped: Vec<(ActorId, crate::WeaponSlot, ResourceId)>,
        poison: Option<EffectAppearance> = poison,
        holy_song: Option<EffectAppearance>,
        overlimit_aura: Option<OverLimitAura>,
        actor_effect_ticks: Vec<u16>,
        emitters: VecDeque<Active>,
        /// Events emitted during this scene visit, in emitter and particle order.
        cues: Vec<Cue>,
        hold_remaining: u16,
        pub(crate) particles: BTreeMap<ParticleId, crate::particle::Particle>,
        pub(crate) random: Random = Random::new(seed),
        pub(crate) diagnostics: Diagnostics = diagnostics,
        pub(crate) next_particle: i32 = 1,
        ambient: Option<Ambient>,
        passive: Vec<Passive>,
        stun_particle: Option<(ResourceId, Arc<crate::ParticleDefinition>)>,
        head_anchors: Vec<HeadAnchor>,
        stunned: BTreeMap<ActorId, ParticleId>,
        #[cfg(feature = "test-support")]
        started_programs: Vec<EffectRequest>,
        #[cfg(feature = "test-support")]
        recorded_births: recorded::Births,
    }
}

#[derive(Clone)]
pub struct PassiveEffect {
    pub actor: ActorId,
    pub appearance: EffectAppearance,
    pub interval: u16,
    /// Suspend the recurrence outside an unblended idle pose in combat.
    pub idle_only: bool,
    /// Primary carried-model resource; absent for an actor aura.
    pub weapon: Option<ResourceId>,
}

#[derive(Clone)]
struct Passive {
    effect: PassiveEffect,
    remaining: u16,
    visible: bool,
    was_idle: bool,
}

#[derive(Clone)]
struct OverLimitAura {
    appearance: EffectAppearance,
    anchors: Vec<Option<(u8, f32)>>,
}

#[derive(Clone, Copy)]
pub struct AmbientEffect {
    pub appearance: EffectAppearance,
    pub interval: u16,
    /// Arena translation before yaw, in battle coordinates.
    pub translation: [f32; 3],
    pub yaw_degrees: f32,
}

#[derive(Clone)]
struct Ambient {
    appearance: EffectAppearance,
    interval: u16,
    remaining: u16,
    origin: [f32; 3],
    heading: f32,
}

/// Only eligible visits consume the recurring emitter's countdown.
fn due(remaining: &mut u16, interval: u16) -> bool {
    if *remaining != 0 {
        *remaining -= 1;
        return false;
    }
    *remaining = interval - 1;
    true
}

impl EffectFollow {
    fn direction(self, frame: &BattleFrame) -> Option<[f32; 3]> {
        let Self::Projectile(id) = self else {
            return None;
        };
        let started = frame.cues.iter().find_map(|cue| match cue {
            Cue::ProjectileStarted {
                projectile,
                velocity,
                ..
            } if *projectile == id => Some(*velocity),
            _ => None,
        });
        started.or_else(|| {
            frame
                .projectiles
                .iter()
                .find(|p| p.id == id)
                .map(|p| p.velocity)
        })
    }

    pub(crate) fn particle_position(self, frame: &BattleFrame) -> Option<[f32; 3]> {
        self.sample(frame, true)
    }

    pub(crate) fn position(self, frame: &BattleFrame) -> Option<[f32; 3]> {
        self.sample(frame, false)
    }

    fn sample(self, frame: &BattleFrame, particle: bool) -> Option<[f32; 3]> {
        use resonance_content::animation::transform_point;
        match self {
            Self::Actor(id) => frame.actors.get(id.index()).map(|a| a.position),
            Self::Center(id) => frame.actors.get(id.index()).map(|a| a.effect_center),
            Self::Bone { actor, bone } => {
                let model = frame.models.iter().find(|model| model.actor == actor)?;
                let point = transform_point(*model.bones.get(usize::from(bone))?, [0.; 3]);
                if !particle {
                    return Some(transform_point(model.world, point));
                }
                // Followers use the prior placement, but the current pose and its floor correction.
                let mut origin = transform_point(model.particle_world, point);
                origin[1] += model.sole_lift;
                Some(origin)
            }
            Self::Weapon {
                actor,
                resource,
                bone,
            } => {
                let weapon = frame.weapons.iter().find(|weapon| {
                    weapon.owner == actor && weapon.resource == resource && weapon.visible
                })?;
                let point = if let Some(bone) = bone {
                    transform_point(*weapon.bones.get(usize::from(bone))?, [0.; 3])
                } else {
                    [0.; 3]
                };
                Some(transform_point(weapon.world, point))
            }
            Self::Projectile(id) => frame
                .projectiles
                .iter()
                .find(|p| p.id == id)
                .map(|p| p.position),
            Self::Spell(id) => frame
                .spell_origins
                .iter()
                .find_map(|&(action, point)| (action == id).then_some(point)),
            Self::SpellPath { action, path } => {
                frame
                    .spell_effect_positions
                    .iter()
                    .find_map(|&(owner, index, point)| {
                        (owner == action && index == path).then_some(point)
                    })
            }
        }
    }
}

impl Effects {
    /// Inspect the live particle attachment without exposing mutable particles.
    #[cfg(feature = "test-support")]
    pub fn particle_attachment(&self, id: ParticleId) -> Option<EffectFollow> {
        self.particles.get(&id).and_then(|particle| particle.follow)
    }

    #[cfg(feature = "test-support")]
    pub fn particle_age(&self, id: ParticleId) -> Option<u32> {
        self.particles.get(&id).map(|particle| particle.age)
    }

    #[cfg(feature = "test-support")]
    pub fn particle_model_slot(&self, id: ParticleId) -> Option<u8> {
        let particle = self.particles.get(&id)?;
        let resource = particle.model.as_ref()?.resource();
        let bank = self.banks.get(&particle.frame.resource)?;
        let mut slots = bank
            .models
            .keys()
            .copied()
            .chain(
                bank.weapon_models
                    .keys()
                    .filter_map(|&(actor, slot)| (actor == particle.frame.owner).then_some(slot)),
            )
            .filter(|&slot| {
                self.model(particle.frame.resource, particle.frame.owner, slot)
                    .is_some_and(|model| model.resource() == resource)
            });
        let slot = slots.next()?;
        slots.next().is_none().then_some(slot)
    }

    /// Actual accepted starts in the last update, including passive and child effects.
    #[cfg(feature = "test-support")]
    pub fn started_programs(&self) -> &[EffectRequest] {
        &self.started_programs
    }

    /// Includes particles waiting for their first update and delayed emissions.
    pub fn is_idle(&self) -> bool {
        self.emitters.is_empty() && self.particles.is_empty()
    }

    /// Live emitters, including waits before a later scheduled birth.
    #[cfg(feature = "test-support")]
    pub fn active_programs(&self) -> impl Iterator<Item = (ActorId, ResourceId, u16)> + '_ {
        self.emitters.iter().map(|active| {
            (
                active.request.owner,
                active.request.appearance.resource,
                active.request.appearance.member,
            )
        })
    }

    /// Allocated particles, including those awaiting their first visible update.
    #[cfg(feature = "test-support")]
    pub fn live_particles(&self) -> impl Iterator<Item = (ActorId, ResourceId, u16)> + '_ {
        self.particles.values().map(|particle| {
            (
                particle.frame.owner,
                particle.frame.resource,
                particle.frame.member,
            )
        })
    }

    fn program(&self, appearance: EffectAppearance) -> Option<&Arc<EffectDefinition>> {
        self.banks
            .get(&appearance.resource)?
            .member(appearance.member)
    }

    pub fn with_ambient(mut self, effect: Option<AmbientEffect>) -> Result<Self> {
        if let Some(effect) = effect {
            let appearance = effect.appearance;
            (effect.interval > 0).require("zero ambient effect interval")?;
            let origin = crate::geometry::rotate(effect.translation, effect.yaw_degrees);
            origin
                .into_iter()
                .all(f32::is_finite)
                .require("invalid ambient effect transform")?;
            self.program(appearance)
                .context("unprepared ambient effect")?;
            self.ambient = Some(Ambient {
                appearance,
                interval: effect.interval,
                remaining: 0,
                origin,
                heading: effect.yaw_degrees,
            });
        }
        Ok(self)
    }

    /// Restore the observed scenery phase without advancing actor effects.
    #[cfg(feature = "test-support")]
    pub fn restore_fixture_ambient_phase(
        &mut self,
        effect: AmbientEffect,
        elapsed_updates: u16,
        frame: &BattleFrame,
    ) -> Result<()> {
        (self.ambient.is_none()
            && effect.interval > 0
            && frame.clock == BattleClock::Running
            && frame.unison.is_none()
            && frame.cues.is_empty())
        .require("ambient fixture is not an isolated prelude")?;
        let bank = EffectBank::clone(
            self.banks
                .get(&effect.appearance.resource)
                .context("observed ambient bank is not prepared")?,
        );
        let mut restored = Self::new(
            vec![bank],
            None,
            self.random.state(),
            self.diagnostics.clone(),
        )?
        .with_ambient(Some(effect))?;
        restored.next_particle = self.next_particle;
        for _ in 0..elapsed_updates {
            restored
                .advance(frame, false)?
                .is_empty()
                .require("ambient prelude contains a non-particle outcome")?;
        }
        self.emitters.append(&mut restored.emitters);
        self.particles.append(&mut restored.particles);
        self.ambient = restored.ambient;
        self.next_particle = restored.next_particle;
        self.random = restored.random;
        Ok(())
    }

    pub fn with_holy_song(mut self, appearance: EffectAppearance) -> Result<Self> {
        self.program(appearance)
            .context("Holy Song artwork is not prepared")?;
        self.holy_song = Some(appearance);
        Ok(self)
    }

    pub fn with_overlimit_aura(
        mut self,
        appearance: EffectAppearance,
        anchors: Vec<Option<(u8, f32)>>,
    ) -> Result<Self> {
        self.program(appearance)
            .context("Over Limit aura is not prepared")?;
        self.overlimit_aura = Some(OverLimitAura {
            appearance,
            anchors,
        });
        Ok(self)
    }

    /// Next cosmetic update for each actor; held actors keep their previous clock.
    pub fn actor_effect_ticks(&self) -> &[u16] {
        &self.actor_effect_ticks
    }

    #[cfg(feature = "test-support")]
    pub fn restore_fixture_actor_clock(&mut self, actor: ActorId, tick: u16) -> Result<()> {
        (tick < ACTOR_EFFECT_CYCLE).require("observed actor effect clock exceeds its cycle")?;
        let current = self
            .actor_effect_ticks
            .get_mut(actor.index())
            .context("observed actor has no initialized effect clock")?;
        *current = tick;
        Ok(())
    }

    fn advance_conditions(&mut self, frame: &BattleFrame, opening: Option<usize>) -> Result<()> {
        self.actor_effect_ticks.resize(frame.actors.len(), 0);
        for (index, actor) in frame.actors.iter().enumerate() {
            let id = ActorId::from_index(index)?;
            if !actor.available()
                || actor.hp <= 0
                || frame.paused_actors.contains(id)
                || opening.is_some_and(|last| index > last)
            {
                continue;
            }
            let tick = self.actor_effect_ticks[index];
            self.actor_effect_ticks[index] = (tick + 1) % ACTOR_EFFECT_CYCLE;
            if opening == Some(index) || frame.recognized_result.is_some() {
                continue;
            }
            if (actor.overlimit.is_active()
                || frame.cues.contains(&Cue::OverLimitExpired { actor: id }))
                && tick.is_multiple_of(OVERLIMIT_AURA_INTERVAL)
                && let Some(aura) = &self.overlimit_aura
                && let Some(Some((bone, scale))) = aura.anchors.get(index)
            {
                let origin = (EffectFollow::Bone {
                    actor: id,
                    bone: *bone,
                })
                .position(frame)
                .context("Over Limit aura attachment is unavailable")?;
                self.start(
                    &EffectRequest {
                        scale: *scale,
                        ..aura.appearance.at(id, id, origin, actor.heading)
                    },
                    frame,
                    None,
                )?;
            }
            if tick % HOLY_SONG_INTERVAL == HOLY_SONG_PHASE
                && actor
                    .conditions
                    .effective()
                    .contains(crate::conditions::Condition::HolySong)
                && let Some(appearance) = self.holy_song
            {
                let request = appearance
                    .at(id, id, actor.effect_origin(), actor.heading)
                    .tracked(EffectFollow::Center(id), actor.effect_scale);
                self.start(&request, frame, None)?;
            }
        }
        Ok(())
    }

    pub fn with_passive(mut self, requests: Vec<PassiveEffect>) -> Result<Self> {
        for effect in requests {
            let PassiveEffect {
                appearance,
                interval,
                weapon,
                ..
            } = effect;
            let program = self
                .program(appearance)
                .filter(|_| interval > 0)
                .context("unprepared passive effect")?;
            if weapon.is_some() {
                program
                    .particles
                    .values()
                    .all(|particle| particle.template().owner_bone.is_none())
                    .require("carried effect requires detached or position-following particles")?;
            }
            self.passive.push(Passive {
                remaining: if weapon.is_some() { interval } else { 0 },
                effect,
                visible: true,
                was_idle: true,
            });
        }
        Ok(self)
    }

    /// Restore the ready clock; unobserved particles must expire before comparison.
    #[cfg(feature = "test-support")]
    pub fn restore_fixture_passive_phase(
        &mut self,
        actor: ActorId,
        weapon: Option<ResourceId>,
        recurrence: resonance_content::battle_profile::RecurringEffect,
        counter: u16,
        updates_before_comparison: u32,
        initial_idle: bool,
    ) -> Result<()> {
        let resonance_content::battle_profile::RecurringEffect { program, interval } = recurrence;
        let passive = self
            .passive
            .iter_mut()
            .find(|passive| {
                passive.effect.actor == actor
                    && passive.effect.weapon == weapon
                    && passive.effect.appearance.member == program
            })
            .context("observed passive emitter is not prepared")?;
        (interval == passive.effect.interval
            && counter <= interval
            && (!initial_idle || passive.effect.idle_only && counter == 0))
            .require("observed passive effect clock differs from its declaration")?;
        let appearance = passive.effect.appearance;
        let bank = &self.banks[&appearance.resource];
        let definition = &bank.members[&appearance.member];
        let final_birth = definition
            .events()
            .iter()
            .rfind(|event| !scheduler::muted(&event.operation, |id| bank.sound(id).is_some()))
            .map_or(0, |event| event.at);
        // Body emitters count elapsed updates since their previous emission.
        let elapsed_at_ready = if weapon.is_none() {
            u32::from(counter)
        } else {
            0
        };
        let retirement_updates = updates_before_comparison
            .checked_add(elapsed_at_ready)
            .context("passive retirement interval overflow")?;
        // Before combat, idle emitters have no earlier particles to retire.
        for particle in definition.particles.values() {
            let lifetime = particle
                .template()
                .lifetime
                .context("passive prelude has an unbounded particle")?;
            ((initial_idle || final_birth + lifetime <= retirement_updates)
                && particle.template().children().next().is_none())
            .require(
                "ready-to-comparison interval cannot retire all unobserved passive particles",
            )?;
        }
        passive.remaining = if weapon.is_some() {
            interval - counter
        } else {
            (interval - counter) % interval
        };
        Ok(())
    }

    fn advance_passive(&mut self, frame: &BattleFrame, opening: Option<usize>) -> Result<()> {
        let mut requests = Vec::new();
        for passive in &mut self.passive {
            let effect = &passive.effect;
            if opening.is_some_and(|owner| effect.actor.index() > owner) {
                continue;
            }
            let actor = frame
                .actors
                .get(effect.actor.index())
                .context("missing passive effect actor")?;
            // Actor emissions precede the model update that completes its fade.
            let was_visible = passive.visible;
            let model = frame
                .models
                .iter()
                .find(|model| model.actor == effect.actor);
            passive.visible = model.is_none_or(|model| model.visible);
            if actor.availability == crate::ActorAvailability::Absent
                || (actor.availability == crate::ActorAvailability::Dead && !was_visible)
            {
                continue;
            }
            if effect.idle_only {
                if !frame.combat_active {
                    continue;
                }
                let idle = actor.activity == crate::Activity::Idle;
                let entering_idle = idle && !passive.was_idle;
                passive.was_idle = idle;
                if entering_idle {
                    passive.remaining = 0;
                    continue;
                }
                if !idle || model.is_some_and(|model| model.blend_weight < 1.) {
                    continue;
                }
            }
            let follow = effect
                .weapon
                .map_or(EffectFollow::Actor(effect.actor), |resource| {
                    EffectFollow::Weapon {
                        actor: effect.actor,
                        resource,
                        bone: None,
                    }
                });
            let Some(origin) = follow.position(frame) else {
                continue;
            };
            if effect.weapon.is_some() && frame.paused_actors.contains(effect.actor) {
                continue;
            }
            if due(&mut passive.remaining, effect.interval) {
                let id = effect.actor;
                let request = effect.appearance.at(id, id, origin, actor.heading);
                requests.push(request.tracked(follow, actor.body.scale));
            }
        }
        // Validate every actor before starting the first emitter. Age zero runs
        // before the ordinary emitter visit, with only one particle integration.
        for request in requests {
            self.emit_now(&request, frame, Emission::Passive)?;
        }
        Ok(())
    }

    fn advance_ambient(&mut self, frame: &BattleFrame) -> Result<()> {
        let Some(mut ambient) = self.ambient.take() else {
            return Ok(());
        };
        if due(&mut ambient.remaining, ambient.interval) {
            let request =
                ambient
                    .appearance
                    .at(ActorId(0), ActorId(0), ambient.origin, ambient.heading);
            self.emit_now(&request, frame, Emission::Ambient)?;
        }
        self.ambient = Some(ambient);
        Ok(())
    }

    /// Sample the prepared head attachment from the currently posed model.
    pub fn head_position(&self, id: ActorId, frame: &BattleFrame) -> Result<Option<[f32; 3]>> {
        let actor = frame.actors.get(id.index()).context("unknown head actor")?;
        let anchor = self
            .head_anchors
            .get(id.index())
            .context("head attachment is not prepared")?;
        let Some(mut origin) = (EffectFollow::Bone {
            actor: id,
            bone: anchor.bone,
        })
        .position(frame) else {
            return Ok(None);
        };
        let local = anchor.offset.map(|value| value * actor.body.scale);
        for (coordinate, offset) in origin
            .iter_mut()
            .zip(crate::geometry::rotate(local, actor.heading))
        {
            *coordinate += offset;
        }
        Ok(Some(origin))
    }

    fn poison(&mut self, id: ActorId, frame: &BattleFrame) -> Result<()> {
        let Some(appearance) = self.poison else {
            return Ok(());
        };
        let actor = frame
            .actors
            .get(id.index())
            .context("unknown poison actor")?;
        let Some(origin) = self.head_position(id, frame)? else {
            return Ok(());
        };
        self.start(&appearance.at(id, id, origin, actor.heading), frame, None)
    }

    fn start(
        &mut self,
        spawn: &EffectRequest,
        frame: &BattleFrame,
        action: Option<ActionId>,
    ) -> Result<()> {
        if let Some(active) = self.prepare(spawn, frame, action)? {
            self.emitters.push_back(active);
        }
        Ok(())
    }

    fn prepare(
        &mut self,
        spawn: &EffectRequest,
        frame: &BattleFrame,
        action: Option<ActionId>,
    ) -> Result<Option<Active>> {
        (frame.actors.get(spawn.owner.index()).is_some()
            && frame.actors.get(spawn.target.index()).is_some())
        .require("unknown effect actor")?;
        (finite(spawn.origin) && spawn.heading.is_finite() && nonnegative(spawn.scale))
            .require("invalid effect placement")?;
        // A projectile can finish during the same update that requested its effect.
        let anchor = spawn.follow.and_then(|follow| follow.position(frame));
        if spawn.follow.is_some() && anchor.is_none() {
            return Ok(None);
        }
        let bank = self
            .banks
            .get(&spawn.appearance.resource)
            .context("unprepared battle effect bank")?;
        let program = bank
            .members
            .get(&spawn.appearance.member)
            .context("unprepared battle effect")?;
        let mut active = Active::new(program, spawn, action);
        active.direction = spawn.follow.and_then(|follow| follow.direction(frame));
        if action.is_some()
            && let Some(origin) = anchor
        {
            active.request.origin = origin;
            active.request.heading = frame.actors[spawn.owner].heading;
        }
        #[cfg(feature = "test-support")]
        self.started_programs.push(spawn.clone());
        Ok(Some(active))
    }

    pub(crate) fn emit_now(
        &mut self,
        spawn: &EffectRequest,
        frame: &BattleFrame,
        emission: Emission,
    ) -> Result<()> {
        // Child failures belong to the calling particle or deferred cue.
        let (missing, scope) = match emission {
            Emission::Passive => ("unprepared passive effect", Some("battle effect")),
            Emission::Ambient => ("unprepared ambient effect", Some("ambient battle effect")),
            _ => ("unprepared child effect", None),
        };
        let program = self.program(spawn.appearance).context(missing)?;
        let mut active = Active::new(program, spawn, None);
        #[cfg(feature = "test-support")]
        self.started_programs.push(spawn.clone());
        active.emission = emission;
        let result = active.step(self, frame, None);
        let pending = match scope {
            Some(scope) => self.diagnostics.attempt(scope, result)? == Some(true),
            None => result?,
        };
        if pending {
            self.emitters.push_back(active);
        }
        Ok(())
    }

    /// Retire one actor's scene artwork without touching common or unrelated effects.
    pub fn clear_bank(&mut self, actor: ActorId, resource: ResourceId) {
        self.emitters.retain(|effect| {
            effect.request.owner != actor || effect.request.appearance.resource != resource
        });
        self.particles.retain(|_, particle| {
            particle.frame.owner != actor || particle.frame.resource != resource
        });
    }

    /// Select thrown artwork at birth. Existing particles keep their own model
    /// when a later frame equips a different weapon or removes it altogether.
    pub(crate) fn model(
        &self,
        resource: ResourceId,
        owner: ActorId,
        slot: u8,
    ) -> Option<&crate::PreparedEffectModel> {
        let bank = self.banks.get(&resource)?;
        if let Some(binding) = bank.weapon_models.get(&(owner, slot)) {
            let (_, _, weapon) = self
                .equipped
                .iter()
                .find(|&&(id, position, _)| id == owner && position == binding.weapon_slot)?;
            return binding.variants.get(weapon);
        }
        bank.models.get(&slot)
    }

    fn apply_cues(&mut self, frame: &BattleFrame, after: bool) -> Result<()> {
        use Cue::*;
        let attached = |id| {
            move |p: &&mut crate::particle::Particle| p.follow == Some(EffectFollow::Projectile(id))
        };
        for cue in &frame.cues {
            match (after, cue) {
                (true, RetireActionEffects(action)) => self
                    .emitters
                    .retain(|effect| effect.action != Some(*action)),
                (false, ClearEffects | CombatRetired) => {
                    self.hold_remaining = 0;
                    self.stunned.clear();
                    if matches!(cue, ClearEffects) {
                        self.emitters.clear();
                        self.particles.clear();
                    } else {
                        self.passive.clear();
                        self.emitters
                            .retain(|active| active.emission == Emission::Ambient);
                        let ambient = self
                            .ambient
                            .as_ref()
                            .map(|effect| effect.appearance.resource);
                        self.particles
                            .retain(|_, p| Some(p.frame.resource) == ambient);
                    }
                }
                (false, ClearEffectBank { actor, resource }) => self.clear_bank(*actor, *resource),
                (false, HoldEffects(duration)) => {
                    self.hold_remaining = self.hold_remaining.max(*duration)
                }
                (false, PoisonPulse { actor, .. }) => {
                    let result = self.poison(*actor, frame);
                    self.diagnostics.attempt("battle poison feedback", result)?;
                }
                // Departure changes animation before movement and resumes orientation
                // afterward. Every other cue has exactly one delivery phase.
                (
                    _,
                    ProjectileDeparture {
                        projectile,
                        animation,
                        ..
                    },
                ) => {
                    for p in self.particles.values_mut().filter(attached(*projectile)) {
                        let Some(model) = &mut p.model else { continue };
                        if after {
                            p.follow_orientation = true;
                        } else {
                            self.diagnostics
                                .attempt("projectile animation", model.play(*animation))?;
                        }
                    }
                }
                (false, ProjectileStopped { projectile }) => {
                    for p in self.particles.values_mut().filter(attached(*projectile)) {
                        p.follow_orientation = false;
                    }
                }
                (
                    false,
                    ProjectileRebound {
                        projectile,
                        first,
                        pitch,
                        ..
                    },
                ) => {
                    for p in self.particles.values_mut().filter(attached(*projectile)) {
                        if p.model.is_none() {
                            continue;
                        }
                        p.follow_orientation &= !*first;
                        let state = &mut p.frame.state;
                        if let Some(pitch) = pitch {
                            state.angles[0] = *pitch;
                        }
                        let spin = &mut state.angular_velocity[0];
                        *spin = if *first { -6. } else { *spin * 0.5 };
                    }
                }
                (true, DeferredEffect(request) | AfterParticlesEffect(request)) => {
                    // Start after this update's particle visit. Some emitters
                    // retain that phase for every subsequent birth.
                    let phase = if matches!(cue, AfterParticlesEffect(_)) {
                        Emission::AfterParticles
                    } else {
                        Emission::Normal
                    };
                    let result = self.emit_now(request, frame, phase);
                    self.diagnostics.attempt("battle deferred effect", result)?;
                }
                (true, ActionEffect { request, action })
                    if accepts_action_effect(frame, *action) =>
                {
                    let result = self.start(request, frame, Some(*action));
                    self.diagnostics.attempt("battle action effect", result)?;
                }
                (
                    false,
                    Effect(spawn)
                    | InitializedEffect(spawn)
                    | InitializedActionEffect { request: spawn, .. }
                    | EffectDuringPause(spawn),
                ) => {
                    let action = match cue {
                        InitializedActionEffect { action, .. } => Some(*action),
                        _ => None,
                    };
                    if action.is_some_and(|id| !accepts_action_effect(frame, id)) {
                        continue;
                    }
                    let actor = spawn.owner.index();
                    let EffectAppearance { resource, member } = spawn.appearance;
                    let result = self.prepare(spawn, frame, action).with_context(|| {
                        format!("effect {resource}:{member} owned by actor {actor}")
                    });
                    let Some(Some(mut active)) =
                        self.diagnostics.attempt("battle effect request", result)?
                    else {
                        continue;
                    };
                    if matches!(cue, EffectDuringPause(_)) {
                        active.emission = Emission::DuringPause;
                    }
                    // Initialized cues visit age zero now, before the ordinary emitter pass.
                    if action.is_some() || matches!(cue, InitializedEffect(_)) {
                        let result = active.step(self, frame, Some(spawn));
                        if self.diagnostics.attempt("effect initialization", result)? != Some(true)
                        {
                            continue;
                        }
                    }
                    self.emitters.push_back(active);
                }
                _ => {}
            }
        }
        Ok(())
    }

    /// Consume one completed world update. Drawing only reads the resulting particles.
    /// Sounds and impacts join the scene's other presentation events.
    pub fn advance(&mut self, frame: &BattleFrame, paused: bool) -> Result<Vec<Cue>> {
        // A held particle keeps its world origin even if its owner's pose changes.
        // Advancing particles publish their active binding again in Particle::step.
        for particle in self.particles.values_mut() {
            particle.frame.origin_attachment = None;
        }
        #[cfg(feature = "test-support")]
        self.started_programs.clear();
        let mut openings = frame.cues.iter().filter_map(|cue| match cue {
            Cue::Casting {
                actor,
                phase: crate::CastPhase::SceneOpening,
                ..
            } => Some(actor.index()),
            _ => None,
        });
        let opening = openings.next();
        if opening.is_some() {
            // Existing effects wait with combat. The opening's new emitters
            // still run, and join combat when the transition finishes.
            for active in &mut self.emitters {
                active.paused_by_spell = true;
            }
        }
        self.equipped.clear();
        self.equipped.extend(
            frame
                .weapons
                .iter()
                .filter_map(|w| Some((w.owner, w.slot?, w.resource))),
        );
        self.cues.clear();
        self.apply_cues(frame, false)?;
        self.emitters
            .retain_mut(|active| active.retain_anchor(frame));
        self.particles
            .retain(|_, particle| particle.follow.is_none_or(|f| f.position(frame).is_some()));
        let phase = frame.unison.as_ref().map(|unison| unison.phase);
        let cinematic = matches!(
            phase,
            Some(UnisonPhase::Windup | UnisonPhase::CombinationPose)
        );
        let timed_hold = matches!(frame.clock, BattleClock::TimedHold | BattleClock::Rescue(_));
        let held = self.hold_remaining != 0;
        if !paused && phase != Some(UnisonPhase::Selecting) {
            self.hold_remaining = self.hold_remaining.saturating_sub(1);
        }
        let only_pause_effects = paused || cinematic || held;
        // Opening emitters keep running while ordinary particles wait for the scene.
        let transition = frame.clock == BattleClock::SpellTransition || opening.is_some();
        let only_pause_particles = only_pause_effects || transition;
        self.update_stun(frame, only_pause_particles, stun::StunPhase::Existing)?;
        if (!paused || timed_hold) && phase != Some(UnisonPhase::Selecting) {
            // Actor timers run before an action opens its scene. Conditions follow
            // cue order, whereas passive emitters run in actor order.
            if !only_pause_effects && frame.clock != BattleClock::SpellTransition {
                self.advance_conditions(frame, opening)?;
                self.advance_passive(frame, opening.map(|first| openings.fold(first, usize::min)))?;
            }
            for after_particles in [false, true] {
                if after_particles {
                    self.advance_particles_filtered(frame, only_pause_particles)?;
                }
                // Requeue each live emitter once in its original order.
                for remaining in (0..self.emitters.len()).rev() {
                    let mut active = self.emitters.pop_front().unwrap();
                    if (active.emission == Emission::AfterParticles) != after_particles
                        || (only_pause_effects && active.emission != Emission::DuringPause)
                        || (transition
                            && matches!(active.emission, Emission::Passive | Emission::Ambient))
                        || (frame.clock == BattleClock::SpellTransition && active.paused_by_spell)
                    {
                        self.emitters.push_back(active);
                        continue;
                    }
                    let result = active.visit(self, frame);
                    match self.diagnostics.attempt("battle effect", result) {
                        Ok(Some(true)) => self.emitters.push_back(active),
                        Ok(_) => {}
                        Err(error) => {
                            // Strict failure aborts this pass. Drop its unvisited prefix
                            // and keep only emitters already requeued by earlier visits.
                            drop(self.emitters.drain(..remaining));
                            return Err(error);
                        }
                    }
                }
            }
            // Scenery births follow the particle visit, so their first frame
            // retains the authored offset, color and size at age zero.
            if !only_pause_particles {
                self.advance_ambient(frame)?;
            }
        }
        self.update_stun(frame, only_pause_particles, stun::StunPhase::Contacts)?;
        self.apply_cues(frame, true)?;
        Ok(std::mem::take(&mut self.cues))
    }
}

fn accepts_action_effect(frame: &BattleFrame, action: ActionId) -> bool {
    frame.actions.iter().any(|(id, _, _)| *id == action)
        && !frame.cues.contains(&Cue::RetireActionEffects(action))
}

#[cfg(test)]
pub(crate) mod tests;
