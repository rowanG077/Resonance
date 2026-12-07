use crate::{Activity, Actor, ActorId, Battle, Control, HitRule, Recoil, RecoilKind, Side};
use crate::{
    Cue,
    GuardResult::{Blocked, Broken},
    ModelRequest, MotionBinding, Pose, ReactionMotions,
    state::ActorTask,
};
use anyhow::{Result, ensure};

pub use resonance_content::battle_projectile::RecoilDirection;

/// Hits received while below the current threshold still deal damage, but do
/// not interrupt the actor. Crossing the threshold exposes the *next* contact.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Armor {
    pub base: u8,
    pub threshold: u8,
    pub received: u8,
}

impl Armor {
    pub(crate) fn reset(&mut self) {
        self.threshold = self.base;
        self.received = 0;
    }
}

pub(crate) fn direction(
    direction: RecoilDirection,
    owner: [f32; 3],
    target: [f32; 3],
    contact: [f32; 3],
    travel: [f32; 3],
) -> [f32; 3] {
    let (a, b) = match direction {
        RecoilDirection::Travel => (travel, [0.; 3]),
        RecoilDirection::AwayFromOwner => (target, owner),
        RecoilDirection::AwayFromContact => (target, contact),
        RecoilDirection::TowardContact => (contact, target),
        RecoilDirection::None => return [0.; 3],
    };
    crate::distance::planar_direction(a, b, [0.; 3])
}

ex_traits! {
    pub struct ContactTraits {
        pub technique_balance: i8,
        pub endure: bool = ENDURE,
        pub hard_hit: bool = HARD_HIT,
        pub air_brake: bool = AIR_BRAKE,
        pub prolong: bool = PROLONG,
    }
}

/// These clocks and impulses outlive the interrupted action.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Reaction {
    pub(crate) contributor_hits: Vec<u8>,
    pub(crate) defeat_pose: crate::death::DefeatPose,
    pub stun: crate::Stun,
    pub stagger: crate::Stagger,
    pub protection: crate::Protection,
    pub armor: Armor,
    pub recoil: Recoil,
    pub profile: crate::RecoilProfile,
    pub direction: [f32; 3],
    pub hit_shake_disabled: bool,
    pub(crate) hit_shake_ticks: u8,
    pub(crate) impact_ticks: u8,
    pub combo_hits: i32,
    pub combo_damage: i32,
    pub(crate) contact_recovery_sampled: bool,
    pub(crate) contact_recovery_command: bool,
    /// Profile permits normal hurt recovery without first reaching the floor.
    pub recover_in_air: bool,
    pub(crate) spell_revenge_used: bool,
}

impl Reaction {
    /// Shared contact feedback clock for model and portrait displacement.
    pub fn hit_shake_remaining(&self) -> u8 {
        self.hit_shake_ticks
    }

    pub(crate) fn advance_contact_feedback(&mut self) {
        self.hit_shake_ticks = self.hit_shake_ticks.saturating_sub(1);
        self.impact_ticks = self.impact_ticks.saturating_sub(1);
    }

    pub(crate) fn contact_feedback(&mut self, guard: crate::GuardResult) -> bool {
        const IMPACT_INTERVAL: u8 = 4;
        let repeated = self.impact_ticks != 0;
        self.impact_ticks = IMPACT_INTERVAL;
        self.start_hit_shake(guard);
        repeated
    }

    pub(crate) fn start_hit_shake(&mut self, guard: crate::GuardResult) {
        if !self.hit_shake_disabled {
            self.hit_shake_ticks = match guard {
                Broken => 14,
                Blocked { .. } => 6,
                crate::GuardResult::None => 10,
            };
        }
    }

    pub(crate) fn hit_shake_offset(&self) -> [f32; 3] {
        const DISPLACEMENT_PER_TICK: f32 = 4.;
        if self.hit_shake_ticks.is_multiple_of(2) {
            return [0.; 3];
        }
        let amount = DISPLACEMENT_PER_TICK * f32::from(self.hit_shake_ticks);
        let direction = if crate::distance::length(self.direction) >= 0.1 {
            self.direction
        } else {
            [1., 0., 0.]
        };
        direction.map(|axis| axis * amount)
    }

    pub(crate) fn validate(&self) -> Result<()> {
        self.profile.validate()?;
        ensure!(
            self.direction
                .iter()
                .chain(&self.recoil.pending)
                .all(|v| v.is_finite()),
            "invalid battle reaction motion"
        );
        Ok(())
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum ContactReaction {
    Hurt { alternate: bool, remaining: u32 },
    Guard,
}

impl Battle {
    pub(crate) fn suppress_recoil(
        &self,
        attacker: ActorId,
        target: ActorId,
        suppression_distance: f32,
    ) -> bool {
        if self.unison.staged() || self.actors[target].reaction.recoil.kind != RecoilKind::Normal {
            return false;
        }
        let Some(leader) = self.preferred_party_leader() else {
            return false;
        };
        let actor = &self.actors[leader];
        if actor.control == Control::Auto || !actor.available() {
            return false;
        }
        let selected = self.target(leader);
        let other = if attacker != leader && selected == Some(target) {
            target
        } else if target == leader && selected != Some(attacker) {
            attacker
        } else {
            return false;
        };
        crate::distance::planar_gap(actor.position, self.actors[other].position)
            < suppression_distance
    }
}

/// Resolve a contact into a reaction; the battle installs its owning task.
pub(crate) fn respond(
    owner: &Actor,
    target: &mut Actor,
    rule: HitRule,
    hit: crate::HitResult,
    direction: [f32; 3],
    suppressed: bool,
    mode: crate::damage::ContactMode,
) -> Option<ContactReaction> {
    const GUARD_BREAK_TICKS: u32 = 45;
    if hit.suppresses_reaction() {
        return None;
    }
    let guarded = hit.guard != crate::GuardResult::None;
    if target.time_stop == 0
        && target.reaction.recoil.start(
            &mut target.movement,
            rule,
            target.reaction.profile,
            guarded,
            suppressed,
        )
    {
        target.reaction.direction = direction;
    }
    let remaining = match hit.guard {
        Broken => GUARD_BREAK_TICKS,
        _ => hitstun(owner, target, rule.hitstun),
    };
    if !guarded {
        target.reaction.combo_hits = target.reaction.combo_hits.saturating_add(1);
        target.reaction.combo_damage = target
            .reaction
            .combo_damage
            .saturating_add(hit.amount.max(0));
    }
    // Contact gravity also carries a fatal hit's vertical impulse through landing.
    target.movement.gravity = crate::movement::GRAVITY;
    // A staged Unison victim can still recoil after its defeat has been deferred.
    let defeat_ends_reaction =
        target.hp <= 0 && !matches!(mode, crate::damage::ContactMode::Unison { held: true, .. });
    if defeat_ends_reaction
        || target.time_stop != 0
        || matches!(hit.guard, Blocked { special: true, .. })
    {
        return None;
    }
    if hit.blocked() {
        target.guard.auto_chance = 100;
        target.guard.recovery = crate::guard::BLOCK_RECOVERY_TICKS;
        target.movement.braking = 0.55;
        return Some(ContactReaction::Guard);
    }
    Some(ContactReaction::Hurt {
        alternate: hit.guard == Broken || rule.alternate_motion,
        remaining,
    })
}

fn hitstun(owner: &Actor, target: &Actor, base: u8) -> u32 {
    let traits = owner.equipment.contact;
    let extended = if owner.movement.airborne_action {
        traits.air_brake
    } else {
        traits.hard_hit
    };
    let slow = target
        .conditions
        .effective()
        .contains(crate::conditions::Condition::RecoveryDown);
    let technical = owner.side == Side::Party && traits.technique_balance <= -100;
    let duration = i64::from(base) + 10 * i64::from(slow) + 4 * i64::from(technical)
        - 5 * i64::from(target.equipment.contact.endure)
        + 10 * i64::from(extended);
    let reduction = i64::from(base) * i64::from(target.reaction.combo_hits.max(0) / 2) / 100;
    (duration - reduction).max(2) as u32
}

pub(crate) fn enter_hurt(target: &mut Actor) {
    target.reaction.protection = Default::default();
    target.reaction.stagger.initialized = false;
    target.reaction.contact_recovery_sampled = false;
    target.reaction.contact_recovery_command = false;
    target.guard.active = false;
    target.guard.recovery = 0;
    target.guard.recent_hurt_ticks = 60;
    target.movement.direction = target.facing_direction;
    target.movement.ground_turn_origin = None;
    target.hit_stop = 0;
    target.movement.acceleration = 0.;
    target.movement.gravity = crate::movement::GRAVITY;
    target.movement.braking = 0.275;
}

impl ActorTask {
    pub(crate) const AFTER_HIT: Self = Self::Recovering {
        remaining: 0,
        after_hit: true,
        idle_pose: None,
    };

    fn recovering_from_hit(&self) -> bool {
        use ActorTask::{Hurt, Knockdown, Paralysis, Recovering, Sleeping, Stunned};
        matches!(
            self,
            Hurt { .. }
                | Paralysis { .. }
                | Knockdown(_)
                | Sleeping
                | Stunned { .. }
                | Recovering {
                    after_hit: true,
                    ..
                }
        ) || matches!(self, Self::Mobility(motion) if motion.breakfall())
    }
}

impl Actor {
    /// Integrate the impulse before resolving contact with the floor.
    pub(crate) fn advance_recoil(&mut self, activity: Activity) -> bool {
        self.recoil_step(activity);
        let landed = !self.airborne() && self.movement.vertical <= 0.;
        crate::movement::floor(self);
        landed
    }
}

impl Battle {
    /// Release control now but let the outgoing motion finish this publication.
    pub(crate) fn hold_pose(&mut self, id: ActorId) {
        if let Some(models) = &mut self.models {
            models.preserve_pose_through(id, self.update + 1);
        }
    }

    pub(crate) fn begin_hurt(&mut self, actor: ActorId, remaining: u32, cues: &mut Vec<Cue>) {
        self.interrupt_actor(actor, cues);
        self.clear_technique_command(actor);
        enter_hurt(&mut self.actors[actor]);
        self.set_task(actor.index(), ActorTask::Hurt { remaining });
        self.runtime[actor].enemy_behavior.hurt_pending = true;
    }

    pub(crate) fn hurt_with_pose(
        &mut self,
        actor: ActorId,
        ticks: u32,
        alternate: bool,
        cues: &mut Vec<Cue>,
    ) {
        self.begin_hurt(actor, ticks, cues);
        self.model_requests
            .push(ModelRequest::Hurt { actor, alternate });
    }

    /// A failed paralysis check stalls this command without paying its cost.
    pub(crate) fn begin_paralysis(&mut self, actor: ActorId, cues: &mut Vec<Cue>) -> u8 {
        let remaining = 60;
        self.interrupt_actor(actor, cues);
        let owner = &mut self.actors[actor];
        owner.reaction.recoil = Default::default();
        owner.guard.active = false;
        owner.reaction.direction = owner.facing_direction.map(|v| -v);
        owner.reaction.start_hit_shake(crate::GuardResult::None);
        owner.movement.forward = 3.;
        owner.movement.braking = 0.275;
        owner.movement.acceleration = 0.;
        owner.movement.restore_gravity();
        self.set_task(actor.index(), ActorTask::Paralysis { remaining });
        cues.push(Cue::Paralyzed { actor });
        self.model_requests.push(ModelRequest::Hurt {
            actor,
            alternate: true,
        });
        remaining
    }

    pub(crate) fn advance_paralysis(&mut self, actor: ActorId, remaining: u8) -> bool {
        if self.actors[actor].hit_stop > 0 {
            return true;
        }
        self.actors[actor].advance_recoil(Activity::Hurt);
        let next = if let Some(remaining) = remaining.checked_sub(1) {
            ActorTask::Paralysis { remaining }
        } else {
            self.request_common(actor, crate::CommonPose::Idle);
            ActorTask::AFTER_HIT
        };
        self.set_task(actor.index(), next);
        true
    }

    /// Reuse the current body when blending between airborne and grounded hits.
    pub(crate) fn blend_reaction(
        &mut self,
        id: ActorId,
        select: impl FnOnce(ReactionMotions) -> (Option<u16>, u8),
    ) {
        let Some(model) = self.models.as_ref().and_then(|m| m.definition(id)) else {
            return;
        };
        let (clip, blend) = select(model.reactions);
        let motion = clip.map(|clip| MotionBinding {
            model: model.resource,
            clip,
        });
        self.request_pose(
            id,
            motion,
            Pose {
                blend,
                restart: false,
                ..Default::default()
            },
        );
    }

    pub(crate) fn advance_hurt(
        &mut self,
        id: ActorId,
        remaining: u32,
        input: &[crate::ControlInput],
        contacts: &crate::contact::Contacts,
        cues: &mut Vec<Cue>,
    ) -> Result<bool> {
        self.try_spell_revenge(id, input, cues)?;
        let actor = &mut self.actors[id];
        actor.reaction.recoil.advance_delay(&mut actor.movement);
        let next = ActorTask::Hurt {
            remaining: remaining.saturating_sub(1),
        };
        if actor.hit_stop > 0 || actor.reaction.recoil.delay > 0 {
            self.set_task(id.index(), next);
            return Ok(true);
        }
        let kind = actor.reaction.recoil.kind;
        let vertical = actor.movement.vertical;
        // A completed grounded hit pose can transition directly into knockdown.
        if kind == RecoilKind::Down {
            let finished = !actor.airborne()
                && vertical <= 0.
                && self
                    .models
                    .as_ref()
                    .is_some_and(|models| models.motion_finished_this_update(id, false));
            if !finished {
                self.blend_reaction(id, |r| (r.hurt[1], 8));
            }
        } else if kind.launching() && vertical != 0. {
            self.blend_reaction(id, |r| {
                if vertical > 0. {
                    (r.rising, r.rising_blend)
                } else {
                    (r.falling, r.falling_blend)
                }
            });
        }
        // Keep integrating recoil normally. Only defer the transition that
        // would end the combo, including a breakfall between strikes.
        let hold_combo =
            (remaining <= 1 || kind.contact()) && self.pending_mystic_combo(id, contacts).is_some();
        if !hold_combo && self.begin_contact_recovery(id, true, cues) {
            return Ok(true);
        }
        let actor = &mut self.actors[id];
        let landed = actor.advance_recoil(Activity::Hurt);
        let standing = landed && !kind.contact();
        let timer_finished = remaining <= u32::from(!standing);
        if !hold_combo
            && (landed || (!kind.contact() && actor.reaction.recover_in_air))
            && (kind.breakfall_allowed() || timer_finished)
        {
            self.finish_combo_recovery(id, cues);
            if kind.contact() {
                self.actors[id].reaction.recoil.kind.land();
                self.start_knockdown(id, true, cues);
                self.initialize_knockdown_window(id, cues);
            } else if standing {
                self.set_task(id.index(), ActorTask::AFTER_HIT);
            } else {
                self.enter_idle(id);
            }
        } else {
            self.set_task(id.index(), next);
        }
        Ok(true)
    }

    pub(crate) fn enter_idle(&mut self, id: ActorId) {
        self.reset_idle_state(id);
        let reaction = &mut self.actors[id].reaction;
        self.ledger.record_combo_damage(reaction.combo_damage);
        reaction.contributor_hits.fill(0);
        reaction.combo_hits = 0;
        reaction.combo_damage = 0;
        reaction.spell_revenge_used = false;
    }

    /// Reset activity without ending the received combo, for a staged attack.
    pub(crate) fn reset_idle_state(&mut self, id: ActorId) {
        // Releasing guard clears protection now; the resting pose starts next update.
        if self.activity(id) == Activity::Guarding {
            self.hold_pose(id);
        }
        let actor = &self.actors[id];
        let after_hit = self.runtime[id].task().recovering_from_hit();
        let delay = if self.pending_technique(id).is_some() {
            crate::decision::QUEUED_COMMAND_DELAY
        } else if matches!(actor.control, Control::Auto | Control::Enemy)
            && let Some(definition) = self.prepared.actor_setup[id].decision
        {
            let roll = if definition.idle_variation == 0 {
                0
            } else {
                self.random.next_u16()
            };
            definition.idle_delay(roll, after_hit)
        } else {
            0
        };
        let actor = &mut self.actors[id];
        if !actor.movement.turning_disabled && actor.movement.hover_ready() {
            actor.facing_direction = crate::control::direction_from_heading(actor.heading);
        }
        actor.sample_gauge_trails();
        actor.movement.reset_hover();
        actor.secondary_wind.set(false, 0);
        actor.control_ex_state.recover();
        actor.proficiency = 0;
        actor.input = Default::default();
        actor.reaction.contact_recovery_command = false;
        actor.reaction.armor.reset();
        actor.reaction.stagger.received = 0;
        actor.reaction.stagger.initialized = false;
        actor.guard.reset_auto_chance(&mut self.random);
        actor.guard.pressure = 0;
        actor.guard.active = false;
        actor.guard.kind = crate::GuardKind::Normal;
        actor.guard.recovery = 0;
        actor.movement.forward = 0.;
        actor.movement.vertical = 0.;
        actor.movement.acceleration = 0.;
        actor.movement.restore_gravity();
        actor.movement.braking = 0.55;
        actor.movement.locomotion = crate::Locomotion::Idle;
        let runtime = &mut self.runtime[id];
        runtime.combo = Default::default();
        runtime.idle_timer = delay;
        runtime.special_guard_pending = None;
        if let Some(control) = &mut runtime.control {
            control.resume_ground_input();
        }
        self.set_task(id.index(), ActorTask::None);
        self.remember_idle_home(id.index());
    }
}

#[cfg(test)]
mod tests;

#[cfg(test)]
#[path = "reaction/contact_ex_tests.rs"]
mod contact_ex_tests;
