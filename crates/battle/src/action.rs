//! Runtime ownership for actor attacks, casting and recovery.
use crate::prelude::*;
use crate::{
    ActionDefinition,
    attack::{AttackPhase, PlayPose},
    control::NormalState,
    item::Provider,
};

pub(crate) use resonance_content::battle_action::{finite, nonnegative, positive};

/// Sorted tracks can share a tick. The first and last entries bound the schedule.
pub(crate) fn scheduled<T>(track: &[T], at: impl Fn(&T) -> u16, first: u32, end: u16) -> bool {
    track.is_sorted_by_key(&at)
        && track
            .first()
            .is_none_or(|entry| u32::from(at(entry)) >= first)
        && track.last().is_none_or(|entry| at(entry) <= end)
}

/// Sample a validated sorted track directly by age. Simultaneous events stay in
/// source order. No cursor has to advance when a release loses its recipient.
pub(crate) fn at_tick<T>(track: &[T], age: u32, tick: impl Fn(&T) -> u16) -> &[T] {
    let first = track.partition_point(|entry| u32::from(tick(entry)) < age);
    let remaining = &track[first..];
    &remaining[..remaining.partition_point(|entry| u32::from(tick(entry)) == age)]
}

/// Unsorted tracks retain authored ordering, including simultaneous events. A scene
/// can begin after age zero, so sampling never depends on earlier visits.
pub(crate) fn due<T>(track: &[(u16, T)], age: u32) -> impl Iterator<Item = &T> {
    track
        .iter()
        .filter_map(move |(at, value)| (u32::from(*at) == age).then_some(value))
}

impl ActionDefinition {
    fn combo_window(&self) -> Option<crate::control::ComboWindow> {
        let ActionDefinition::Attack(attack) = self else {
            return None;
        };
        Some(crate::control::ComboWindow {
            opens_at: u32::from(attack.chain_at?),
            retry_at: attack.chain_retry_at.map(u32::from),
            ends_at: u32::from(attack.end_at),
            closed_input_ticks: attack
                .combo_input_until
                .map_or(0, |until| u32::from(attack.end_at - until)),
        })
    }
}

/// A sequence only stores work that can survive to the next actor visit.
/// Contact decisions live in the current pass until all actors have moved.
#[derive(Clone)]
pub(crate) enum Execution {
    Attack(AttackPhase),
    Casting(Option<crate::casting::CastRun>),
    LeavingArena,
    Recovering {
        remaining: u32,
    },
    /// A landing or spell has discarded its events before entering recovery.
    Complete,
}

/// Next visit of a live action. Tick waits for the actor's next turn.
/// Other visits are due immediately after contacts, in action handle order.
#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum Step {
    Tick,
    Advance,
    Recover(u32),
    /// A landing may replace an existing airborne recovery clock.
    Land(u32),
    FinishRecovery,
}

/// No successor means the action has already finished or been replaced.
pub(crate) type ActionStep = Result<Option<Step>>;

state_record! {
    #[derive(Clone)]
    pub(crate) struct Sequence {
        pub fn new(
            id: ActionId,
            key: crate::ActionKey,
            action: &ActionDefinition,
            actor: ActorId,
            target: ActorId,
            started_at: u64,
        ) -> Self {
            let execution = match action {
                ActionDefinition::Casting(_) => Execution::Casting(None),
                ActionDefinition::Attack(_) => Execution::Attack(AttackPhase::Opening { selected: false }),
                ActionDefinition::LeaveArena => Execution::LeavingArena,
            };
        }

        pub id: ActionId = id,
        pub action: crate::ActionKey = key,
        /// Automatic elemental variants keep the requested arte's TP price.
        pub tp_action: crate::ActionKey = key,
        pub definition: ActionDefinition = action.clone(),
        pub actor: ActorId = actor,
        pub target: ActorId = target,
        pub age: u32,
        pub combo: Option<crate::control::ComboWindow> = action.combo_window(),
        pub started_at: u64 = started_at,
        pub normal: Option<NormalState>,
        pub melee: Option<crate::melee::Window>,
        pub contact_target: Option<ActorId>,
        /// Action ages at the request and completion of the current primary pose blend.
        pub pose_blend: Option<std::ops::Range<u32>>,
        /// Any accepted contact, including guard, owned by this action.
        pub contact_made: bool,
        /// This action increased its intended victim's combo, excluding guarded contacts.
        pub hit_target: bool,
        /// Selected Unison artes keep ordinary action playback, with scene-owned admission.
        pub unison: bool,
        /// The weapon element changed the originally requested action.
        pub elemental_change: bool,
        /// The first use waits for its acquisition presentation before starting.
        pub learning: bool,
        /// An effective contact supplies both the victim for seals or theft
        /// and the nominal damage available to a drain.
        pub struck: Option<(ActorId, i32)>,
        pub cyclone_target: Option<(ActorId, [f32; 3])>,
        pub traversal: Option<crate::attack::Traversal>,
        pub camera_shot: Option<crate::camera::AttackShot>,
        pub(crate) execution: Execution = execution,
    }
}
impl Sequence {
    pub(crate) fn struck_target(&self) -> Option<ActorId> {
        self.struck.map(|(actor, _)| actor)
    }

    /// Haste can advance a second action tick during the admission update.
    pub(crate) fn at_admission(&self, update: u64) -> bool {
        self.started_at == update && self.age == 0
    }

    pub(crate) fn attacking(&self) -> bool {
        matches!(self.execution, Execution::Attack(_))
    }

    pub(crate) fn running(&self) -> bool {
        !matches!(self.execution, Execution::Recovering { .. })
    }

    pub(crate) fn player_combo_window(&self) -> Option<crate::control::ComboWindow> {
        self.combo.filter(|window| {
            self.age <= window.ends_at
                && (self.running() || self.normal == Some(NormalState::Landing))
        })
    }

    pub(crate) fn accepts_combo_input(&self) -> bool {
        self.player_combo_window()
            .is_some_and(|window| window.ends_at - self.age >= window.closed_input_ticks)
    }

    pub(crate) fn begin_pose_blend(&mut self, ticks: u8) {
        self.pose_blend = (ticks != 0).then_some(self.age..self.age + u32::from(ticks));
    }

    /// The landed normal still owns the attack phase through its final chain visit.
    pub(crate) fn in_normal_landing_window(&self) -> bool {
        self.normal == Some(NormalState::Landing)
            && self.combo.is_some_and(|window| self.age <= window.ends_at)
    }

    /// A selected entry track owns the entire timeline. Unison owns its own links.
    pub(crate) fn select_attack_track(&mut self, attack: Arc<crate::PreparedAttack>) {
        self.definition = ActionDefinition::Attack(attack);
        if !self.unison {
            self.combo = self.definition.combo_window();
        }
    }

    pub(crate) fn activity(&self) -> crate::Activity {
        match &self.execution {
            Execution::LeavingArena => crate::Activity::Escaping,
            Execution::Complete | Execution::Recovering { .. } => crate::Activity::Recovering,
            Execution::Casting(run) => crate::Activity::Casting {
                held: run.as_ref().is_some_and(|cast| cast.held),
            },
            Execution::Attack(_) => crate::Activity::Action,
        }
    }

    /// Discard future attack work without retracting already submitted contacts.
    pub(crate) fn cancel_attack_events(&mut self) {
        self.execution = Execution::Complete;
        self.melee = None;
    }

    /// End the action's exclusive use of the scene and equipment together.
    /// Released projectiles, pose playback and recovery have their own clocks.
    fn release_stage(&self, battle: &mut Battle) {
        battle.end_action_scene(self.actor, self.id);
        battle.models.restore_action_weapons(self.actor, self.id);
    }

    /// A normal keeps its mask through recovery. Only a link installs the next
    /// normal while the outgoing sequence is still being visited.
    pub(crate) fn retire(&self, battle: &mut Battle) {
        self.release_stage(battle);
        if battle
            .actor_sequence(self.actor)
            .is_none_or(|next| next.normal.is_none())
        {
            battle.actors[self.actor].hidden_normal_weapons.clear();
        }
    }

    pub(crate) fn recover(&mut self, battle: &mut Battle, remaining: u32) -> Result<()> {
        if !self.running() {
            return Ok(());
        }
        self.release_stage(battle);
        if self.traversal.take().is_some() {
            battle.actors[self.actor].movement.forward = 0.;
        }
        self.melee = None;
        self.execution = Execution::Recovering { remaining };
        battle.cues.push(Cue::RetireActionEffects(self.id));
        battle.clear_special_guard(self.actor);
        battle.clear_special_guard_pending(self.actor);
        let actor = &mut battle.actors[self.actor];
        actor.movement.restore_gravity();
        if actor.side == crate::Side::Enemy {
            actor.reaction.armor.threshold = 0;
            actor.reaction.armor.received = 0;
        }
        if self.unison {
            Ok(())
        } else {
            battle.discharge_stored_spell(self.id, self.actor)
        }
    }
}

impl Battle {
    /// Only the actor's tick can submit a strike. Its link, recovery and completion
    /// decisions run after all hits have resolved, at the pre-movement height.
    pub(crate) fn step_sequence(
        &mut self,
        sequence: &mut Sequence,
        step: Step,
        items: &mut dyn Provider,
    ) -> ActionStep {
        use Step::*;
        let actor = sequence.actor;
        let height = self.runtime[actor].geometry.position[1];
        match step {
            Tick => return self.advance_sequence(sequence, items),
            _ if !matches!(step, Land(_))
                && matches!(sequence.definition, ActionDefinition::Attack(_))
                && (sequence.normal != Some(NormalState::Landing) || step == Advance)
                && (self.chain_enemy(sequence)? || self.chain_normal(sequence, height)?) =>
            {
                return Ok(None);
            }
            Land(mut remaining) | Recover(mut remaining) => {
                if matches!(step, Land(_)) {
                    if self.land_normal(sequence, height)? {
                        return Ok(None);
                    }
                    remaining += self.runtime[actor].combo.normal_recovery_ticks();
                    // Recovery may have begun in midair. Only its landing clock changes.
                    if let Execution::Recovering { remaining: clock } = &mut sequence.execution {
                        *clock = remaining;
                        return Ok(Some(Tick));
                    }
                } else if let ActionDefinition::Attack(attack) = &sequence.definition
                    && let Some(pose) = attack.recovery_pose
                {
                    pose.play(self, actor);
                }
                sequence.recover(self, remaining)?;
                self.restore_contact_recovery_expression(sequence);
            }
            Advance if !matches!(sequence.execution, Execution::Complete) => sequence.age += 1,
            FinishRecovery | Advance => {
                if sequence.unison || step == Advance {
                    self.enter_idle(actor);
                } else {
                    self.complete_ordinary_action(actor)?;
                }
                self.cues.push(Cue::Completed {
                    action: sequence.id,
                });
                return Ok(None);
            }
        }
        Ok(Some(Tick))
    }

    fn advance_sequence(
        &mut self,
        sequence: &mut Sequence,
        items: &mut dyn Provider,
    ) -> ActionStep {
        let id = sequence.id;
        let actor = sequence.actor;
        let actor_action = matches!(sequence.definition, ActionDefinition::Attack(_));
        if !self.actors[actor].available() {
            self.clear_special_guard(actor);
            self.cues.push(Cue::Interrupted { action: id });
            return Ok(None);
        }
        let waiting = actor_action && self.actors[actor].hit_stop != 0
            || sequence.learning && self.timed_hold.is_some();
        if actor_action {
            self.prepare_attack_entry(sequence, waiting);
            if self.action_substep.is_none() && !sequence.at_admission(self.update) {
                self.sample_action_combo(sequence);
            }
        }
        if waiting {
            return Ok(Some(Step::Tick));
        }
        sequence.learning = false;
        let contact_recovery = sequence.contact_recovery_requested();
        let previous_vertical = self.actors[actor].movement.vertical;
        let contacts_before_step = self.action_pass.contacts.len();
        let step = match std::mem::replace(&mut sequence.execution, Execution::Complete) {
            Execution::Casting(run) => crate::casting::step(self, sequence, run)?,
            Execution::LeavingArena => {
                sequence.execution = Execution::LeavingArena;
                sequence.age += 1;
                return Ok(Some(Step::Tick));
            }
            Execution::Complete => Some(Step::Advance),
            Execution::Recovering { remaining } => {
                let combo = sequence.in_normal_landing_window();
                let advance = !combo || self.models.motion_ready_this_update(actor);
                sequence.execution = Execution::Recovering {
                    remaining: remaining.saturating_sub(u32::from(advance)),
                };
                if combo {
                    // A landing link waits for both the pose and this tick's contacts.
                    return Ok(Some(if advance { Step::Advance } else { Step::Tick }));
                }
                if matches!(sequence.definition, ActionDefinition::Casting(_)) {
                    self.advance_cast_recovery_pose(actor, remaining);
                }
                if sequence.normal == Some(NormalState::Landing) {
                    sequence.age += 1;
                }
                return Ok(Some(
                    if remaining == 0 && !self.actors[actor].needs_landing() {
                        Step::FinishRecovery
                    } else {
                        Step::Tick
                    },
                ));
            }
            Execution::Attack(run) => crate::attack::step(self, sequence, run, items)?,
        };
        if !self.actors[actor].available() {
            self.cues.push(Cue::Interrupted { action: id });
            return Ok(None);
        }
        if !actor_action {
            return Ok(step);
        }
        if step.is_none() || contact_recovery {
            let step = if step.is_none() {
                self.cues.push(Cue::Interrupted { action: id });
                None
            } else {
                if self.chain_enemy(sequence)? {
                    return Ok(None);
                }
                self.enter_contact_recovery(sequence)?;
                Some(Step::Tick)
            };
            self.action_pass.contacts.truncate(contacts_before_step);
            return Ok(step);
        }
        let owner = &self.actors[actor];
        // A grounded martial link cancels the lift but keeps the forward step.
        // A strike submitted on this visit keeps the usual post-contact link.
        if self.action_pass.contacts.len() == contacts_before_step
            && sequence.normal.is_none()
            && owner.control.player()
            && !owner.airborne()
            && previous_vertical <= 0.
            && owner.movement.vertical > crate::movement::GROUND_TOLERANCE
            && let Some(crate::action_selection::BufferedAction::Technique(action)) =
                self.runtime[actor].combo.buffered
            && self.player_ground_attack(actor, action)
            && self.chain_normal(sequence, owner.position[1])?
        {
            self.actors[actor].movement.vertical = previous_vertical;
            return Ok(None);
        }
        Ok(step)
    }
}
