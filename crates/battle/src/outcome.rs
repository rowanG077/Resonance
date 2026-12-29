//! Recognition, transition primitives and explicit terminal ownership. The game
//! authors the result timeline; recognition never destroys the live battle.
use crate::conditions::{Condition, ConditionSet};
use crate::state::ActorTask;
use crate::{ActorId, Battle, BattleFrame, BattleOutcome, BattleResult, Cue, Side};
use anyhow::{Context, Result, ensure};
use resonance_content::battle_action::EventHpHold;
use std::sync::Arc;

#[derive(Debug, Clone, Copy)]
pub(crate) struct EventBossHold {
    actor: ActorId,
    rule: EventHpHold,
    slash: i32,
    thrust: i32,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BattlePhase {
    Entry,
    Combat,
    Ending,
    Results,
    Finished,
}

/// Why the party leaves without victory rewards.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DepartureReason {
    Escape,
    ForcedEscape,
    EnemyRetreat,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TransitionKind {
    FadeOut,
    FadeIn,
    WipeOut,
}

/// Closing wipe: each screen row starts at a different horizontal offset.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TransitionWipe {
    pub offsets: Arc<[u16; 480]>,
    pub progress: u16,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TransitionFrame {
    pub color: [u8; 3],
    pub alpha: u8,
    pub wipe: Option<TransitionWipe>,
}

#[derive(Clone)]
struct Transition {
    frame: TransitionFrame,
    kind: TransitionKind,
    speed: u8,
}

#[derive(Default, Clone)]
pub(crate) struct Terminal {
    pub result: Option<BattleResult>,
    // Complete one camera update when recognizing results. Later ending updates only rebuild
    // matrices.
    pub ordinary_camera_finished: bool,
    victory_pending: bool,
    defeat_deferred: bool,
    victory_feedback: Option<u64>,
    retired: bool,
    departure: Option<DepartureReason>,
    transition: Option<Transition>,
    completion: Option<Arc<()>>,
}

impl Battle {
    /// Released attacks and recovery spells can still change the outcome
    /// during the final enemy's performance.
    pub fn victory_pending(&self) -> bool {
        self.terminal.victory_pending
    }

    fn side_unavailable(&self, side: Side) -> bool {
        self.actors.iter().any(|actor| actor.side == side)
            && !self
                .actors
                .iter()
                .any(|actor| actor.side == side && actor.available())
    }

    pub(crate) fn recheck_pending_victory(&mut self) {
        if !self.terminal.victory_pending {
            return;
        }
        if !self.side_unavailable(Side::Enemy) {
            self.enemy_presentation.continue_combat(&self.actors);
        } else if !self.side_unavailable(Side::Party) {
            return;
        }
        self.terminal.victory_pending = false;
        self.terminal.result = None;
        self.terminal.transition = None;
        self.terminal.ordinary_camera_finished = false;
        if let Some(generation) = self.terminal.victory_feedback.take() {
            self.enemy_presentation.cancel_feedback(generation);
        }
    }

    pub(crate) fn victory_results_active(&self) -> bool {
        self.terminal.retired && self.terminal.result == Some(BattleResult::Victory)
    }

    pub fn phase(&self) -> BattlePhase {
        if self.ended {
            BattlePhase::Finished
        } else if self.terminal.retired {
            BattlePhase::Results
        } else if self.terminal.result.is_some() {
            BattlePhase::Ending
        } else if self.enemy_presentation.opening() || self.entry_remaining != 0 {
            BattlePhase::Entry
        } else {
            BattlePhase::Combat
        }
    }

    /// Availability determines result eligibility independently of HP and motion completion.
    /// Check before the world update.
    pub fn recognize_result(&mut self) -> Option<BattleResult> {
        self.recheck_pending_victory();
        if self.terminal.victory_pending {
            if self.enemy_presentation.delays_departure(&self.actors) {
                return None;
            }
            self.terminal.victory_pending = false;
        }
        if self.phase() == crate::BattlePhase::Entry {
            return None;
        }
        if self.ended || self.terminal.result.is_some() {
            return self.terminal.result;
        }
        // A released spell slot alone does not postpone recognition.
        if self.target_selector_active() || self.unison.active() {
            return None;
        }
        let party_unavailable = self.side_unavailable(Side::Party);
        // A retreat that comes due while a lethal scene finishes cannot
        // overtake defeat, including on the visit that releases the scene.
        if !party_unavailable {
            self.terminal.defeat_deferred = false;
        }
        if !self.terminal.defeat_deferred
            && self.terminal.departure.is_none()
            && self.phase() == BattlePhase::Combat
            && !self.clock.paused()
            && !self.is_paused()
            && self
                .actors
                .iter()
                .zip(&self.prepared.actor_setup)
                .any(|(actor, setup)| {
                    actor.side == Side::Enemy
                        && actor.available()
                        && setup.enemy_decision.as_ref().is_some_and(|decision| {
                            matches!(decision.behavior.as_ref(),
                                Some(crate::EnemyBehavior::Retreat { hp_percent, after_ticks })
                                if actor.hp_percent() <= i16::from(*hp_percent)
                                    || self.ledger.elapsed_ticks >= *after_ticks)
                        })
                })
        {
            self.terminal.departure = Some(DepartureReason::EnemyRetreat);
        }
        let result = if matches!(
            self.terminal.departure,
            Some(DepartureReason::ForcedEscape | DepartureReason::EnemyRetreat)
        ) {
            Some(BattleResult::Escaped)
        } else if party_unavailable {
            // Let a lethal martial scene finish before playing the victory cues.
            if self
                .action_scenes
                .iter()
                .any(|scene| self.actors[scene.owner.index()].side == Side::Enemy)
            {
                self.terminal.defeat_deferred = true;
                return None;
            }
            Some(BattleResult::Defeat)
        } else if self.side_unavailable(Side::Enemy) {
            Some(BattleResult::Victory)
        } else if self.terminal.departure == Some(DepartureReason::Escape) {
            Some(BattleResult::Escaped)
        } else {
            None
        };
        if matches!(result, Some(BattleResult::Defeat | BattleResult::Escaped))
            && self.enemy_presentation.delays_departure(&self.actors)
        {
            return None;
        }
        self.terminal.result = result;
        if self.terminal.result.is_some() {
            self.enemy_conversations
                .finish(&mut self.actors, &mut self.pending_cues);
            // Idle actors stop when combat ends; AI no longer owns their movement.
            for (actor, runtime) in self.actors.iter_mut().zip(&self.runtime) {
                if actor.available()
                    && matches!(runtime.task(), ActorTask::None)
                    && !actor.guard.active
                    && actor.guard.recovery == 0
                {
                    actor.movement.forward = 0.;
                    actor.movement.locomotion = crate::Locomotion::Idle;
                }
            }
        }
        if self.terminal.result == Some(BattleResult::Escaped) {
            self.enter_escape();
        }
        if self.terminal.result == Some(BattleResult::Victory) {
            self.terminal.victory_pending = self.enemy_presentation.delays_departure(&self.actors);
            if self.victory_animation_finished() {
                self.terminal.victory_feedback = Some(self.enemy_presentation.victory());
            }
        }
        self.terminal
            .result
            .filter(|_| !self.terminal.victory_pending)
    }

    /// Each survivor finishes its own action and returns to idle before celebrating.
    pub(crate) fn advance_enemy_victory(&mut self, actor: ActorId, cues: &mut Vec<Cue>) {
        if self.terminal.result != Some(BattleResult::Defeat)
            || self.actors[actor.index()].side != Side::Enemy
            || self.actors[actor.index()].hit_stop != 0
            || !self.actor_command_ready(actor)
            || self
                .models
                .as_ref()
                .is_some_and(|models| models.waiting_for_idle_pose(actor))
        {
            return;
        }
        let setup = &mut self.prepared.actor_setup[actor.index()];
        let motion = setup.enemy_victory_motion.take();
        if let Some(sound) = setup.enemy_victory_voice.take() {
            cues.push(self.voice_cue(actor, sound, crate::VoicePriority::Announcement, None));
        }
        self.request_pose(
            actor,
            motion,
            crate::Pose {
                blend: 8,
                ..Default::default()
            },
        );
    }

    /// Called after Escape succeeds.
    pub fn recognize_escape(&mut self, forced: bool) -> Result<()> {
        ensure!(
            self.phase() == BattlePhase::Combat,
            "battle is already ending"
        );
        self.terminal.departure = Some(if forced {
            DepartureReason::ForcedEscape
        } else {
            DepartureReason::Escape
        });
        Ok(())
    }

    pub fn forced_escape(&self) -> bool {
        self.terminal.departure == Some(DepartureReason::ForcedEscape)
    }

    pub fn departure_reason(&self) -> Option<DepartureReason> {
        self.terminal.departure
    }

    /// Some enemies retain a complete defeat performance before the victory wash.
    pub fn victory_animation_finished(&self) -> bool {
        self.prepared
            .actor_setup
            .iter()
            .enumerate()
            .filter(|(index, setup)| {
                setup.wait_for_defeat_animation && self.actors[*index].side == Side::Enemy
            })
            .all(|(index, _)| {
                self.models
                    .as_ref()
                    .and_then(|models| models.main_motion_observation(ActorId(index as u8)))
                    .is_none_or(|motion| motion.finished)
            })
    }

    /// The white cover pauses for the final enemy's performance. Results take
    /// ownership on the update following the first fully covered frame.
    pub fn advance_victory_fade(&mut self) -> Result<bool> {
        if self.terminal.result != Some(BattleResult::Victory)
            || self.enemy_presentation.holding()
            || !self.victory_animation_finished()
        {
            return Ok(false);
        }
        if self.terminal.victory_feedback.is_none() {
            self.terminal.victory_feedback = Some(self.enemy_presentation.victory());
        }
        Ok(self.advance_transition()? && !self.terminal.victory_pending)
    }

    /// Retire released combat work and its surviving command owners before
    /// staging the party. Current poses, velocities and voices continue.
    pub fn retire_combat(&mut self) -> Result<Vec<Cue>> {
        ensure!(
            self.phase() == BattlePhase::Ending && !self.terminal.victory_pending,
            "combat retirement is not pending"
        );
        let mut cues = Vec::new();
        if self.terminal.result == Some(BattleResult::Victory) {
            self.grant_finisher_techniques(&mut cues)?;
            for index in 0..self.actors.len() {
                if matches!(
                    self.runtime[index].task(),
                    ActorTask::Action { .. } | ActorTask::Item(_)
                ) {
                    self.interrupt_actor(ActorId(index as u8), &mut cues);
                }
            }
        }
        for (action, _) in std::mem::take(&mut self.volleys) {
            cues.push(Cue::Interrupted { action });
        }
        self.action_scenes.clear();
        self.projectiles.clear();
        self.retire_weapon_flights();
        cues.push(Cue::CombatRetired);
        self.terminal.retired = true;
        self.terminal.ordinary_camera_finished = true;
        Ok(cues)
    }

    /// Hide enemies after title awards regardless of death fade. Their ordinary lifecycle
    /// continues until cleanup.
    pub fn hide_result_enemies(&mut self) -> Result<()> {
        ensure!(
            self.phase() == BattlePhase::Results,
            "enemy result hiding outside results"
        );
        for (index, actor) in self.actors.iter_mut().enumerate() {
            if actor.side == Side::Enemy {
                actor.availability = crate::ActorAvailability::Dead;
                self.model_requests.push(crate::ModelRequest::Result {
                    actor: ActorId(index as u8),
                    visible: false,
                });
            }
        }
        Ok(())
    }

    /// Replace party combat controls with result controls. Select pose before normalizing
    /// availability; preserve zero HP and petrification.
    pub fn reset_result_actor(&mut self, id: ActorId) -> Result<Vec<Cue>> {
        ensure!(
            self.phase() == BattlePhase::Results,
            "actor reset outside results"
        );
        ensure!(
            self.actor(id)?.side == Side::Party,
            "result reset needs a party actor"
        );
        let index = id.index();
        // End Hourglass without changing its screen transition.
        self.clear_hourglass();
        let mut cues = Vec::new();
        self.interrupt_actor(id, &mut cues);
        self.runtime[index].companion_policy = None;
        self.runtime[index].control = None;
        self.weapon_flights.retain(|&(owner, _), _| owner != id);
        let actor = &mut self.actors[index];
        actor.conditions.clear_stat_changes();
        actor.position[1] = 0.;
        actor.hit_stop = 0;
        actor.movement = crate::Movement::default();
        actor.guard.active = false;
        if actor.availability != crate::ActorAvailability::Petrified {
            actor.availability = crate::ActorAvailability::Active;
        }
        self.model_requests.push(crate::ModelRequest::Result {
            actor: id,
            visible: true,
        });

        Ok(cues)
    }

    /// Hide the selected Colette leader’s weapons after restoring result actors. Retain
    /// attachments and playback.
    pub fn hide_result_weapons(&mut self, id: ActorId) -> Result<()> {
        ensure!(
            self.phase() == BattlePhase::Results,
            "weapon visibility outside results"
        );
        ensure!(
            self.actor(id)?.side == Side::Party,
            "result weapons need a party actor"
        );
        self.model_requests
            .push(crate::ModelRequest::PrimaryWeapons {
                actor: id,
                visible: false,
            });
        Ok(())
    }

    /// Reload prepared party state without replacing its result animation or controller; support
    /// KO and petrification.
    #[allow(clippy::too_many_arguments)]
    pub fn refresh_result_member(
        &mut self,
        id: ActorId,
        hp: i32,
        max_hp: i32,
        tp: u16,
        max_tp: u16,
        overlimit: crate::OverLimit,
        petrified: bool,
        layers: crate::conditions::Layers,
    ) -> Result<()> {
        ensure!(
            self.phase() == BattlePhase::Results && self.actor(id)?.side == Side::Party,
            "member refresh outside party results"
        );
        let mut conditions = self.actor(id)?.conditions.clone();
        conditions.reload_layers(layers);
        self.refresh_result_member_conditions(
            id, hp, max_hp, tp, max_tp, overlimit, petrified, conditions,
        )
    }

    /// Publish a fully prepared result reload without entering combat cure or
    /// recovery controllers. Callers prepare every recipient before spending.
    #[allow(clippy::too_many_arguments)]
    pub fn refresh_result_member_conditions(
        &mut self,
        id: ActorId,
        hp: i32,
        max_hp: i32,
        tp: u16,
        max_tp: u16,
        overlimit: crate::OverLimit,
        petrified: bool,
        conditions: crate::conditions::Conditions,
    ) -> Result<()> {
        ensure!(
            self.phase() == BattlePhase::Results && self.actor(id)?.side == Side::Party,
            "member refresh outside party results"
        );
        self.set_actor_vitals(id, hp, max_hp, tp, max_tp)?;
        let actor = &mut self.actors[id.index()];
        actor.conditions = conditions;
        if !actor
            .conditions
            .effective()
            .intersects(ConditionSet::of(&[Condition::Quartz, Condition::Enchanted]))
        {
            actor.elements.enchantment = None;
        }
        actor.overlimit = overlimit;
        actor.availability = if actor.availability == crate::ActorAvailability::Absent {
            crate::ActorAvailability::Absent
        } else if hp == 0 {
            crate::ActorAvailability::Dead
        } else if petrified {
            crate::ActorAvailability::Petrified
        } else {
            crate::ActorAvailability::Active
        };

        Ok(())
    }

    /// Apply the event's stat penalty once and enforce the HP floor even while paused.
    pub fn hold_event_boss_hp(&mut self, request: Option<(ActorId, EventHpHold)>) -> Result<()> {
        ensure!(!self.ended, "event health hold after battle completion");
        if self.event_boss.map(|hold| (hold.actor, hold.rule)) != request {
            if let Some((id, rule)) = request {
                let actor = self.actor(id)?;
                ensure!(
                    actor.side == crate::Side::Enemy
                        && (1..=100).contains(&rule.hp_floor_percent)
                        && rule.attack_reduction_percent <= 100,
                    "invalid event health hold actor"
                );
            }
            if let Some(hold) = self.event_boss.take() {
                let stats = &mut self.actors[hold.actor.index()].equipment.stats;
                stats.slash = hold.slash;
                stats.thrust = hold.thrust;
            }
            if let Some((actor, rule)) = request {
                let stats = &mut self.actors[actor.index()].equipment.stats;
                self.event_boss = Some(EventBossHold {
                    actor,
                    rule,
                    slash: stats.slash,
                    thrust: stats.thrust,
                });
                for stat in [&mut stats.slash, &mut stats.thrust] {
                    *stat -= (i64::from(*stat) * i64::from(rule.attack_reduction_percent))
                        .div_euclid(100) as i32;
                }
            }
        }
        if let Some((actor, _)) = request {
            self.restore_event_boss_hp(actor);
        }
        Ok(())
    }

    pub(crate) fn restore_event_boss_hp(&mut self, actor: ActorId) -> bool {
        let Some(hold) = self.event_boss.filter(|hold| hold.actor == actor) else {
            return false;
        };
        let actor = &mut self.actors[actor.index()];
        let floor = i64::from(actor.equipment.max_hp) * i64::from(hold.rule.hp_floor_percent) / 100;
        actor.hp = actor.hp.max((floor as i32).max(1));
        true
    }

    pub fn set_actor_vitals(
        &mut self,
        actor: ActorId,
        hp: i32,
        maximum_hp: i32,
        tp: u16,
        maximum_tp: u16,
    ) -> Result<()> {
        ensure!(
            !self.ended && maximum_hp > 0 && (0..=maximum_hp).contains(&hp) && tp <= maximum_tp,
            "invalid result vitals"
        );
        let actor = self
            .actors
            .get_mut(actor.index())
            .context("unknown result actor")?;
        actor.hp = hp;
        actor.equipment.max_hp = maximum_hp;
        actor.tp = tp;
        actor.equipment.max_tp = maximum_tp;
        Ok(())
    }

    /// Start a screen transition. A closing wipe draws one random offset per row.
    pub fn begin_transition(
        &mut self,
        kind: TransitionKind,
        color: [u8; 3],
        speed: u8,
    ) -> Result<()> {
        ensure!(!self.ended && speed != 0, "invalid battle transition");
        let wipe = (kind == TransitionKind::WipeOut).then(|| TransitionWipe {
            offsets: Arc::new(std::array::from_fn(|_| self.random.next_u16() % 640)),
            progress: 0,
        });
        self.terminal.transition = Some(Transition {
            frame: TransitionFrame {
                color,
                alpha: if kind == TransitionKind::FadeIn {
                    255
                } else {
                    0
                },
                wipe,
            },
            kind,
            speed,
        });
        Ok(())
    }

    /// Advance the screen transition, reporting when its owner may continue.
    pub fn advance_transition(&mut self) -> Result<bool> {
        let transition = self
            .terminal
            .transition
            .as_mut()
            .context("no battle transition")?;
        match transition.kind {
            TransitionKind::FadeIn => {
                let complete = transition.frame.alpha == 0;
                transition.frame.alpha = transition.frame.alpha.saturating_sub(transition.speed);
                Ok(complete)
            }
            TransitionKind::FadeOut | TransitionKind::WipeOut => {
                let complete = transition.frame.alpha == 255;
                transition.frame.alpha = transition.frame.alpha.saturating_add(transition.speed);
                if let Some(wipe) = &mut transition.frame.wipe {
                    wipe.progress = wipe.progress.saturating_add(16);
                }
                Ok(complete)
            }
        }
    }

    pub fn transition(&self) -> Option<&TransitionFrame> {
        self.terminal
            .transition
            .as_ref()
            .map(|transition| &transition.frame)
    }

    /// Retire live task and weapon ownership before issuing the completed result.
    pub fn finish_result(&mut self) -> Result<BattleFrame> {
        ensure!(!self.ended, "battle outcome was already consumed");
        ensure!(!self.terminal.victory_pending, "victory is still pending");
        let result = self
            .terminal
            .result
            .context("battle has no recognized result")?;
        self.invalidate();
        let completion = Arc::new(());
        self.terminal.completion = Some(completion.clone());
        let mut frame = self.publish(Vec::new());
        frame.outcome = Some(BattleOutcome { result, completion });
        Ok(frame)
    }

    pub fn owns_outcome(&self, outcome: &BattleOutcome) -> bool {
        self.ended
            && self.terminal.result == Some(outcome.result)
            && self
                .terminal
                .completion
                .as_ref()
                .is_some_and(|completion| Arc::ptr_eq(completion, &outcome.completion))
    }

    /// Stop active work and invalidate any outcome. A successful finish issues
    /// its completion only after this cleanup; a failed update stays terminal.
    pub fn invalidate(&mut self) {
        self.summon_entry = Default::default();
        self.terminal.completion = None;
        self.items.pending = None;
        self.pending_cues.clear();
        self.volleys.clear();
        self.projectiles.clear();
        self.retire_weapon_flights();
        for index in 0..self.runtime.len() {
            self.set_task(index, ActorTask::None);
        }
        self.timed_hold = None;
        self.ended = true;
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::tests::{actor, prepared};

    #[test]
    fn victory_waits_only_for_an_authored_defeat_performance() -> Result<()> {
        use crate::{
            ActorAvailability, ActorSetup, BattleClock, BattleInput, Models, PreparedBattle,
        };
        let mut enemy = actor(Side::Enemy);
        enemy.hp = 0;
        enemy.availability = ActorAvailability::Dead;
        let mut battle = PreparedBattle::new(
            vec![
                (actor(Side::Party), ActorSetup::default()),
                (
                    enemy.clone(),
                    ActorSetup {
                        wait_for_defeat_animation: true,
                        ..Default::default()
                    },
                ),
                (enemy, ActorSetup::default()),
            ],
            Default::default(),
            1,
        )?
        .finish()?;
        let model = |resource, duration| {
            let mut definition =
                crate::tests::model_definition(resource, [(0, 100.), (1, duration)]);
            definition.reactions.defeated = Some(1);
            Some(Arc::new(definition))
        };
        battle.set_models(Models::new(
            battle.actors(),
            vec![None, model(1, 3.), model(2, 100.)],
            Default::default(),
            resonance_content::diagnostics::Diagnostics::new(true),
        )?);
        assert_eq!(battle.recognize_result(), Some(BattleResult::Victory));
        assert!(!battle.victory_animation_finished());
        battle.begin_transition(TransitionKind::FadeOut, [255; 3], 6)?;
        for _ in 0..40 {
            let mut frame = battle.step(BattleInput::default())?;
            battle.advance_models(&mut frame, BattleClock::Running, true)?;
            if battle.victory_animation_finished() {
                let models = battle.models().unwrap();
                let defeated = models.main_motion_observation(ActorId(1)).unwrap();
                assert_eq!(defeated.clip, 1);
                assert!(defeated.finished);
                assert!(!models.main_motion_observation(ActorId(2)).unwrap().finished);
                assert!(!battle.advance_victory_fade()?);
                assert_eq!(battle.transition().unwrap().alpha, 6);
                assert!(
                    battle
                        .snapshot()
                        .enemy_presentation
                        .unwrap()
                        .feedback
                        .is_some()
                );
                return Ok(());
            }
            assert!(!battle.advance_victory_fade()?);
            assert_eq!(battle.transition().unwrap().alpha, 0);
            assert!(battle.snapshot().enemy_presentation.is_none());
        }
        anyhow::bail!("authored defeat performance did not finish")
    }

    #[test]
    fn surviving_enemies_celebrate_once_as_each_returns_to_idle() -> Result<()> {
        use crate::tests::{
            action, assign_action, attack_mut, model_definition, models, prepare_actors,
        };
        use crate::{ActionRequest, Activity, AttackPose, BattleClock, MotionBinding, Sound};

        let party = ActorId(0);
        let boss = ActorId(1);
        let ally = ActorId(2);
        let fallen = ActorId(3);
        let line = Sound::Stream(41);
        let mut prepared = prepare_actors(
            [Side::Party, Side::Enemy, Side::Enemy, Side::Enemy]
                .map(actor)
                .into(),
            1,
        );
        let mut body = model_definition(1, [(0, 60.), (12, 12.), (27, 8.)]);
        body.idle_motions[0] = Some(0);
        let motion = |clip| MotionBinding {
            model: body.resource,
            clip,
        };
        let mut strike = action(3);
        attack_mut(&mut strike).opening = Some(AttackPose {
            motion: motion(12),
            start: 0.,
            end: None,
            repeat: false,
            rate: 0.5,
            blend: 0,
        });
        let attack = prepared.resources.actions.insert(strike);
        assign_action(&mut prepared, boss.index(), attack);
        for setup in &mut prepared.resources.actor_setup[1..] {
            setup.enemy_victory_voice = Some(line);
        }
        prepared.resources.actor_setup[boss.index()].enemy_victory_motion = Some(motion(27));
        let mut battle = prepared.finish()?;
        let voice_only = model_definition(2, [(8, 60.)]);
        battle.set_models(models(
            battle.actors(),
            [None, Some(body.into()), Some(voice_only.into()), None],
        )?);
        let command = ActionRequest {
            actor: boss,
            action: attack,
            target: party,
        };
        let mut poses = Vec::new();
        let mut lines = Vec::new();
        let mut step = |battle: &mut Battle, input| -> Result<()> {
            let mut frame = battle.step(input)?;
            battle.advance_models(&mut frame, BattleClock::Running, true)?;
            let clip = frame.models[0].clip;
            if poses.last().is_none_or(|&(_, last)| clip != last) {
                poses.push((frame.update, clip));
            }
            for cue in frame.cues {
                if let Cue::Voice {
                    actor,
                    sound,
                    priority,
                    centered,
                    ..
                } = cue
                {
                    assert_eq!(
                        (sound, priority, centered),
                        (line, crate::VoicePriority::Announcement, false)
                    );
                    lines.push((frame.update, actor));
                }
            }
            Ok(())
        };
        step(&mut battle, command.into())?;
        assert_eq!(battle.recognize_result(), None);
        assert_eq!(battle.activity(boss), Activity::Action);

        for victim in [party, fallen] {
            battle.actors[victim.index()].hp = 0;
            battle.enter_death(victim, &mut Vec::new());
        }
        assert_eq!(battle.recognize_result(), Some(BattleResult::Defeat));
        for _ in 0..80 {
            step(&mut battle, Default::default())?;
        }
        let [(opening, 12), (idle, 0), (victory, 27), (_, 0)] = poses[..] else {
            panic!("unexpected boss poses {poses:?}");
        };
        assert_eq!(victory, idle + 1);
        assert_eq!(lines, [(opening + 1, ally), (victory, boss)]);
        Ok(())
    }

    #[test]
    fn enemy_retreat_uses_health_or_elapsed_time_and_waits_while_paused() -> Result<()> {
        use crate::{ActionKey, ActionRequest, BattleInput, EnemyBehavior, PreparedBattle};

        for (maximum, hp, retreats) in [
            (40_000, 20_400, false),
            (40_000, 20_399, true),
            (80_000, 20_400, true),
        ] {
            let mut enemy = actor(Side::Enemy);
            enemy.hp = maximum;
            enemy.equipment.max_hp = maximum;
            let mut prepared = PreparedBattle::new(
                vec![
                    (actor(Side::Party), Default::default()),
                    (enemy, Default::default()),
                ],
                vec![crate::tests::cast(80, 0)].into(),
                1,
            )?;
            crate::tests::assign_action(&mut prepared, 1, ActionKey(0));
            prepared.resources.actor_setup[1]
                .enemy_decision
                .as_mut()
                .unwrap()
                .behavior = Some(EnemyBehavior::Retreat {
                hp_percent: 50,
                after_ticks: 3600,
            });
            let mut battle = prepared.with_entry().finish()?;
            for _ in 0..crate::prepare::ENTRY_RESUME_UPDATE {
                battle.step(BattleInput::default())?;
            }
            assert_eq!(
                battle.ledger.elapsed_ticks,
                u32::from(crate::prepare::ENTRY_RESUME_UPDATE)
            );
            assert!(battle.ledger.combat_ticks < battle.ledger.elapsed_ticks);
            battle.step(BattleInput::from(ActionRequest {
                actor: ActorId(1),
                action: ActionKey(0),
                target: ActorId(0),
            }))?;
            assert!(battle.casting_remaining(ActorId(1)).is_some());
            battle.actors[1].hp = hp;
            battle.step(BattleInput {
                paused: true,
                ..Default::default()
            })?;
            assert_eq!(battle.recognize_result(), None);
            assert!(battle.casting_remaining(ActorId(1)).is_some());

            let party_hp = battle.actors[0].hp;
            let combat_ticks = battle.ledger().combat_ticks;
            battle.step(BattleInput::default())?;
            assert_eq!(
                battle.recognize_result(),
                retreats.then_some(BattleResult::Escaped)
            );
            assert_eq!(
                battle.departure_reason(),
                retreats.then_some(DepartureReason::EnemyRetreat)
            );
            assert_eq!(battle.casting_remaining(ActorId(1)).is_none(), retreats);
            assert_eq!(battle.actors[0].hp, party_hp);
            assert_eq!(
                battle.ledger().combat_ticks,
                combat_ticks + u32::from(!retreats)
            );
            assert!(battle.ledger().ordinary_escape.is_none());
            assert!(!battle.forced_escape());

            if !retreats {
                battle.ledger.elapsed_ticks = 3599;
                assert_eq!(battle.recognize_result(), None);
                battle.step(BattleInput {
                    paused: true,
                    ..Default::default()
                })?;
                assert_eq!(battle.ledger.elapsed_ticks, 3599);
                assert_eq!(battle.recognize_result(), None);
                battle.step(BattleInput::default())?;
                assert_eq!(battle.ledger.elapsed_ticks, 3600);
                assert_eq!(battle.recognize_result(), Some(BattleResult::Escaped));
                assert_eq!(
                    battle.departure_reason(),
                    Some(DepartureReason::EnemyRetreat)
                );
                assert_eq!(battle.phase(), BattlePhase::Ending);
                assert!(battle.casting_remaining(ActorId(1)).is_some());
                let combat_ticks = battle.ledger.combat_ticks;
                battle.step(BattleInput::default())?;
                assert!(battle.casting_remaining(ActorId(1)).is_none());
                assert_eq!(battle.ledger.combat_ticks, combat_ticks);
                assert_eq!(battle.actors[0].hp, party_hp);
                assert!(battle.ledger.ordinary_escape.is_none());
            }
        }
        Ok(())
    }

    #[test]
    fn victory_party_reset_expires_combat_stat_changes() -> Result<()> {
        use crate::conditions::{Condition::*, Layers};
        let mut battle = prepared(vec![actor(Side::Party)], 0).finish()?;
        let id = ActorId(0);
        battle.actors[0].conditions.reload_layers(Layers {
            base: ConditionSet::of(&[Curse, AttackUp, DefenseDown]),
            equipment_overlay: AccuracyUp.into(),
            ..Default::default()
        });
        battle.terminal.result = Some(BattleResult::Victory);
        assert!(!battle.snapshot().victory_results_active);
        battle.retire_combat()?;
        assert!(battle.snapshot().victory_results_active);
        assert!(
            battle.actors[0]
                .conditions
                .effective()
                .contains(DefenseDown)
        );
        battle.reset_result_actor(id)?;
        assert_eq!(battle.actors[0].conditions.base(), Curse.into());
        assert!(battle.actors[0].conditions.effective().contains(AccuracyUp));
        Ok(())
    }

    #[test]
    fn cooking_member_reload_preserves_movement_and_restores_availability() {
        let mut battle = prepared(vec![actor(Side::Party)], 0).finish().unwrap();
        assert!(
            battle
                .refresh_result_member(
                    ActorId(0),
                    50,
                    100,
                    10,
                    20,
                    crate::OverLimit::new(50).unwrap(),
                    false,
                    Default::default(),
                )
                .is_err()
        );
        battle.recognize_escape(true).unwrap();
        battle.recognize_result().unwrap();
        battle.retire_combat().unwrap();
        let movement = battle.actors[0].movement;
        for (hp, petrified, expected) in [
            (50, false, crate::ActorAvailability::Active),
            (50, true, crate::ActorAvailability::Petrified),
            (0, true, crate::ActorAvailability::Dead),
        ] {
            battle.actors[0].availability = crate::ActorAvailability::Dead;
            battle
                .refresh_result_member(
                    ActorId(0),
                    hp,
                    100,
                    10,
                    20,
                    crate::OverLimit::new(70).unwrap(),
                    petrified,
                    Default::default(),
                )
                .unwrap();
            let actor = &battle.actors[0];
            assert_eq!(actor.availability, expected);
            assert_eq!(actor.movement, movement);
            assert_eq!(actor.overlimit.charge(), 70);
            assert!(!actor.overlimit.is_active());
        }
    }
}
