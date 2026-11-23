//! Native actor policy and idle scheduling.
use crate::{
    Activity, ActorId, Battle, BattlePhase,
    Control::{Auto, Enemy},
    Cue, Locomotion, PreparedBattle, Side, TargetActor, TargetPolicy,
};
use anyhow::{Context, Result, ensure};

#[cfg(test)]
mod entry_target_tests;

#[derive(Debug, Clone, Copy)]
pub struct EntryChoice {
    pub actor: ActorId,
    pub strategy: TargetPolicy,
}

#[derive(Debug, Clone, Copy)]
pub struct DecisionDefinition {
    pub idle_ticks: u32,
    pub idle_variation: u32,
}

pub(crate) const QUEUED_COMMAND_DELAY: u32 = 15;
const MIN_REACTION_DELAY: u32 = 15;
const REACTION_DELAY_DIVISOR: u32 = 8;

fn idle_offset(roll: u16, variation: u32) -> u32 {
    u32::from(roll).checked_rem(variation).unwrap_or(0)
}

impl DecisionDefinition {
    pub(crate) fn idle_delay(self, roll: u16, after_hit: bool) -> u32 {
        let delay = self
            .idle_ticks
            .saturating_add(idle_offset(roll, self.idle_variation));
        if after_hit {
            (delay / REACTION_DELAY_DIVISOR).max(MIN_REACTION_DELAY)
        } else {
            delay
        }
    }
}

impl PreparedBattle {
    pub fn initial_actors(&self) -> &[crate::Actor] {
        &self.actors
    }

    pub fn with_entry_choices(mut self, choices: Vec<EntryChoice>) -> Result<Self> {
        ensure!(
            choices.len() == self.actors.len(),
            "entry choice/actor count differs"
        );
        let mut policies = vec![None; choices.len()];
        for EntryChoice { actor, strategy } in choices {
            let i = actor.index();
            ensure!(
                i < policies.len() && policies[i].replace(strategy).is_none(),
                "invalid entry choice actor"
            );
            ensure!(
                strategy != TargetPolicy::SelfTarget || self.actors[i].side == Side::Enemy,
                "only enemies can initially target themselves"
            );
        }
        let leader = self
            .actors
            .iter()
            .position(|actor| actor.side == Side::Party)
            .context("entry needs a party leader")?;
        let mut targets: Vec<_> = self
            .actors
            .iter()
            .zip(&self.resources.actor_setup)
            .map(|(actor, setup)| {
                TargetActor::new(actor, Activity::Idle, setup.target_excluded, false, None)
            })
            .collect();
        let mut random = crate::Random::new(self.random_seed);
        // Establish the player leader first so followers observe its actual target.
        policies[leader] = Some(TargetPolicy::Nearest);
        let others = (0..policies.len()).filter(|&i| i != leader);
        for i in std::iter::once(leader).chain(others) {
            let id = ActorId(i as u8);
            let policy = policies[i].expect("one policy per actor");
            let target = crate::select_target(&targets, id, policy, &mut || random.next_u16())?
                .context("entry actor has no eligible target")?;
            targets[i].target = Some(target);
            self.targets[i] = target;
        }
        self.random_seed = random.state();
        for index in 0..self.actors.len() {
            let target = self.actors[self.targets[index].index()].position;
            let owner = &mut self.actors[index];
            face_entry_target(owner, target);
            if let Some(station) = self.resources.actor_setup[index].initial_station() {
                owner.heading = station.heading;
            }
        }
        Ok(self)
    }
}

fn face_entry_target(owner: &mut crate::Actor, target: [f32; 3]) {
    let direction = crate::distance::normalize(std::array::from_fn(|axis| {
        target[axis] - owner.position[axis]
    }));
    owner.move_and_face(direction);
    owner.reaction.direction = direction.map(|axis| -axis);
    crate::control::snap_heading(owner, direction);
}

impl Battle {
    /// Controlled fixtures submit actions explicitly while keeping actor recovery intact.
    #[cfg(feature = "test-support")]
    pub fn suppress_automatic_decisions(&mut self) {
        self.automatic_decisions_suppressed = true;
    }

    /// Give a prepared enemy neutral input while retaining its authored behavior.
    #[cfg(feature = "test-support")]
    pub fn set_fixture_neutral_control(&mut self, actor: ActorId) -> Result<()> {
        ensure!(
            matches!(
                self.phase(),
                crate::BattlePhase::Entry | crate::BattlePhase::Combat
            ) && self.actor(actor)?.side == crate::Side::Enemy,
            "neutral fixture control requires a prepared enemy"
        );
        self.actors[actor.index()].control = crate::Control::Manual;
        Ok(())
    }

    pub(crate) fn initialize_entry_state(&mut self) -> Result<()> {
        for index in 0..self.actors.len() {
            if self.prepared.actor_setup[index].enemy_decision.is_some() {
                let id = ActorId(index as u8);
                let previous = self.runtime[index].target;
                self.choose_enemy_action(id)?;
                let target = self.runtime[index].target;
                if self.entry_remaining != 0
                    && target != previous
                    && self.prepared.actor_setup[index].initial_station().is_none()
                    && !self.prepared.defense_system.as_ref().is_some_and(|group| {
                        id == group.core
                            || id == group.repair.0
                            || group.arms.iter().any(|arm| arm.actor == id)
                    })
                {
                    let position = self.actors[target.index()].position;
                    face_entry_target(&mut self.actors[index], position);
                }
            }
        }
        for (runtime, setup) in self.runtime.iter_mut().zip(&self.prepared.actor_setup) {
            let variation = setup.decision.map_or(0, |decision| decision.idle_variation);
            runtime.idle_timer = if variation == 0 {
                0
            } else {
                idle_offset(self.random.next_u16(), variation)
            };
        }
        Ok(())
    }

    pub(crate) fn advance_ai(&mut self, actor: ActorId, cues: &mut Vec<Cue>) -> Result<()> {
        let index = actor.index();
        let owner = &self.actors[index];
        if self.phase() != BattlePhase::Combat || owner.hit_stop > 0 {
            return Ok(());
        }
        let setup = &self.prepared.actor_setup[index];
        let companion = match owner.control {
            Auto if setup.companion.is_some() => true,
            Enemy if setup.enemy_decision.is_some() => false,
            _ => return Ok(()),
        };
        if !self.actor_command_ready(actor) {
            return Ok(());
        }
        #[cfg(feature = "test-support")]
        if self.automatic_decisions_suppressed {
            if companion && self.pending_technique(actor).is_some() {
                self.request_queued_technique(actor, cues)?;
            } else {
                self.maintain_ai_idle(actor);
            }
            return Ok(());
        }
        if companion && !self.actors[index].needs_landing() {
            self.advance_attack_charge(actor, cues);
        }
        if self.runtime[index].idle_timer > 0 {
            self.runtime[index].idle_timer -= 1;
            self.maintain_ai_idle(actor);
            return Ok(());
        }
        if companion {
            self.advance_companion_ai(actor, cues)
        } else {
            self.advance_enemy_ai(actor, cues)
        }
    }

    pub(crate) fn maintain_ai_idle(&mut self, actor: ActorId) {
        let index = actor.index();
        let turn_ticks = self.prepared.actor_setup[index].turn_ticks().unwrap_or(8);
        let owner = &mut self.actors[index];
        owner.movement.forward = 0.;
        if let Some(control) = &mut self.runtime[index].control
            && matches!(
                owner.movement.locomotion,
                Locomotion::Walk | Locomotion::Run
            )
        {
            owner.movement.locomotion = Locomotion::Idle;
            control.run_ticks = 0;
        }
        if !owner.movement.turning_disabled && owner.movement.hover_ready() {
            let direction = if owner.control == Auto {
                owner.movement.target_direction
            } else {
                owner.facing_direction
            };
            crate::control::face(owner, direction, 180. / f32::from(turn_ticks));
            // Idle keeps the completed turn instead of continuing an earlier movement turn.
            owner.facing_direction = crate::control::direction_from_heading(owner.heading);
        }
    }

    pub(crate) fn decision_ready(&self, actor: ActorId) -> bool {
        self.terminal.result.is_none() && self.actor_command_ready(actor)
    }

    /// The actor can accept a new command when idle and free of active work.
    pub(crate) fn actor_command_ready(&self, actor: ActorId) -> bool {
        self.actors[actor.index()].available() && self.activity(actor) == Activity::Idle
    }

    pub(crate) fn complete_ordinary_action(&mut self, actor: ActorId) -> Result<()> {
        self.actors[actor.index()].movement.direction = self.actors[actor.index()].facing_direction;
        // Finishing recovery leaves one non-ready visit before ordinary input resumes.
        if !self.begin_recovery_return(actor)? {
            self.defer_idle(actor.index());
        }
        Ok(())
    }

    pub(crate) fn decision_target(
        &mut self,
        owner: ActorId,
        policy: TargetPolicy,
    ) -> Result<Option<ActorId>> {
        self.decision_target_pool(owner, policy, false)
    }

    pub(crate) fn decision_target_pool(
        &mut self,
        owner: ActorId,
        policy: TargetPolicy,
        allies: bool,
    ) -> Result<Option<ActorId>> {
        let actors = self.target_roster();
        crate::target::select_target_pool(&actors, owner, policy, allies, &mut || {
            self.random.next_u16()
        })
    }

    pub(crate) fn set_decision_target(&mut self, owner: ActorId, target: ActorId) -> Result<()> {
        ensure!(
            target.index() < self.actors.len(),
            "invalid decision target"
        );
        self.runtime[owner.index()].set_target(target);
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn native_policy_respects_idle_delay_pause_and_control_mode() -> Result<()> {
        let mut battle = crate::companion::tests::prepared()?.finish().unwrap();
        let owner = ActorId(2);
        battle.runtime[2].idle_timer = 2;
        battle.advance_ai(owner, &mut Vec::new())?;
        assert_eq!(battle.runtime[2].idle_timer, 1);
        assert_eq!(battle.activity(ActorId(2)), crate::Activity::Idle);
        battle.actors[2].hit_stop = 1;
        battle.advance_ai(owner, &mut Vec::new())?;
        assert_eq!(battle.runtime[2].idle_timer, 1);
        battle.actors[2].hit_stop = 0;
        battle.actors[2].control = crate::Control::Manual;
        battle.advance_ai(owner, &mut Vec::new())?;
        assert_eq!(battle.runtime[2].idle_timer, 1);
        Ok(())
    }

    #[test]
    fn idle_delays_are_bounded_and_shorter_after_hit_recovery() {
        let mut definition = DecisionDefinition {
            idle_ticks: 40,
            idle_variation: 50,
        };
        assert_eq!(idle_offset(32768, definition.idle_variation), 18);
        assert_eq!(definition.idle_delay(32768, false), 58);
        definition.idle_variation = 0;
        assert_eq!(definition.idle_delay(32768, false), 40);
        definition.idle_ticks = 70_000;
        definition.idle_variation = 70_000;
        for roll in [0, u16::MAX] {
            assert!((70_000..140_000).contains(&definition.idle_delay(roll, false)));
        }
        definition.idle_ticks = u32::MAX;
        assert_eq!(definition.idle_delay(u16::MAX, false), u32::MAX);
        assert_eq!(
            definition.idle_delay(u16::MAX, true),
            u32::MAX / REACTION_DELAY_DIVISOR
        );
        definition.idle_ticks = 0;
        assert_eq!(definition.idle_delay(0, true), MIN_REACTION_DELAY);
    }
}
