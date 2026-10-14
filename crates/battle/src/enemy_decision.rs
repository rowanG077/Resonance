//! Weighted enemy choices and native action dispatch.
use crate::{ActorId, Battle, Difficulty, PreparedBattle, TargetPolicy};
use anyhow::{Context, Result, ensure};

pub use resonance_content::battle_action::EnemyRequirements;

/// An entry in the enemy catalogue, independent of its live actor slot.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct EnemyId(pub u32);

/// An actor's prepared enemy-choice row, distinct from its executable action.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub struct EnemyChoiceId(pub usize);

#[derive(Clone, Copy)]
enum ChoiceMode {
    Opening,
    BackRow(usize),
    Followup { hit: bool },
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum ChoiceEligibility {
    Unavailable,
    OutOfRange,
    Eligible,
}

impl std::fmt::Display for EnemyChoiceId {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        self.0.fmt(f)
    }
}

/// Finite branch draws for an observed enemy action sequence.
#[cfg(feature = "test-support")]
#[derive(Clone, Copy, Debug)]
pub struct FixtureEnemyChainInput {
    pub clock: u32,
    pub actor: ActorId,
    pub row: EnemyChoiceId,
    pub chance: u16,
    pub selection: Option<u16>,
}

#[derive(Debug, Clone)]
pub struct EnemyChoice {
    pub action: crate::ActionKey,
    /// Physical artes consume retained movement on their admission visit.
    pub physical_arte: bool,
    pub weight: u8,
    pub chain_group: u8,
    pub followup_chance: u8,
    pub requirements: EnemyRequirements<u32>,
    pub target_policy: Option<TargetPolicy>,
    pub target_allies: bool,
    pub return_to_formation: bool,
    pub returning: Option<crate::MotionBinding>,
    /// A running return overrides the actor's ordinary walking speed.
    pub return_speed: Option<f32>,
    /// Selected-row contact guard chance, including approach and idle visits.
    pub guard_chance: i8,
    pub range: [i16; 2],
    /// Minimum TP for selection. The action can charge a smaller amount.
    pub tp: u16,
    pub approach_minimum: f32,
    pub approach_range: f32,
    pub approach: Option<crate::ApproachParameters>,
}

#[derive(Debug, Clone)]
pub struct EnemyDecisionDefinition {
    pub enemy_id: EnemyId,
    pub engagement: resonance_content::battle_action::Engagement,
    pub strategy: TargetPolicy,
    pub difficulty: Difficulty,
    pub choices: Vec<EnemyChoice>,
    pub disabled_choices: Vec<EnemyChoiceId>,
    pub back_row: Vec<(EnemyChoiceId, u8)>,
    pub walk_speed: f32,
    pub walk_override: Option<resonance_content::battle_action::EnemyWalkOverride>,
    pub cast_override: Option<resonance_content::battle_action::EnemyCastOverride>,
    pub behavior: Option<crate::EnemyBehavior>,
    pub walk_motion: Option<crate::MotionBinding>,
    pub run_motion: Option<crate::MotionBinding>,
    pub turn_ticks: u8,
}

impl EnemyDecisionDefinition {
    fn targets_allies(&self, row: &EnemyChoice) -> bool {
        row.target_allies || row.target_policy.unwrap_or(self.strategy) == TargetPolicy::SelfTarget
    }

    // Direct requests can name an action other than the AI's current selection.
    // Prefer a matching selection when several rows share one action.
    fn row_for_action(
        &self,
        selected: Option<EnemyChoiceId>,
        action: crate::ActionKey,
    ) -> Option<EnemyChoiceId> {
        if let Some(index) = selected.filter(|index| self.choices[index.0].action == action) {
            return Some(index);
        }
        let mut rows = self
            .choices
            .iter()
            .enumerate()
            .filter(|(_, row)| row.action == action);
        let (index, first) = rows.next()?;
        // Equivalent rows retain the native first-match behavior. Different
        // costs require an explicit choice, even for direct requests.
        rows.all(|(_, row)| {
            row.requirements.overlimit_finisher == first.requirements.overlimit_finisher
        })
        .then_some(EnemyChoiceId(index))
    }

    fn approach_parameters(
        &self,
        row: &EnemyChoice,
        walk_override: Option<f32>,
    ) -> crate::ApproachParameters {
        let walking = crate::ApproachParameters {
            minimum: row.approach_minimum,
            maximum: row.approach_range,
            motion: self.walk_motion,
            motion_rate: 0.5,
            speed: walk_override.unwrap_or(self.walk_speed),
            turn_ticks: self.turn_ticks,
        };
        if walk_override.is_some() {
            walking
        } else {
            row.approach.unwrap_or(walking)
        }
    }
}

impl PreparedBattle {
    /// Scale distant enemy engagement with the number of combined formations.
    pub fn with_formation_count(mut self, count: usize) -> Result<Self> {
        ensure!(count > 0, "empty battle encounter");
        self.resources.formation_count = count;
        Ok(self)
    }

    pub(crate) fn validate_actor_enemy_decisions(&self) -> Result<()> {
        self.validate_enemy_behaviors()?;
        for (index, setup) in self.resources.actor_setup.iter().enumerate() {
            let Some(definition) = &setup.enemy_decision else {
                continue;
            };
            ensure!(
                index < self.actors.len() && self.actors[index].control == crate::Control::Enemy,
                "enemy choice owner is not an enemy"
            );

            ensure!(!definition.choices.is_empty(), "empty enemy choice table");
            ensure!(
                definition
                    .disabled_choices
                    .iter()
                    .all(|&row| row.0 < definition.choices.len()),
                "disabled enemy choice is out of range"
            );
            ensure!(
                definition.walk_speed.is_finite()
                    && definition.walk_speed > 0.
                    && definition.turn_ticks != 0
                    && definition.walk_override.is_none_or(|value| {
                        value.hp_percent <= 100 && value.speed.is_finite() && value.speed > 0.
                    }),
                "invalid enemy movement parameters"
            );
            for row in &definition.choices {
                let action = self
                    .resources
                    .actions
                    .get(row.action)
                    .context("enemy row action is not prepared")?;
                ensure!(
                    *row.requirements.difficulty.start() <= 2
                        && *row.requirements.difficulty.end() <= 2
                        && row.requirements.hp_percent.is_none_or(|value| value <= 100),
                    "invalid enemy eligibility conditions"
                );
                ensure!(
                    row.return_speed
                        .is_none_or(|speed| speed.is_finite() && speed > 0.),
                    "invalid enemy return speed"
                );
                ensure!(
                    matches!(action.execution, crate::ActionExecution::LeaveArena)
                        || row.approach_minimum.is_finite()
                            && row.approach_range.is_finite()
                            && row.approach_minimum >= 0.
                            && row.approach_range >= 0.,
                    "invalid enemy approach thresholds"
                );
            }
            ensure!(
                definition
                    .back_row
                    .iter()
                    .all(|&(row, _)| row.0 < definition.choices.len()),
                "invalid back-row choice"
            );
        }
        Ok(())
    }
}

impl Battle {
    /// Replay an observed enemy entry without rerunning weighted selection.
    #[cfg(feature = "test-support")]
    pub fn request_enemy_approach(
        &mut self,
        request: crate::ActionRequest,
        combat_target: ActorId,
    ) -> Result<bool> {
        let definition = self.enemy_decision(request.actor)?;
        let row = definition
            .choices
            .iter()
            .find(|row| row.action == request.action)
            .context("requested enemy action has no authored entry")?;
        let parameters = definition
            .approach_parameters(row, self.runtime[request.actor.index()].enemy_walk_override);
        let allied_recipient = definition.targets_allies(row);
        ensure!(
            allied_recipient || request.target == combat_target,
            "hostile action recipient differs from its approach target"
        );
        let accepted = self.request_approach(
            crate::ActionRequest {
                actor: request.actor,
                target: combat_target,
                action: request.action,
            },
            combat_target,
            parameters,
        )?;
        if accepted {
            self.set_decision_target(request.actor, combat_target)?;
            if allied_recipient {
                self.set_approach_action_target(request.actor, request.target)?;
            }
        }
        Ok(accepted)
    }

    pub(crate) fn enemy_physical_arte(&self, actor: ActorId, action: crate::ActionKey) -> bool {
        self.enemy_choices(actor).is_some_and(|choices| {
            choices
                .iter()
                .any(|row| row.action == action && row.physical_arte)
        })
    }

    fn enemy_finisher_available(&self, actor: ActorId, row: &EnemyChoice) -> bool {
        !row.requirements.overlimit_finisher
            || self.actors[actor.index()].overlimit.is_active() && !self.stored_cast_blocked()
    }

    pub(crate) fn enemy_action_available(&self, actor: ActorId, action: crate::ActionKey) -> bool {
        let Some(definition) = &self.prepared.actor_setup[actor.index()].enemy_decision else {
            return true;
        };
        definition
            .row_for_action(self.runtime[actor.index()].enemy_choice, action)
            .is_some_and(|id| self.enemy_finisher_available(actor, &definition.choices[id.0]))
    }

    pub fn enemy_choices(&self, actor: ActorId) -> Option<&[EnemyChoice]> {
        self.prepared
            .actor_setup
            .get(actor.index())?
            .enemy_decision
            .as_ref()
            .map(|definition| definition.choices.as_slice())
    }

    pub(crate) fn enemy_decision(&self, actor: ActorId) -> Result<&EnemyDecisionDefinition> {
        self.prepared.actor_setup[actor.index()]
            .enemy_decision
            .as_ref()
            .context("missing enemy choice table")
    }

    fn enemy_waiting_rank(&self, owner: ActorId, nearby: f32) -> usize {
        let actor = &self.actors[owner.index()];
        if self.actors.iter().any(|other| {
            other.side != actor.side
                && other.availability != crate::ActorAvailability::Absent
                && crate::distance::length([
                    other.position[0] - actor.position[0],
                    0.,
                    other.position[2] - actor.position[2],
                ]) <= nearby
        }) {
            return 0;
        }
        self.actors
            .iter()
            .enumerate()
            .filter(|&(index, other)| {
                other.side == actor.side
                    && other.available()
                    && other.position[0] < actor.position[0]
                    && !self.is_hosted(ActorId(index as u8))
            })
            .count()
    }

    fn enemy_choice_eligibility(
        &mut self,
        owner: ActorId,
        index: EnemyChoiceId,
        mode: ChoiceMode,
        roster: &[crate::TargetActor],
    ) -> Result<ChoiceEligibility> {
        let definition = self.prepared.actor_setup[owner.index()]
            .enemy_decision
            .as_ref()
            .context("missing enemy choice table")?;
        let row = &definition.choices[index.0];
        // Every probe selects a candidate before testing range or requirements.
        // The winning row selects its recipient separately.
        let Some(candidate) = crate::target::select_target_pool(
            roster,
            owner,
            row.target_policy.unwrap_or(definition.strategy),
            row.target_allies,
            &mut || self.random.next_u16(),
        )?
        else {
            return Ok(ChoiceEligibility::Unavailable);
        };
        if !self.enemy_choice_available(owner, index, row, mode, candidate) {
            return Ok(ChoiceEligibility::Unavailable);
        }
        // Range uses the truncated body gap to the retained opponent.
        let gap = self
            .body_gap(owner, self.runtime[owner.index()].target)
            .trunc();
        let maximum = if row.range[1] == 0 {
            f32::INFINITY
        } else {
            f32::from(row.range[1])
        };
        Ok(if gap >= f32::from(row.range[0]) && gap <= maximum {
            ChoiceEligibility::Eligible
        } else {
            ChoiceEligibility::OutOfRange
        })
    }

    fn enemy_choice_available(
        &self,
        owner: ActorId,
        index: EnemyChoiceId,
        row: &EnemyChoice,
        mode: ChoiceMode,
        target: ActorId,
    ) -> bool {
        let actor = &self.actors[owner.index()];
        let definition = self.prepared.actor_setup[owner.index()]
            .enemy_decision
            .as_ref()
            .unwrap();
        if definition.disabled_choices.contains(&index) || self.defense_arm_waiting(owner) {
            return false;
        }
        let difficulty = definition.difficulty as u8;
        // Steam rear attacks check the slot ordinal. Authored Over Limit
        // finishers must check the same row that spent the gauge.
        let history = match mode {
            ChoiceMode::BackRow(slot) if !row.requirements.overlimit_finisher => {
                EnemyChoiceId(slot)
            }
            _ => index,
        };
        self.enemy_behavior_allows_choice(owner, index)
            && self.enemy_finisher_available(owner, row)
            && !(row.requirements.once_per_battle
                && self.runtime[owner.index()]
                    .used_enemy_choices
                    .contains(&history))
            && actor.tp >= row.tp
            && u32::from(actor.tp) >= self.action_quote(owner, row.action)
            && (!row.requirements.target_guarding
                || self.activity(target) == crate::Activity::Guarding)
            && (!row.requirements.followup_only || matches!(mode, ChoiceMode::Followup { .. }))
            && (!row.requirements.followup_requires_hit
                || !matches!(mode, ChoiceMode::Followup { hit: false }))
            && row.requirements.max_enemies.is_none_or(|maximum| {
                self.actors
                    .iter()
                    .filter(|other| other.side == actor.side && other.available())
                    .count()
                    <= usize::from(maximum)
            })
            && row.requirements.difficulty.contains(&difficulty)
            && row
                .requirements
                .hp_percent
                .is_none_or(|maximum| actor.hp_percent() <= i16::from(maximum))
            && row.requirements.predicates.iter().all(|predicate| {
                use resonance_content::battle_action::EnemyPredicate;
                match *predicate {
                    EnemyPredicate::AlliesAtLeast(minimum) => {
                        self.actors
                            .iter()
                            .filter(|other| other.side == actor.side && other.available())
                            .count()
                            >= usize::from(minimum)
                    }
                    EnemyPredicate::SceneAvailable => !self.spell_scene_active(actor.side),
                    EnemyPredicate::DoNotRepeat => {
                        self.runtime[owner.index()].last_executed_enemy_row != Some(history)
                    }
                    EnemyPredicate::OriginDistance { minimum, maximum } => {
                        let distance = actor.position[0].hypot(actor.position[2]);
                        minimum.is_none_or(|value| distance >= f32::from(value))
                            && maximum.is_none_or(|value| distance <= f32::from(value))
                    }
                    EnemyPredicate::OpponentCount { minimum, maximum } => {
                        let count = self
                            .actors
                            .iter()
                            .filter(|other| other.side != actor.side && other.available())
                            .count();
                        minimum.is_none_or(|value| count >= usize::from(value))
                            && maximum.is_none_or(|value| count <= usize::from(value))
                    }
                    EnemyPredicate::TargetAttacking => {
                        self.activity(target) == crate::Activity::Action
                    }
                    EnemyPredicate::AllyAbsent(enemy) => {
                        !self.actors.iter().enumerate().any(|(other_index, other)| {
                            other_index != owner.index()
                                && other.side == actor.side
                                && other.available()
                                && self.prepared.actor_setup[other_index]
                                    .enemy_decision
                                    .as_ref()
                                    .is_some_and(|definition| definition.enemy_id.0 == enemy)
                        })
                    }
                }
            })
    }

    fn select_enemy_recipient(
        &mut self,
        owner: ActorId,
        index: EnemyChoiceId,
        previous: Option<ActorId>,
    ) -> Result<Option<ActorId>> {
        let definition = self.enemy_decision(owner)?;
        let row = &definition.choices[index.0];
        let strategy = row.target_policy.unwrap_or(definition.strategy);
        let guard_chance = row.guard_chance;
        // A chain keeps its opponent. Each step chooses its own support recipient.
        let recipient = match previous {
            Some(target) if !definition.targets_allies(row) => {
                Some(self.aimed_target(owner, crate::TechniqueTarget::Enemy, target))
            }
            _ => self.decision_target_pool(owner, strategy, row.target_allies)?,
        };
        if let Some(target) = recipient {
            if self.actors[target.index()].side == self.actors[owner.index()].side {
                self.runtime[owner.index()].support_target = target;
            } else {
                self.runtime[owner.index()].support_target = owner;
                self.set_decision_target(owner, target)?;
            }
            self.actors[owner.index()].guard.enemy_chance = guard_chance;
        }
        Ok(recipient)
    }

    pub(crate) fn choose_enemy_action(&mut self, owner: ActorId) -> Result<Option<EnemyChoiceId>> {
        if self.target(owner).is_none_or(|target| {
            self.actors[target.index()].side == self.actors[owner.index()].side
        }) {
            let Some(opponent) = self.decision_target(owner, TargetPolicy::Nearest)? else {
                return Ok(None);
            };
            self.set_decision_target(owner, opponent)?;
        }
        let selected = self.choose_enemy_row(owner)?;
        self.runtime[owner.index()].enemy_choice = selected;
        if let Some(index) = selected {
            let Some(target) = self.select_enemy_recipient(owner, index, None)? else {
                self.runtime[owner.index()].enemy_choice = None;
                return Ok(None);
            };
            let direction = crate::distance::planar_direction(
                self.actors[target.index()].position,
                self.actors[owner.index()].position,
                self.actors[owner.index()].movement.target_direction,
            );
            self.actors[owner.index()].movement.target_direction = direction;
        }
        Ok(selected)
    }

    pub(crate) fn refresh_enemy_choice(&mut self, owner: ActorId) {
        let runtime = &self.runtime[owner.index()];
        if runtime.task().action().is_some()
            || runtime
                .enemy_choice
                .is_none_or(|row| self.enemy_behavior_allows_choice(owner, row))
        {
            return;
        }
        let approaching = runtime.task().approach().is_some();
        self.runtime[owner.index()].enemy_choice = None;
        if approaching {
            self.cancel_approach(owner.index());
        }
    }

    fn choose_enemy_row(&mut self, owner: ActorId) -> Result<Option<EnemyChoiceId>> {
        let definition = self.enemy_decision(owner)?;
        let engagement = &definition.engagement;
        // The party roster still includes incapacitated members.
        let party_count = self
            .actors
            .iter()
            .filter(|actor| {
                actor.side == crate::Side::Party
                    && actor.availability != crate::ActorAvailability::Absent
            })
            .count();
        let capacity = if definition.difficulty as u8 >= engagement.unrestricted_difficulty {
            usize::from(engagement.unrestricted_capacity)
        } else if party_count <= usize::from(engagement.small_party_limit) {
            party_count + 1
        } else {
            usize::from(engagement.normal_capacity)
        };
        let cap = capacity.saturating_mul(self.prepared.formation_count);
        let roster = self.target_roster();
        if self.enemy_waiting_rank(owner, engagement.nearby) >= cap {
            if definition.back_row.is_empty() {
                return Ok(None);
            }
            // Rear actions have fixed cumulative thresholds. If a selected
            // action is unavailable, the next eligible one inherits its roll.
            let range = engagement.back_row_roll.get();
            let count = definition.back_row.len();
            let draw = u64::from(self.random.next_u16() % range);
            let mut end = 0;
            for slot in 0..count {
                let (index, weight) = self.enemy_decision(owner)?.back_row[slot];
                end += u64::from(weight);
                if draw < end
                    && self.enemy_choice_eligibility(
                        owner,
                        index,
                        ChoiceMode::BackRow(slot),
                        &roster,
                    )? == ChoiceEligibility::Eligible
                {
                    return Ok(Some(index));
                }
            }
            return Ok(None);
        }

        // Priority has its own pass. If it fails, the weighted scan probes
        // every row again, including failed priority rows.
        let count = definition.choices.len();
        for index in 0..count {
            let index = EnemyChoiceId(index);
            if self.enemy_decision(owner)?.choices[index.0]
                .requirements
                .priority
                && self.enemy_choice_eligibility(owner, index, ChoiceMode::Opening, &roster)?
                    == ChoiceEligibility::Eligible
            {
                return Ok(Some(index));
            }
        }

        let mut candidates = Vec::new();
        let mut total = 0;
        let mut fallback = None;
        for index in 0..count {
            let index = EnemyChoiceId(index);
            let eligibility =
                self.enemy_choice_eligibility(owner, index, ChoiceMode::Opening, &roster)?;
            // The basic approach may close a gap outside the selection range.
            if index.0 == 0 && eligibility != ChoiceEligibility::Unavailable {
                fallback = Some(index);
            }
            if eligibility != ChoiceEligibility::Eligible {
                continue;
            }
            let row = &self.enemy_decision(owner)?.choices[index.0];
            total += u64::from(row.weight);
            candidates.push((index, total, row.requirements.priority));
        }
        if total == 0 {
            return Ok(fallback);
        }
        // Keep one draw per decision even for expanded mod tables.
        let draw = if total <= 1 << 16 {
            u64::from(self.random.next_u16())
        } else {
            self.random.next_u64()
        } % total;
        Ok(candidates
            .into_iter()
            .find_map(|(index, end, priority)| (draw < end || priority).then_some(index)))
    }

    /// Record the admitted row and return its Over Limit cost.
    pub(crate) fn record_enemy_action(&mut self, actor: ActorId, action: crate::ActionKey) -> bool {
        let Some(definition) = &self.prepared.actor_setup[actor.index()].enemy_decision else {
            return false;
        };
        let runtime = &mut self.runtime[actor.index()];
        let selected = definition.row_for_action(runtime.enemy_choice, action);
        runtime.enemy_choice = selected;
        runtime.last_executed_enemy_row = selected;
        runtime.enemy_effective_hit = false;
        selected.is_some_and(|index| {
            runtime.used_enemy_choices.insert(index);
            definition.choices[index.0].requirements.overlimit_finisher
        })
    }

    #[cfg(feature = "test-support")]
    pub fn install_fixture_enemy_chains(
        &mut self,
        actor: ActorId,
        origin: u32,
        mut inputs: Vec<FixtureEnemyChainInput>,
    ) -> Result<()> {
        ensure!(
            self.fixture_enemy_chains.is_none(),
            "chain inputs already installed"
        );
        let count = self.enemy_decision(actor)?.choices.len();
        let mut previous = 0;
        for input in &mut inputs {
            ensure!(
                input.actor == actor && input.row.0 < count && input.clock > previous,
                "invalid ordered enemy chain input"
            );
            previous = input.clock;
            input.clock = input
                .clock
                .checked_add(origin)
                .context("chain input clock overflow")?;
        }
        self.prepared.actor_setup[actor.index()]
            .enemy_decision
            .as_mut()
            .unwrap()
            .disabled_choices
            .clear();
        self.fixture_enemy_chains = Some(inputs.into());
        Ok(())
    }

    #[cfg(feature = "test-support")]
    pub fn fixture_enemy_choice(&self, actor: ActorId) -> Option<EnemyChoiceId> {
        self.runtime[actor.index()].enemy_choice
    }

    #[cfg(feature = "test-support")]
    pub fn select_fixture_enemy_row(
        &mut self,
        actor: ActorId,
        row: EnemyChoiceId,
    ) -> Result<crate::ActionKey> {
        let action = self
            .enemy_decision(actor)?
            .choices
            .get(row.0)
            .context("unknown observed enemy row")?
            .action;
        self.runtime[actor.index()].enemy_choice = Some(row);
        // An independent selection begins a new attack chain, even without travel.
        self.actors[actor.index()].attack_power = 100;
        Ok(action)
    }

    #[cfg(feature = "test-support")]
    pub fn finish_fixture_enemy_chains(&self) -> Result<()> {
        ensure!(
            self.fixture_enemy_chains
                .as_ref()
                .is_none_or(|inputs| inputs.is_empty()),
            "unused enemy chain inputs"
        );
        Ok(())
    }

    pub(crate) fn chain_enemy(
        &mut self,
        id: crate::ActionId,
        sequence: &mut crate::action::Sequence,
        cues: &mut Vec<crate::Cue>,
    ) -> Result<bool> {
        // Escape suppresses followup decisions and their random draws.
        if self.escape_ending_phase() {
            return Ok(false);
        }
        let actor = sequence.actor;
        if self.actors[actor.index()].control != crate::Control::Enemy
            || self.action_scene_blocks(actor)
            || sequence.at_admission(self.update)
            || sequence
                .combo
                .is_none_or(|window| sequence.age < window.opens_at)
        {
            return Ok(false);
        }
        // Each action gets one attempt, including when no successor is eligible.
        sequence.combo = None;
        let Some(index) = self.runtime[actor.index()].enemy_choice else {
            return Ok(false);
        };
        let row = &self.enemy_decision(actor)?.choices[index.0];
        let chance = row.followup_chance;
        let followup = row.chain_group != 0;
        let Some(group) = row.chain_group.checked_add(1) else {
            return Ok(false);
        };
        #[cfg(feature = "test-support")]
        let recorded = if let Some(inputs) = &mut self.fixture_enemy_chains {
            let input = inputs
                .pop_front()
                .context("unobserved enemy chain decision")?;
            ensure!(
                input.actor == actor
                    && input.row == index
                    && input.clock == self.ledger.combat_ticks,
                "enemy chain decision differs: expected actor {:?}, row {}, combat tick {}; observed actor {:?}, row {}, combat tick {}",
                input.actor,
                input.row,
                input.clock,
                actor,
                index,
                self.ledger.combat_ticks
            );
            Some(input)
        } else {
            None
        };
        #[cfg(not(feature = "test-support"))]
        let recorded: Option<(u16, Option<u16>)> = None;
        #[cfg(feature = "test-support")]
        let recorded = recorded.map(|input| (input.chance, input.selection));
        let draw = recorded.map_or_else(|| self.random.next_u16(), |input| input.0);
        if draw % 100 >= u16::from(chance) {
            ensure!(
                recorded.is_none_or(|input| input.1.is_none()),
                "unused chain selection draw"
            );
            return Ok(false);
        }
        let mode = if followup {
            ChoiceMode::Followup {
                hit: self.runtime[actor.index()].enemy_effective_hit,
            }
        } else {
            ChoiceMode::Opening
        };
        let roster = self.target_roster();
        let mut candidates = Vec::new();
        for index in 0..self.enemy_decision(actor)?.choices.len() {
            let index = EnemyChoiceId(index);
            if self.enemy_choice_eligibility(actor, index, mode, &roster)?
                != ChoiceEligibility::Eligible
            {
                continue;
            }
            let row = &self.enemy_decision(actor)?.choices[index.0];
            if !followup || row.chain_group == group {
                candidates.push((index, if followup { 1 } else { u64::from(row.weight) }));
            }
        }
        let total: u64 = candidates.iter().map(|(_, weight)| weight).sum();
        if total == 0 {
            ensure!(
                recorded.is_none_or(|input| input.1.is_none()),
                "selection draw has no eligible chain"
            );
            return Ok(false);
        }
        let draw = match recorded {
            Some((_, draw)) => draw.context("enemy chain selection lacks its observed draw")?,
            None => self.random.next_u16(),
        };
        // Priority applies when the weighted scan reaches that row.
        let mut threshold = u64::from(draw) % total;
        let definition = self.enemy_decision(actor)?;
        let index = candidates
            .into_iter()
            .find_map(|(index, weight)| {
                if threshold < weight || definition.choices[index.0].requirements.priority {
                    Some(index)
                } else {
                    threshold -= weight;
                    None
                }
            })
            .expect("positive candidate total must select a row");
        let Some(target) = self.select_enemy_recipient(actor, index, Some(sequence.target))? else {
            return Ok(false);
        };
        let action = self.enemy_decision(actor)?.choices[index.0].action;
        self.runtime[actor.index()].enemy_choice = Some(index);
        self.start_admitted_action(
            crate::ActionRequest {
                actor,
                action,
                target,
            },
            cues,
        )?;
        if matches!(
            self.prepared.actions[action].execution,
            crate::ActionExecution::Attack(_)
        ) {
            let owner = &mut self.actors[actor.index()];
            owner.attack_power = owner
                .attack_power
                .saturating_sub(crate::damage::CHAIN_POWER_REDUCTION)
                .max(crate::damage::MIN_ATTACK_POWER);
        }
        cues.push(crate::Cue::Completed { action: id });
        Ok(true)
    }

    pub(crate) fn record_enemy_contact(
        &mut self,
        owner: ActorId,
        result: crate::HitResult,
        defeated: bool,
    ) {
        self.runtime[owner.index()].enemy_effective_hit |=
            (result.is_unblocked_damage() && !result.suppresses_reaction()) || defeated;
    }

    pub(crate) fn update_enemy_overrides(&mut self, actor: ActorId) {
        let index = actor.index();
        let Some(definition) = self.prepared.actor_setup[index].enemy_decision.as_ref() else {
            return;
        };
        if let Some(rule) = definition.cast_override
            && self.runtime[index].enemy_cast_base_ticks.is_none()
            && definition.difficulty as u8 >= rule.minimum_difficulty
            && self
                .actors
                .iter()
                .filter(|owner| owner.side == self.actors[index].side && owner.available())
                .count()
                == usize::from(rule.allies_remaining)
        {
            self.runtime[index].enemy_cast_base_ticks = Some(rule.base_ticks);
        }
        let Some(value) = definition.walk_override else {
            return;
        };
        if self.runtime[index].enemy_walk_override.is_none()
            && self.actors[index].hp_percent() <= i16::from(value.hp_percent)
        {
            self.runtime[index].enemy_walk_override = Some(value.speed);
            let (clip, replacement) = value.motion_alias;
            self.model_requests
                .push(crate::ModelRequest::MotionAliases {
                    actor,
                    aliases: [(clip, Some(replacement))].into(),
                });
            if self.runtime[index].task().approach().is_some()
                && let Some(motion) = definition.walk_motion
            {
                let owner = &self.actors[index];
                let rate = owner.motion_rate(0.5, owner.conditions.effective());
                self.request_pose(
                    actor,
                    Some(motion),
                    crate::Pose {
                        rate,
                        repeat: true,
                        ..Default::default()
                    },
                );
            }
        }
    }

    pub(crate) fn advance_enemy_ai(
        &mut self,
        owner: ActorId,
        cues: &mut Vec<crate::Cue>,
    ) -> Result<()> {
        if self.defense_arm_waiting(owner)
            || self.is_hosted(owner)
            || !self.decision_ready(owner)
            || !self.actors[owner.index()].movement.hover_ready()
        {
            return Ok(());
        }
        let Some(selected) = self.choose_enemy_action(owner)? else {
            self.begin_taunt(owner, cues);
            return Ok(());
        };
        let definition = self.enemy_decision(owner)?;
        let row = &definition.choices[selected.0];
        let action = row.action;
        let target = self.target(owner).context("enemy has no target")?;
        if matches!(
            self.prepared.actions[action].execution,
            crate::ActionExecution::LeaveArena
        ) {
            return self.start_admitted_action(
                crate::ActionRequest {
                    actor: owner,
                    target,
                    action,
                },
                cues,
            );
        }
        let parameters =
            definition.approach_parameters(row, self.runtime[owner.index()].enemy_walk_override);
        let allied_recipient = definition.targets_allies(row);
        if self.request_approach(
            crate::ActionRequest {
                actor: owner,
                target,
                action,
            },
            target,
            parameters,
        )? && allied_recipient
            && self.runtime[owner.index()].task().approach().is_some()
        {
            self.set_approach_action_target(owner, self.runtime[owner.index()].support_target)?;
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests;
