//! Stagger buildup and knockdown recovery.
use crate::state::ActorTask;
use crate::{
    Activity, Actor, ActorId, Battle, CommonPose, Cue, MotionBinding, Pose, RecoilKind, Side,
    mobility::Mobility,
};
use Recovery::{Down, Rising};
use anyhow::Result;

/// Minimum get-up delay; control also waits for the pose to finish.
pub(crate) const GET_UP_DURATION: u32 = 10;

#[derive(Debug, Clone, Copy)]
pub(crate) enum Recovery {
    Down { remaining: u32 },
    Rising { remaining: u32 },
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum ProtectionMode {
    #[default]
    None,
    /// Full damage with ordinary reaction suppression.
    Armor,
    Down,
    Recovery,
    /// Escape protection retains its extra mode flag.
    Escape,
}

/// Protection has its own common timer, independent of the recovery animation.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Protection {
    pub mode: ProtectionMode,
    pub remaining: u32,
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum HitProtection {
    #[default]
    None,
    Armored,
    Reduced,
    Avoided,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Stagger {
    pub threshold: u8,
    pub received: u8,
    pub duration: u8,
    /// Counts down independently after the first grounded down visit.
    pub window: u8,
    pub(crate) initialized: bool,
    /// Only the action delaying get-up can hit down beyond the ordinary window.
    pub(crate) get_up_held_by: Option<crate::ActionId>,
}

impl Default for Stagger {
    fn default() -> Self {
        Self {
            threshold: u8::MAX,
            received: 0,
            duration: 0,
            window: 0,
            initialized: false,
            get_up_held_by: None,
        }
    }
}

impl Protection {
    pub(crate) fn item(&mut self) {
        self.armor(60);
    }

    /// Shared protection for item use and Taunt Guard.
    pub(crate) fn armor(&mut self, duration: u32) {
        // Recovery and escape protection take priority over ordinary armor.
        if !matches!(self.mode, ProtectionMode::Recovery | ProtectionMode::Escape) {
            self.mode = ProtectionMode::Armor;
            self.remaining = self.remaining.max(duration);
        }
    }
    pub(crate) fn recover(&mut self) {
        self.mode = ProtectionMode::Recovery;
        self.remaining = self.remaining.max(120);
    }

    pub(crate) fn escape(&mut self) {
        self.protect_transition(180);
    }

    /// Enter Escape protection and preserve any longer remaining timer.
    pub(crate) fn protect_transition(&mut self, duration: u32) {
        self.mode = ProtectionMode::Escape;
        self.remaining = self.remaining.max(duration);
    }

    pub(crate) fn step(&mut self) {
        if self.remaining != 0 {
            self.remaining -= 1;
            if self.remaining == 0 {
                self.mode = ProtectionMode::None;
            }
        }
    }

    /// Return reaction protection and the power-of-two damage reduction.
    pub(crate) fn hit(self, side: Side, window_open: bool, hits_down: bool) -> (HitProtection, u8) {
        match self.mode {
            ProtectionMode::None => (HitProtection::None, 0),
            ProtectionMode::Armor => (HitProtection::Armored, 0),
            ProtectionMode::Down if window_open && hits_down => (HitProtection::None, 0),
            ProtectionMode::Down if window_open => (HitProtection::Reduced, 3),
            ProtectionMode::Down if side == Side::Enemy => (HitProtection::Reduced, 2),
            ProtectionMode::Recovery | ProtectionMode::Escape if side == Side::Enemy => {
                (HitProtection::Reduced, 3)
            }
            _ => (HitProtection::Avoided, 0),
        }
    }
}

pub(crate) fn threshold_reached(actor: &Actor) -> bool {
    actor.hp > 0
        && actor.time_stop == 0
        && actor.reaction.stagger.received >= actor.reaction.stagger.threshold
}

/// Automatic breakfall is offered once when grounded or descending from a launch.
pub(crate) fn automatic_breakfall_ready(actor: &Actor, activity: Activity) -> bool {
    actor.reaction.recoil.kind.launching() && actor.movement.vertical <= 0.
        || actor.reaction.recoil.kind == RecoilKind::Down
            && activity == Activity::KnockedDown
            && !actor.airborne()
}

/// Manual controls request recovery with Guard. Autonomous actors try once per
/// eligible contact, with a chance proportional to their remaining health.
pub(crate) fn sample_contact_recovery(
    actor: &mut Actor,
    activity: Activity,
    enabled: bool,
    guard_pressed: bool,
    roll: impl FnOnce() -> u16,
) {
    if !enabled
        || !actor.available()
        || !actor.reaction.recoil.kind.contact()
        || !matches!(activity, Activity::Hurt | Activity::KnockedDown)
    {
        actor.reaction.contact_recovery_command = false;
        return;
    }
    match actor.control {
        crate::Control::Manual | crate::Control::SemiAuto => {
            actor.reaction.contact_recovery_command = guard_pressed;
        }
        crate::Control::Auto | crate::Control::Enemy
            if actor.reaction.recoil.delay == 0
                && !actor.reaction.contact_recovery_sampled
                && automatic_breakfall_ready(actor, activity) =>
        {
            actor.reaction.contact_recovery_command = (roll() % 100) < actor.hp_percent() as u16;
            actor.reaction.contact_recovery_sampled = true;
        }
        _ => {}
    }
}

impl Battle {
    fn recovery(&mut self, id: ActorId, state: Recovery) {
        self.set_task(id.index(), ActorTask::Knockdown(state));
    }
    pub(crate) fn enter_knockdown(&mut self, id: ActorId, cues: &mut Vec<Cue>) {
        self.interrupt_actor(id, cues);
        let reaction = &mut self.actors[id.index()].reaction;
        reaction.protection.mode = ProtectionMode::Down;
        reaction.stagger.get_up_held_by = None;
        let remaining = u32::from(reaction.stagger.duration);
        self.recovery(id, Down { remaining });
    }

    pub(crate) fn enter_get_up(&mut self, id: ActorId) {
        self.recovery(
            id,
            Rising {
                remaining: GET_UP_DURATION,
            },
        );
    }

    pub(crate) fn advance_knockdown(
        &mut self,
        id: ActorId,
        recovery: Recovery,
        outgoing_finished: bool,
        contacts: &crate::contact::Contacts,
        cues: &mut Vec<Cue>,
    ) -> Result<bool> {
        let i = id.index();
        let contact = self.actors[i].reaction.recoil.kind.contact();
        let models = self.models.as_ref();
        let model = models.and_then(|m| m.definition(id));
        match recovery {
            Rising { remaining } => {
                let pose = model.and_then(|m| {
                    let r = m.reactions;
                    if contact { r.get_up } else { r.stagger_get_up }
                });
                let finished = || {
                    pose.and_then(|_| models?.main_motion_observation(id))
                        .is_none_or(|m| m.finished)
                };
                if remaining <= 1 && finished() {
                    self.actors[i].reaction.protection.recover();
                    self.enter_idle(id);
                    // Control recovers now. The next visit selects the idle pose.
                    if let Some(models) = &mut self.models {
                        models.preserve_pose_through(id, self.update + 1);
                    }
                } else {
                    let remaining = remaining.saturating_sub(1);
                    self.recovery(id, Rising { remaining });
                }
            }
            Down { remaining } if !self.actors[i].airborne() => {
                if !contact
                    && let Some(model) = model
                    && let Some(clip) = model.reactions.stagger_down
                {
                    let motion = MotionBinding {
                        model: model.resource,
                        clip,
                    };
                    let pose = Pose {
                        blend: 12,
                        restart: false,
                        ..Default::default()
                    };
                    self.request_pose(id, Some(motion), pose);
                }
                self.initialize_knockdown_window(i, cues);
                self.apply_knockdown_impact(id, cues);
                // Stagger can bypass Hurt. Keep the countdown but defer breakfall
                // and get-up while the same combo continues.
                let hold = self.pending_mystic_combo(id, contacts);
                if remaining == 0 {
                    self.actors[i].reaction.stagger.get_up_held_by = hold;
                    if hold.is_none() {
                        self.enter_get_up(id);
                    }
                } else if outgoing_finished {
                    self.recovery(
                        id,
                        Down {
                            remaining: remaining - 1,
                        },
                    );
                }
                if hold.is_none() {
                    self.begin_contact_recovery(id, false, cues);
                }
            }
            Down { .. } => {}
        }
        let activity = self.activity(id);
        let actor = &mut self.actors[i];
        actor.recoil_step(activity);
        crate::movement::floor(actor);
        Ok(true)
    }
}

#[cfg(test)]
mod tests;

impl Battle {
    /// Controls retain the request; Hurt or Down decides when to consume it.
    pub(crate) fn begin_contact_recovery(
        &mut self,
        id: ActorId,
        from_hurt: bool,
        cues: &mut Vec<Cue>,
    ) -> bool {
        let i = id.index();
        let actor = &mut self.actors[i];
        let reaction = &mut actor.reaction;
        let recoil = reaction.recoil.kind;
        let ready = if from_hurt {
            recoil.contact()
        } else {
            recoil.breakfall_allowed()
        };
        if !reaction.contact_recovery_command
            || !ready
            || !self.prepared.actor_setup[i].contact_recovery
        {
            return false;
        }
        // Reset the combo without ordinary recovery accounting.
        actor.guard.pressure = 0;
        reaction.combo_hits = 0;
        reaction.combo_damage = 0;
        reaction.contact_recovery_sampled = false;
        reaction.contact_recovery_command = false;
        reaction.recoil.kind = RecoilKind::Normal;
        reaction.protection = Default::default();
        let m = &mut actor.movement;
        m.airborne_action = true;
        m.vertical = 16.5;
        m.forward = 5.5;
        m.direction = reaction.direction;
        cues.push(Cue::Breakfall { actor: id });
        self.set_task(i, ActorTask::Mobility(Mobility::Breakfall));
        self.request_common(id, CommonPose::Breakfall);
        true
    }
    /// Run after impact and before get-up, countdown, and recovery.
    pub(crate) fn apply_knockdown_impact(&mut self, id: ActorId, cues: &mut Vec<Cue>) {
        let i = id.index();
        let actor = &mut self.actors[i];
        if actor.airborne()
            || !actor.reaction.recoil.kind.launching()
            || self.models.as_ref().is_some_and(|m| !m.down_pose_ready(id))
        {
            return;
        }
        actor.reaction.recoil.kind.finish_impact();
        let count = &mut self.ledger.achievements[i].knockdowns;
        *count = count.saturating_add(1);
        let recovery = &mut self.runtime[i].recovery;
        let mut amount = (i64::from(recovery.last_hit_damage) * 25 / 100) as i32;
        if actor.equipment.control_ex.roll {
            amount >>= 1;
        }
        if amount != 0 {
            actor.hp = actor.hp.saturating_sub(amount.max(0));
            recovery.last_hit_damage = amount;
            recovery.last_hit_recovery = amount >> 1;
            cues.push(Cue::IncidentalDamage { actor: id, amount });
        }
        // Apply the recovery finish flag even when the nominal amount is zero.
        actor.hp = actor.hp.max(1);
        cues.push(Cue::KnockdownImpact { actor: id });
    }
}
