//! Recognition, transition primitives and explicit terminal ownership. The game
//! authors the result timeline; recognition never destroys the live battle.
use crate::conditions::{Condition, ConditionSet};
use crate::{
    ActorId, Battle, BattleFrame, BattleOutcome, BattleResult, Cue, ModelRequest, MotionBinding,
    Pose, Side,
};
use anyhow::{Context, Result, ensure};
use resonance_content::battle_action::EventHpHold;
use resonance_content::requirements;
use std::sync::Arc;

#[derive(Debug, Clone, Copy)]
pub(crate) struct EventBossHold {
    actor: ActorId,
    rule: EventHpHold,
    slash: i32,
    thrust: i32,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "snake_case")]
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
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize)]
pub struct TransitionWipe {
    pub offsets: Arc<[u16]>,
    pub progress: u16,
}

#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize)]
pub struct TransitionFrame {
    pub color: [u8; 3],
    pub alpha: u8,
    pub wipe: Option<TransitionWipe>,
}

#[derive(Clone)]
struct Transition {
    frame: TransitionFrame,
    /// Signed alpha increment. The wipe advances on the same clock as fade-out.
    step: i16,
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
        let mut team = self
            .actors
            .iter()
            .filter(|actor| actor.side == side)
            .peekable();
        team.peek().is_some() && team.all(|actor| !actor.available())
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
        match self.phase() {
            BattlePhase::Entry => return None,
            BattlePhase::Combat => {}
            _ => return self.terminal.result,
        }
        // A released spell slot alone does not postpone recognition.
        if self.target_selector_active() || self.unison.active() {
            return None;
        }
        let party_unavailable = self.side_unavailable(Side::Party);
        let lethal_scene = party_unavailable
            && self
                .action_scenes
                .iter()
                .any(|scene| self.actors[scene.owner].side == Side::Enemy);
        // Suppress automatic retreat from the lethal hit through scene release.
        // A revival restores the ordinary retreat rules.
        self.terminal.defeat_deferred =
            lethal_scene || (party_unavailable && self.terminal.defeat_deferred);
        if !self.terminal.defeat_deferred
            && self.terminal.departure.is_none()
            && !self.clock.paused()
            && !self.is_paused()
            && self.actor_ids().any(|id| {
                let actor = &self.actors[id];
                let policy = self.prepared.actor_setup[id].enemy_decision.as_ref();
                actor.side == Side::Enemy
                    && actor.available()
                    && matches!(policy.and_then(|row| row.behavior.as_ref()),
                        Some(crate::EnemyBehavior::Retreat { hp_percent, after_ticks })
                        if actor.hp_percent() <= i16::from(*hp_percent)
                            || self.ledger.elapsed_ticks >= *after_ticks)
            })
        {
            self.terminal.departure = Some(DepartureReason::EnemyRetreat);
        }
        use BattleResult::*;
        let result = match self.terminal.departure {
            Some(DepartureReason::ForcedEscape | DepartureReason::EnemyRetreat) => Escaped,
            _ if lethal_scene => return None,
            _ if party_unavailable => Defeat,
            _ if self.side_unavailable(Side::Enemy) => Victory,
            Some(DepartureReason::Escape) => Escaped,
            None => return None,
        };
        let delayed = self.enemy_presentation.delays_departure(&self.actors);
        if delayed && result != Victory {
            return None;
        }
        self.terminal.result = Some(result);
        self.enemy_conversations
            .finish(&mut self.actors, &mut self.pending_cues);
        // Idle actors stop when combat ends; AI no longer owns their movement.
        for id in self.actor_ids() {
            if self.actor_command_ready(id) {
                let movement = &mut self.actors[id].movement;
                movement.forward = 0.;
                movement.locomotion = crate::Locomotion::Idle;
            }
        }
        match result {
            Escaped => self.enter_escape(),
            Victory => {
                self.terminal.victory_pending = delayed;
                if self.victory_animation_finished() {
                    self.terminal.victory_feedback = Some(self.enemy_presentation.victory());
                }
            }
            Defeat => {}
        }
        (!self.terminal.victory_pending).then_some(result)
    }

    /// Each survivor finishes its own action and returns to idle before celebrating.
    pub(crate) fn advance_enemy_victory(&mut self, actor: ActorId, cues: &mut Vec<Cue>) {
        if self.terminal.result != Some(BattleResult::Defeat)
            || self.actors[actor].side != Side::Enemy
            || self.actors[actor].hit_stop != 0
            || !self.actor_command_ready(actor)
            || self
                .models
                .as_ref()
                .is_some_and(|models| models.waiting_for_idle_pose(actor))
        {
            return;
        }
        let setup = &mut self.prepared.actor_setup[actor];
        let motion = setup.enemy_victory_motion.take();
        if let Some(sound) = setup.enemy_victory_voice.take() {
            cues.push(self.voice_cue(actor, sound, crate::VoicePriority::Announcement, None));
        }
        self.request_pose(actor, motion, Pose::new(0., 0.5, false, 8));
    }

    /// Called after Escape succeeds.
    pub fn recognize_escape(&mut self, forced: bool) -> Result<()> {
        requirements!("battle is already ending" => self.phase() == BattlePhase::Combat);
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
        self.actor_ids().all(|actor| {
            self.actors[actor].side != Side::Enemy
                || !self.prepared.actor_setup[actor].wait_for_defeat_animation
                || self
                    .models
                    .as_ref()
                    .and_then(|models| models.main_motion_observation(actor))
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
        requirements!("combat retirement is not pending" =>
            self.phase() == BattlePhase::Ending, !self.terminal.victory_pending
        );
        let mut cues = Vec::new();
        if self.terminal.result == Some(BattleResult::Victory) {
            self.grant_finisher_techniques(&mut cues)?;
            for id in self.actor_ids() {
                if self.runtime[id].task().handle().is_some() {
                    self.interrupt_actor(id, &mut cues);
                }
            }
        }
        self.action_scenes.clear();
        self.retire_releases(Some(&mut cues));
        cues.push(Cue::CombatRetired);
        self.terminal.retired = true;
        self.terminal.ordinary_camera_finished = true;
        Ok(cues)
    }

    /// Hide enemies after title awards regardless of death fade. Their ordinary lifecycle
    /// continues until cleanup.
    pub fn hide_result_enemies(&mut self) -> Result<()> {
        requirements!("enemy result hiding outside results" =>
            self.phase() == BattlePhase::Results
        );
        for (index, actor) in self.actors.iter_mut().enumerate() {
            if actor.side == Side::Enemy {
                actor.availability = crate::ActorAvailability::Dead;
                self.model_requests.push(ModelRequest::Result {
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
        self.result_actor(id, "actor reset", "result reset needs a party actor")?;
        // End Hourglass without changing its screen transition.
        self.clear_hourglass();
        let mut cues = Vec::new();
        self.interrupt_actor(id, &mut cues);
        self.runtime[id].companion_policy = None;
        self.runtime[id].control = None;
        self.weapon_flights.retain(|&(owner, _), _| owner != id);
        let actor = &mut self.actors[id];
        actor.conditions.clear_stat_changes();
        actor.position[1] = 0.;
        actor.hit_stop = 0;
        actor.movement = crate::Movement::default();
        actor.guard.active = false;
        if actor.availability != crate::ActorAvailability::Petrified {
            actor.availability = crate::ActorAvailability::Active;
        }
        self.model_requests.push(ModelRequest::Result {
            actor: id,
            visible: true,
        });

        Ok(cues)
    }

    /// Hide the selected Colette leader’s weapons after restoring result actors. Retain
    /// attachments and playback.
    pub fn hide_result_weapons(&mut self, id: ActorId) -> Result<()> {
        self.result_actor(id, "weapon visibility", "result weapons need a party actor")?;
        self.model_requests.push(ModelRequest::PrimaryWeapons {
            actor: id,
            visible: false,
        });
        Ok(())
    }

    fn result_actor(&self, id: ActorId, operation: &str, wrong_side: &str) -> Result<()> {
        requirements! {
            "{operation} outside results" => self.phase() == BattlePhase::Results;
            "{wrong_side}" => self.actor(id)?.side == Side::Party;
        }
        Ok(())
    }

    /// Play a celebration once; the model holds its final pose independently of results.
    pub fn play_victory_pose(&mut self, actor: ActorId, motion: MotionBinding) -> Result<()> {
        self.set_result_posture(actor, None, [0; 4])?;
        self.request_pose(actor, Some(motion), Pose::new(0., 0.5, false, 12));
        Ok(())
    }

    /// Apply an authored result pose without resetting the current expression.
    pub fn play_result_pose(
        &mut self,
        actor: ActorId,
        motion: MotionBinding,
        pose: Pose,
    ) -> Result<()> {
        self.result_actor(actor, "result pose", "result pose needs a party actor")?;
        self.request_pose(actor, Some(motion), pose);
        Ok(())
    }

    /// Petrified actors can change expression without replacing their frozen pose.
    pub fn set_result_posture(
        &mut self,
        actor: ActorId,
        motion: Option<MotionBinding>,
        expression: [u8; 4],
    ) -> Result<()> {
        self.result_actor(
            actor,
            "result posture",
            "result posture needs a party actor",
        )?;
        self.model_requests.push(ModelRequest::Expression {
            actor,
            layers: expression,
        });
        self.request_pose(actor, motion, Pose::new(0., 0.5, true, 0));
        Ok(())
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
        requirements!("member refresh outside party results" =>
            self.phase() == BattlePhase::Results, self.actor(id)?.side == Side::Party
        );
        self.set_actor_vitals(id, hp, max_hp, tp, max_tp)?;
        let actor = &mut self.actors[id];
        actor.conditions = conditions;
        if !actor
            .conditions
            .effective()
            .intersects(ConditionSet::of(&[Condition::Quartz, Condition::Enchanted]))
        {
            actor.elements.enchantment = None;
        }
        actor.overlimit = overlimit;
        if actor.availability != crate::ActorAvailability::Absent {
            actor.restore_availability(petrified);
        }
        Ok(())
    }

    /// Apply the event's stat penalty once and enforce the HP floor even while paused.
    pub fn hold_event_boss_hp(&mut self, request: Option<(ActorId, EventHpHold)>) -> Result<()> {
        ensure!(!self.ended, "event health hold after battle completion");
        if self.event_boss.map(|hold| (hold.actor, hold.rule)) != request {
            if let Some((id, rule)) = request {
                let actor = self.actor(id)?;
                requirements!("invalid event health hold actor" =>
                    actor.side == crate::Side::Enemy,
                    (1..=100).contains(&rule.hp_floor_percent),
                    rule.attack_reduction_percent <= 100
                );
            }
            if let Some(hold) = self.event_boss.take() {
                let stats = &mut self.actors[hold.actor].equipment.stats;
                stats.slash = hold.slash;
                stats.thrust = hold.thrust;
            }
            if let Some((actor, rule)) = request {
                let stats = &mut self.actors[actor].equipment.stats;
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
        let actor = &mut self.actors[actor];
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
        requirements!("invalid result vitals" =>
            !self.ended, maximum_hp > 0, (0..=maximum_hp).contains(&hp), tp <= maximum_tp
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
            offsets: (0..480).map(|_| self.random.next_u16() % 640).collect(),
            progress: 0,
        });
        let (alpha, step) = match kind {
            TransitionKind::FadeIn => (255, -i16::from(speed)),
            TransitionKind::FadeOut | TransitionKind::WipeOut => (0, i16::from(speed)),
        };
        self.terminal.transition = Some(Transition {
            frame: TransitionFrame { color, alpha, wipe },
            step,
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
        let frame = &mut transition.frame;
        let old = frame.alpha;
        frame.alpha = (i16::from(old) + transition.step).clamp(0, 255) as u8;
        if let Some(wipe) = &mut frame.wipe {
            wipe.progress = wipe.progress.saturating_add(16);
        }
        // The owner continues one visit after the first fully covered frame.
        Ok(old == frame.alpha)
    }

    pub fn transition(&self) -> Option<&TransitionFrame> {
        self.terminal
            .transition
            .as_ref()
            .map(|transition| &transition.frame)
    }

    /// Retire live task and weapon ownership before issuing the completed result.
    pub fn finish_result(&mut self) -> Result<BattleFrame> {
        requirements! {
            "battle outcome was already consumed" => !self.ended;
            "victory is still pending" => !self.terminal.victory_pending;
        }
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
        self.retire_releases(None);
        for index in 0..self.runtime.len() {
            self.set_task(index, crate::state::ActorTask::None);
        }
        self.timed_hold = None;
        self.ended = true;
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        Activity, ActorAvailability,
        Side::{Enemy, Party},
        Sound,
        tests::{
            action, actor, attack_mut, attack_pose, cast, cue_values, model_definition,
            prepare_actors, prepared,
            scenario::Step::{Pause, Start, Tick, Wait},
        },
    };
    use resonance_content::observe;

    #[test]
    fn victory_waits_only_for_an_authored_defeat_performance() -> Result<()> {
        let mut enemy = actor(Enemy);
        enemy.hp = 0;
        enemy.availability = ActorAvailability::Dead;
        let mut prepared = prepare_actors([actor(Party), enemy.clone(), enemy], 1);
        prepared.resources.actor_setup[1].wait_for_defeat_animation = true;
        let mut battle = prepared.finish()?;
        let model = |resource, duration| {
            let mut definition =
                crate::tests::model_definition(resource, [(0, 100.), (1, duration)]);
            definition.reactions.defeated = Some(1);
            (ActorId(resource as u8), definition)
        };
        battle.show_models([model(1, 3.), model(2, 100.)])?;
        assert_eq!(battle.recognize_result(), Some(BattleResult::Victory));
        assert!(!battle.victory_animation_finished());
        battle.begin_transition(TransitionKind::FadeOut, [255; 3], 6)?;
        for _ in 0..40 {
            battle.model_step(Tick, true)?;
            if battle.victory_animation_finished() {
                let models = battle.models().unwrap();
                let defeated = models.main_motion_observation(ActorId(1)).unwrap();
                assert_eq!(defeated.clip, 1);
                assert!(defeated.finished);
                assert!(!models.main_motion_observation(ActorId(2)).unwrap().finished);
                assert!(!battle.advance_victory_fade()?);
                assert_eq!(battle.transition().unwrap().alpha, 6);
                let scene = battle.snapshot().enemy_presentation.unwrap();
                assert!(scene.feedback.is_some());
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
        let party = ActorId(0);
        let boss = ActorId(1);
        let ally = ActorId(2);
        let fallen = ActorId(3);
        let line = Sound::Stream(41);
        let mut prepared = prepare_actors([Party, Enemy, Enemy, Enemy], 1);
        let mut body = model_definition(1, [(0, 60.), (12, 12.), (27, 8.)]);
        body.idle_motions[0] = Some(0);
        let mut strike = action(3);
        attack_mut(&mut strike).opening = Some(attack_pose(1, 12, 0.5, 0));
        prepared.bind_action(boss, strike);
        for setup in &mut prepared.resources.actor_setup[1..] {
            setup.enemy_victory_voice = Some(line);
        }
        prepared.resources.actor_setup[boss].enemy_victory_motion =
            Some(attack_pose(1, 27, 0.5, 0).clip);
        let mut battle = prepared.finish()?;
        let voice_only = model_definition(2, [(8, 60.)]);
        battle.show_models([(boss, body), (ally, voice_only)])?;
        let mut poses = Vec::new();
        let mut lines = Vec::new();
        let mut step = |battle: &mut Battle, input| -> Result<()> {
            let frame = battle.model_step(input, true)?;
            let clip = frame.models[0].clip;
            if poses.last().is_none_or(|&(_, last)| clip != last) {
                poses.push((frame.update, clip));
            }
            let announcements = cue_values!(frame.cues,
                Cue::Voice { actor, sound, priority, centered, .. }
                    => (*actor, *sound, *priority, *centered)
            );
            for (actor, sound, priority, centered) in announcements {
                assert_eq!(
                    (sound, priority, centered),
                    (line, crate::VoicePriority::Announcement, false)
                );
                lines.push((frame.update, actor));
            }
            Ok(())
        };
        step(&mut battle, Start(1, 0, 0))?;
        observe!(battle.recognize_result() => None, battle.activity(boss) => Activity::Action);

        for victim in [party, fallen] {
            battle.actors[victim].hp = 0;
            battle.enter_death(victim, &mut Vec::new());
        }
        assert_eq!(battle.recognize_result(), Some(BattleResult::Defeat));
        for _ in 0..80 {
            step(&mut battle, Tick)?;
        }
        let [(opening, 12), (idle, 0), (victory, 27), (_, 0)] = poses[..] else {
            panic!("unexpected boss poses {poses:?}");
        };
        observe!(victory => idle + 1, lines => [(opening + 1, ally), (victory, boss)]);
        Ok(())
    }

    #[test]
    fn enemy_retreat_uses_health_or_elapsed_time_and_waits_while_paused() -> Result<()> {
        use crate::{EnemyBehavior, prepare::ENTRY_RESUME_UPDATE};
        let caster = ActorId(1);

        for (maximum, hp, retreats) in [
            (40_000, 20_400, false),
            (40_000, 20_399, true),
            (80_000, 20_400, true),
        ] {
            let mut enemy = actor(Side::Enemy);
            enemy.hp = maximum;
            enemy.equipment.max_hp = maximum;
            let mut prepared = prepare_actors([actor(Party), enemy], 1);
            prepared.bind_action(caster, cast(80, 0));
            prepared.resources.enemy_mut(1).behavior = Some(EnemyBehavior::Retreat {
                hp_percent: 50,
                after_ticks: 3600,
            });
            let mut battle = prepared.with_entry().finish()?;
            let entry = u32::from(ENTRY_RESUME_UPDATE);
            battle.play(Wait(entry))?;
            assert_eq!(battle.ledger.elapsed_ticks, entry);
            assert!(battle.ledger.combat_ticks < battle.ledger.elapsed_ticks);
            battle.play(Start(1, 0, 0))?;
            assert!(battle.casting_remaining(caster).is_some());
            battle.actors[1].hp = hp;
            battle.play(Pause)?;
            observe!(battle.recognize_result() => None, battle.casting_remaining(caster).is_some());

            let party_hp = battle.actors[0].hp;
            let combat_ticks = battle.ledger().combat_ticks;
            battle.idle()?;
            observe!(format_args!("retreat with {hp}/{maximum} HP");
                battle.recognize_result() => retreats.then_some(BattleResult::Escaped);
                battle.departure_reason() => retreats.then_some(DepartureReason::EnemyRetreat);
                battle.casting_remaining(caster).is_none() => retreats;
                battle.actors[0].hp => party_hp;
                battle.ledger().combat_ticks => combat_ticks + u32::from(!retreats);
                battle.ledger().ordinary_escape.is_none();
                !battle.forced_escape();
            );

            if !retreats {
                battle.ledger.elapsed_ticks = 3599;
                assert_eq!(battle.recognize_result(), None);
                battle.play(Pause)?;
                observe!(battle.ledger.elapsed_ticks => 3599, battle.recognize_result() => None);
                battle.idle()?;
                observe!("timed retreat";
                    battle.ledger.elapsed_ticks => 3600;
                    battle.recognize_result() => Some(BattleResult::Escaped);
                    battle.departure_reason() => Some(DepartureReason::EnemyRetreat);
                    battle.phase() => BattlePhase::Ending;
                    battle.casting_remaining(caster).is_some();
                );
                let combat_ticks = battle.ledger.combat_ticks;
                battle.idle()?;
                assert!(battle.casting_remaining(caster).is_none());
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
        let mut battle = prepared([Party], 0).finish()?;
        let id = ActorId(0);
        battle.actors[0].conditions.reload_layers(Layers {
            base: ConditionSet::of(&[Curse, AttackUp, DefenseDown]),
            equipment_overlay: AccuracyUp.into(),
            ..Default::default()
        });
        battle.terminal.result = Some(BattleResult::Victory);
        assert!(!battle.snapshot().victory_results_active);
        battle.retire_combat()?;
        observe!("before victory reset";
            battle.snapshot().victory_results_active;
            battle.actors[id].conditions.effective().contains(DefenseDown);
        );
        battle.reset_result_actor(id)?;
        assert_eq!(battle.actors[0].conditions.base(), Curse.into());
        assert!(battle.actors[0].conditions.effective().contains(AccuracyUp));
        Ok(())
    }

    #[test]
    fn cooking_member_reload_preserves_movement_and_restores_availability() -> Result<()> {
        use ActorAvailability::*;
        let id = ActorId(0);
        let mut battle = prepared([Party], 0).finish()?;
        let refresh = |battle: &mut Battle, hp, petrified, charge| {
            let overlimit = crate::OverLimit::new(charge)?;
            let mut conditions = battle.actors[id].conditions.clone();
            conditions.reload_layers(Default::default());
            battle.refresh_result_member_conditions(
                id, hp, 100, 10, 20, overlimit, petrified, conditions,
            )
        };
        assert!(refresh(&mut battle, 50, false, 50).is_err());
        battle.recognize_escape(true)?;
        battle.recognize_result().unwrap();
        battle.retire_combat()?;
        let movement = battle.actors[0].movement;
        for (hp, petrified, expected) in
            [(50, false, Active), (50, true, Petrified), (0, true, Dead)]
        {
            battle.actors[id].availability = Dead;
            refresh(&mut battle, hp, petrified, 70)?;
            let actor = &battle.actors[0];
            assert_eq!(actor.availability, expected);
            assert_eq!(actor.movement, movement);
            assert_eq!(actor.overlimit.charge(), 70);
            assert!(!actor.overlimit.is_active());
        }
        Ok(())
    }
}
