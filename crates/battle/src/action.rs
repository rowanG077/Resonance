//! Runtime ownership for actor attacks, casting and recovery.
use crate::{ActionDefinition, ActionExecution, ActionId, ActorId, Battle, Cue};
use anyhow::Result;
use std::sync::Arc;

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
        let ActionExecution::Attack(attack) = &self.execution else {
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

#[derive(Clone)]
pub(crate) enum Execution {
    Attack(crate::attack::AttackRun),
    Casting(Option<crate::casting::CastRun>),
    LeavingArena,
    Recovering {
        remaining: u32,
    },
    /// Events are complete or cancelled; the recovery transition is pending.
    Complete,
    /// The action has no remaining work.
    Finished,
    /// Casting was cancelled; ordinary control initializes on the next visit.
    Cancelled,
}

state_record! {
    #[derive(Clone)]
    pub(crate) struct Sequence {
        pub fn new(
            key: crate::ActionKey,
            action: &Arc<ActionDefinition>,
            actor: ActorId,
            target: ActorId,
            started_at: u64,
        ) -> Self {
            let execution = match &action.execution {
                ActionExecution::Casting(_) => Execution::Casting(None),
                ActionExecution::Attack(_) => Execution::Attack(crate::attack::AttackRun::Starting),
                ActionExecution::LeaveArena => Execution::LeavingArena,
            };
        }

        pub action: crate::ActionKey = key,
        /// Automatic elemental variants keep the requested arte's TP price.
        pub tp_action: crate::ActionKey = key,
        pub definition: Arc<ActionDefinition> = Arc::clone(action),
        pub actor: ActorId = actor,
        pub target: ActorId = target,
        pub age: u32,
        pub combo: Option<crate::control::ComboWindow> = action.combo_window(),
        pub started_at: u64 = started_at,
        pub normal: Option<crate::control::NormalState>,
        pub melee: Option<crate::melee::Window>,
        pub contact_target: Option<ActorId>,
        /// Action ages at the request and completion of the current primary pose blend.
        pub pose_blend: Option<std::ops::Range<u32>>,
        /// Any accepted contact, including guard, owned by this action.
        pub contact_made: bool,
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

    pub(crate) fn events_complete(&self) -> bool {
        matches!(
            self.execution,
            Execution::Complete | Execution::Finished | Execution::Cancelled
        )
    }

    pub(crate) fn finished(&self) -> bool {
        matches!(self.execution, Execution::Finished | Execution::Cancelled)
    }

    pub(crate) fn running(&self) -> bool {
        !matches!(
            self.execution,
            Execution::Recovering { .. } | Execution::Finished | Execution::Cancelled
        )
    }
    pub(crate) fn player_combo_window(&self) -> Option<crate::control::ComboWindow> {
        self.combo.filter(|window| {
            self.age <= window.ends_at
                && (self.running() || self.normal == Some(crate::control::NormalState::Landing))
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
        self.normal == Some(crate::control::NormalState::Landing)
            && self.combo.is_some_and(|window| self.age <= window.ends_at)
    }

    /// A selected entry track owns the entire timeline. Unison owns its own links.
    pub(crate) fn select_attack_track(&mut self, definition: Arc<ActionDefinition>) {
        if !self.unison {
            self.combo = definition.combo_window();
        }
        self.definition = definition;
    }

    pub(crate) fn activity(&self) -> crate::Activity {
        match &self.execution {
            Execution::LeavingArena => crate::Activity::Escaping,
            Execution::Complete | Execution::Recovering { .. } => crate::Activity::Recovering,
            Execution::Casting(run) => crate::Activity::Casting {
                held: run.as_ref().is_some_and(|cast| cast.held),
            },
            _ => crate::Activity::Action,
        }
    }

    /// Discard future attack work without retracting already submitted contacts.
    pub(crate) fn cancel_attack_events(&mut self) {
        self.execution = Execution::Complete;
        self.melee = None;
    }

    pub(crate) fn recover(
        &mut self,
        battle: &mut Battle,
        id: ActionId,
        remaining: u32,
        cues: &mut Vec<Cue>,
    ) -> Result<()> {
        if !self.running() {
            return Ok(());
        }
        battle.end_action_scene(id);
        if self.traversal.take().is_some() {
            battle.actors[self.actor].movement.forward = 0.;
        }
        self.cancel_attack_events();
        self.execution = Execution::Recovering { remaining };
        cues.push(Cue::RetireActionEffects(id));
        battle.clear_special_guard(self.actor);
        battle.clear_special_guard_pending(self.actor);
        let actor = &mut battle.actors[self.actor];
        actor.movement.restore_gravity();
        if actor.side == crate::Side::Enemy {
            actor.reaction.armor.threshold = 0;
            actor.reaction.armor.received = 0;
        }
        if self.unison {
            if let Some(models) = &mut battle.models {
                models.restore_action_weapons(self.actor, id);
            }
            Ok(())
        } else {
            battle.discharge_stored_spell(id, self.actor, cues)
        }
    }
}

/// A single visit to an in-flight action. The detached sequence belongs to
/// this visit until its next stage or the handoff to recovery is known.
pub(crate) struct ActionTick<'a> {
    pub battle: &'a mut Battle,
    pub id: ActionId,
    pub sequence: &'a mut Sequence,
    pub cues: &'a mut Vec<Cue>,
}

pub(crate) type ActionStep = Result<Option<u32>>;

impl ActionTick<'_> {
    pub fn parts(&mut self) -> (&mut Battle, ActionId, &mut Sequence, &mut Vec<Cue>) {
        (self.battle, self.id, self.sequence, self.cues)
    }

    pub fn resume(self, execution: Execution) -> ActionStep {
        self.sequence.execution = execution;
        Ok(None)
    }
}

pub(crate) fn step_sequence(
    battle: &mut Battle,
    id: ActionId,
    sequence: &mut Sequence,
    contacts: &mut crate::contact::Contacts,
    items: &mut dyn crate::item::Provider,
    cues: &mut Vec<Cue>,
) -> ActionStep {
    let run = std::mem::replace(&mut sequence.execution, Execution::Complete);
    let tick = ActionTick {
        battle,
        id,
        sequence,
        cues,
    };
    match run {
        Execution::Attack(run) => crate::attack::step(tick, run, contacts, items),
        Execution::Casting(run) => crate::casting::step(tick, run),
        execution => tick.resume(execution),
    }
}
