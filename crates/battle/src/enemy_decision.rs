//! Weighted enemy choices and native action dispatch.
use crate::approach::ApproachCommand::Directed;
use crate::{
    ActionExecution::{Attack, LeaveArena},
    ActionKey, Activity, ActorId, Battle, Control, Cue, Difficulty, PreparedBattle, TargetPolicy,
    target::TargetPool,
};
use ChoiceEligibility::{Eligible, OutOfRange, Unavailable};
use ChoiceMode::{BackRow, Followup, Opening};
use anyhow::{Context, Result, ensure};
use resonance_content::{battle_action::Engagement, requirements};

fn within<T: PartialOrd, U: Into<T>>(value: T, min: Option<U>, max: Option<U>) -> bool {
    min.is_none_or(|v| value >= v.into()) && max.is_none_or(|v| value <= v.into())
}

pub use resonance_content::battle_action::{EnemyChoiceId, EnemyRequirements};

/// An entry in the enemy catalogue, independent of its live actor slot.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct EnemyId(pub u32);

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

state_record! {
    #[derive(Debug, Clone)]
    pub struct EnemyChoice {
        /// An ordinary, unconditionally weighted choice with no follow-up.
        pub fn new(action: ActionKey) -> Self {}
        pub action: ActionKey = action,
        /// Physical artes consume retained movement on their admission visit.
        pub physical_arte: bool,
        pub weight: u8 = 1,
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
        pub approach_range: f32 = 120.,
        pub approach: Option<crate::ApproachParameters>,
    }
}

state_record! {
    #[derive(Debug, Clone)]
    pub struct EnemyDecisionDefinition {
        /// Begin with ordinary engagement and nearest-opponent selection.
        pub fn new(enemy_id: EnemyId, choices: Vec<EnemyChoice>) -> Self {}
        pub enemy_id: EnemyId = enemy_id,
        pub engagement: Engagement = Engagement {
            nearby: 300.,
            small_party_limit: 2,
            normal_capacity: 3,
            unrestricted_difficulty: 2,
            unrestricted_capacity: 8,
            back_row_roll: 100.try_into().unwrap(),
        },
        pub strategy: TargetPolicy = TargetPolicy::Nearest,
        pub difficulty: Difficulty = Difficulty::Normal,
        pub choices: Vec<EnemyChoice> = choices,
        pub disabled_choices: Vec<EnemyChoiceId>,
        pub back_row: Vec<(EnemyChoiceId, u8)>,
        pub walk_speed: f32 = 2.,
        pub walk_override: Option<resonance_content::battle_action::EnemyWalkOverride>,
        pub cast_override: Option<resonance_content::battle_action::EnemyCastOverride>,
        pub behavior: Option<crate::EnemyBehavior>,
        pub walk_motion: Option<crate::MotionBinding>,
        pub run_motion: Option<crate::MotionBinding>,
        pub turn_ticks: u8 = 8,
    }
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
        action: ActionKey,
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
}

impl EnemyDecisionDefinition {
    pub(crate) fn validate(&self, actions: &crate::ActionDefinitions) -> Result<()> {
        let rows = &self.choices;
        let valid = |id: EnemyChoiceId| id.0 < rows.len();
        if let Some(behavior) = &self.behavior {
            crate::enemy_policy::validate(behavior, rows.len())?;
        }
        let speed = |v: f32| v.is_finite() && v > 0.;
        requirements! {
            "empty enemy choice table" => !rows.is_empty();
            "disabled enemy choice is out of range" =>
                self.disabled_choices.iter().copied().all(valid);
            "invalid enemy movement parameters" =>
                speed(self.walk_speed), self.turn_ticks != 0,
                self.walk_override.is_none_or(|v| v.hp_percent <= 100 && speed(v.speed));
        }
        for row in rows {
            let action = actions
                .get(row.action)
                .context("enemy row action is not prepared")?;
            let needs = &row.requirements;
            requirements! {
                "invalid enemy eligibility conditions" =>
                    *needs.difficulty.start() <= 2, *needs.difficulty.end() <= 2,
                    needs.hp_percent.is_none_or(|v| v <= 100);
                "invalid enemy return speed" => row.return_speed.is_none_or(speed);
                "invalid enemy approach thresholds" =>
                    matches!(action.execution, LeaveArena)
                        || [row.approach_minimum, row.approach_range]
                            .iter().all(|&v| v.is_finite() && v >= 0.);
            }
        }
        requirements!("invalid back-row choice" => self.back_row.iter().all(|&(row, _)| valid(row)));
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
        let parameters =
            definition.approach_parameters(row, self.runtime[request.actor].enemy_walk_override);
        let allied_recipient = definition.targets_allies(row);
        requirements!("hostile action recipient differs from its approach target" =>
            allied_recipient || request.target == combat_target
        );
        let action = Directed(
            request.action,
            parameters,
            allied_recipient.then_some(request.target),
        );
        self.order_approach(request.actor, combat_target, action)
    }

    pub(crate) fn enemy_physical_arte(&self, actor: ActorId, action: ActionKey) -> bool {
        self.enemy_choices(actor).is_some_and(|choices| {
            choices
                .iter()
                .any(|row| row.action == action && row.physical_arte)
        })
    }

    fn enemy_finisher_available(&self, actor: ActorId, row: &EnemyChoice) -> bool {
        !row.requirements.overlimit_finisher
            || self.actors[actor].overlimit.is_active() && !self.stored_cast_blocked()
    }

    pub(crate) fn enemy_action_available(&self, actor: ActorId, action: ActionKey) -> bool {
        let Some(definition) = &self.prepared.actor_setup[actor].enemy_decision else {
            return true;
        };
        definition
            .row_for_action(self.runtime[actor].enemy_choice, action)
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
        self.prepared.actor_setup[actor]
            .enemy_decision
            .as_ref()
            .context("missing enemy choice table")
    }

    fn enemy_waiting_rank(&self, owner: ActorId, nearby: f32) -> usize {
        let actor = &self.actors[owner];
        let x = actor.position[0];
        if self.actors.iter().any(|a| {
            a.side != actor.side
                && a.availability != crate::ActorAvailability::Absent
                && crate::distance::planar_gap(a.position, actor.position) <= nearby
        }) {
            return 0;
        }
        self.live_side(owner, true)
            .filter(|&id| self.actors[id].position[0] < x && !self.is_hosted(id))
            .count()
    }

    fn live_side(&self, owner: ActorId, allies: bool) -> impl Iterator<Item = ActorId> + '_ {
        let side = self.actors[owner].side;
        self.actor_ids().filter(move |&id| {
            let a = &self.actors[id];
            (a.side == side) == allies && a.available()
        })
    }

    fn enemy_choice_eligibility(
        &self,
        definition: &EnemyDecisionDefinition,
        pool: TargetPool<'_>,
        index: EnemyChoiceId,
        mode: ChoiceMode,
        random: &mut crate::Random,
    ) -> ChoiceEligibility {
        use resonance_content::battle_action::EnemyPredicate::*;
        let owner = pool.owner;
        let row = &definition.choices[index.0];
        let needs = &row.requirements;
        // Every probe selects a candidate before testing range or requirements.
        // The winning row selects its recipient separately.
        let strategy = row.target_policy.unwrap_or(definition.strategy);
        let Some(target) = pool.select(strategy, row.target_allies, &mut || random.next_u16())
        else {
            return Unavailable;
        };
        let actor = &self.actors[owner];
        let runtime = &self.runtime[owner];
        // Rear attacks check the slot ordinal. Finishers check the row that spent the gauge.
        let history = match mode {
            BackRow(slot) if !needs.overlimit_finisher => EnemyChoiceId(slot),
            _ => index,
        };
        let allies = || self.live_side(owner, true);
        let meets =
            |predicate: &resonance_content::battle_action::EnemyPredicate<u32>| match *predicate {
                AlliesAtLeast(n) => allies().count() >= usize::from(n),
                SceneAvailable => !self.spell_scene_active(actor.side),
                DoNotRepeat => runtime.last_executed_enemy_row != Some(history),
                OriginDistance { minimum, maximum } => {
                    within(actor.position[0].hypot(actor.position[2]), minimum, maximum)
                }
                OpponentCount { minimum, maximum } => {
                    within(self.live_side(owner, false).count(), minimum, maximum)
                }
                TargetAttacking => self.activity(target) == Activity::Action,
                AllyAbsent(enemy) => !allies().any(|id| {
                    id != owner && self.enemy_decision(id).is_ok_and(|d| d.enemy_id.0 == enemy)
                }),
            };
        if definition.disabled_choices.contains(&index)
            || self.defense_arm_waiting(owner)
            || !self.enemy_behavior_allows_choice(owner, index)
            || !self.enemy_finisher_available(owner, row)
            || needs.once_per_battle && runtime.used_enemy_choices.contains(&history)
            || actor.tp < row.tp
            || u32::from(actor.tp) < self.action_quote(owner, row.action)
            || needs.target_guarding && self.activity(target) != Activity::Guarding
            || needs.followup_only && !matches!(mode, Followup { .. })
            || needs.followup_requires_hit && matches!(mode, Followup { hit: false })
            || needs
                .max_enemies
                .is_some_and(|max| allies().count() > usize::from(max))
            || !needs.difficulty.contains(&(definition.difficulty as u8))
            || needs
                .hp_percent
                .is_some_and(|max| actor.hp_percent() > i16::from(max))
            || !needs.predicates.iter().all(meets)
        {
            return Unavailable;
        }

        // Range uses the truncated body gap to the retained opponent.
        let gap = self.body_gap(owner, runtime.target).trunc();
        let [min, max] = row.range;
        if within(gap, Some(min), (max != 0).then_some(max)) {
            Eligible
        } else {
            OutOfRange
        }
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
            if self.actors[target].side == self.actors[owner].side {
                self.runtime[owner].support_target = target;
            } else {
                self.runtime[owner].support_target = owner;
                self.set_decision_target(owner, target)?;
            }
            self.actors[owner].guard.enemy_chance = guard_chance;
        }
        Ok(recipient)
    }

    pub(crate) fn choose_enemy_action(&mut self, owner: ActorId) -> Result<Option<EnemyChoiceId>> {
        if self
            .target(owner)
            .is_none_or(|target| self.actors[target].side == self.actors[owner].side)
        {
            let Some(opponent) = self.decision_target(owner, TargetPolicy::Nearest)? else {
                return Ok(None);
            };
            self.set_decision_target(owner, opponent)?;
        }
        let selected = self.sample_decision(|b, r| b.choose_enemy_row(owner, None, None, r))?;
        self.runtime[owner].enemy_choice = selected;
        if let Some(index) = selected {
            let Some(target) = self.select_enemy_recipient(owner, index, None)? else {
                self.runtime[owner].enemy_choice = None;
                return Ok(None);
            };
            let direction = crate::distance::planar_direction(
                self.actors[target].position,
                self.actors[owner].position,
                self.actors[owner].movement.target_direction,
            );
            self.actors[owner].movement.target_direction = direction;
        }
        Ok(selected)
    }

    pub(crate) fn refresh_enemy_choice(&mut self, owner: ActorId) {
        let runtime = &self.runtime[owner];
        if runtime.task().action().is_some()
            || runtime
                .enemy_choice
                .is_none_or(|row| self.enemy_behavior_allows_choice(owner, row))
        {
            return;
        }
        let approaching = runtime.task().approach().is_some();
        self.runtime[owner].enemy_choice = None;
        if approaching {
            self.cancel_approach(owner.index());
        }
    }

    fn back_row(&self, owner: ActorId, definition: &EnemyDecisionDefinition) -> bool {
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

        self.enemy_waiting_rank(owner, engagement.nearby) >= cap
    }

    fn choose_enemy_row(
        &self,
        owner: ActorId,
        next_group: Option<u8>,
        recorded: Option<(u16, Option<u16>)>,
        random: &mut crate::Random,
    ) -> Result<Option<EnemyChoiceId>> {
        let definition = self.enemy_decision(owner)?;
        // A reserve with no assigned rear slot does not inspect the roster. A
        // missed threshold still consumes its draw, before any targeting probe.
        let rear = if next_group.is_none() && self.back_row(owner, definition) {
            if definition.back_row.is_empty() {
                return Ok(None);
            }
            let draw = u64::from(random.next_u16() % definition.engagement.back_row_roll.get());
            let mut end = 0;
            let Some(first) = definition.back_row.iter().position(|&(_, weight)| {
                end += u64::from(weight);
                draw < end
            }) else {
                return Ok(None);
            };
            Some(first)
        } else {
            None
        };
        let roster = self.target_roster();
        let pool = TargetPool::new(&roster, owner)?;
        let mut probe =
            |index, mode| self.enemy_choice_eligibility(definition, pool, index, mode, random);
        if let Some(first) = rear {
            // An unavailable choice passes its roll to the next eligible slot.
            let mut slots = definition.back_row.iter().enumerate().skip(first);
            return Ok(slots.find_map(|(slot, &(id, _))| {
                (probe(id, BackRow(slot)) == Eligible).then_some(id)
            }));
        }

        let rows = || {
            definition
                .choices
                .iter()
                .enumerate()
                .map(|(i, row)| (EnemyChoiceId(i), row))
        };
        if next_group.is_none() {
            // Priority has its own pass. If it fails, probe every row again.
            for (id, row) in rows() {
                if row.requirements.priority && probe(id, Opening) == Eligible {
                    return Ok(Some(id));
                }
            }
        }
        // Group zero starts a chain with opening weights and requirements. Later
        // links draw uniformly. Check membership after targeting, preserving RNG order.
        let group = next_group.filter(|&n| n > 1);
        let mode = if group.is_some() {
            Followup {
                hit: self.runtime[owner].enemy_effective_hit,
            }
        } else {
            Opening
        };
        let mut candidates = Vec::new();
        let mut fallback = None;
        let mut total = 0;
        for (index, row) in rows() {
            let eligibility = probe(index, mode);
            // Basic opening actions may close a gap outside the selection range.
            if next_group.is_none() && index.0 == 0 && eligibility != Unavailable {
                fallback = Some(index);
            }
            if eligibility == Eligible && group.is_none_or(|n| row.chain_group == n) {
                total += group.map_or(u64::from(row.weight), |_| 1);
                candidates.push((index, total, row.requirements.priority));
            }
        }
        if total == 0 {
            requirements!("selection draw has no eligible chain" =>
                recorded.is_none_or(|input| input.1.is_none())
            );
            return Ok(fallback);
        }
        // Opening draws can cover expanded mod tables. Chains always draw a u16.
        let draw = match recorded {
            Some((_, draw)) => {
                u64::from(draw.context("enemy chain selection lacks its observed draw")?)
            }
            None if next_group.is_none() && total > 1 << 16 => random.next_u64(),
            None => u64::from(random.next_u16()),
        } % total;
        // Priority also applies when the weighted scan reaches that row.
        Ok(candidates
            .into_iter()
            .find_map(|(id, end, priority)| (draw < end || priority).then_some(id)))
    }

    /// Record the admitted row and return its Over Limit cost.
    pub(crate) fn record_enemy_action(&mut self, actor: ActorId, action: ActionKey) -> bool {
        let Some(definition) = &self.prepared.actor_setup[actor].enemy_decision else {
            return false;
        };
        let runtime = &mut self.runtime[actor];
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
        requirements!("chain inputs already installed" => self.fixture_enemy_chains.is_none());
        let count = self.enemy_decision(actor)?.choices.len();
        let mut previous = 0;
        for input in &mut inputs {
            requirements!("invalid ordered enemy chain input" =>
                input.actor == actor, input.row.0 < count, input.clock > previous
            );
            previous = input.clock;
            input.clock = input
                .clock
                .checked_add(origin)
                .context("chain input clock overflow")?;
        }
        self.prepared.actor_setup[actor]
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
        self.runtime[actor].enemy_choice
    }

    #[cfg(feature = "test-support")]
    pub fn select_fixture_enemy_row(
        &mut self,
        actor: ActorId,
        row: EnemyChoiceId,
    ) -> Result<ActionKey> {
        let action = self
            .enemy_decision(actor)?
            .choices
            .get(row.0)
            .context("unknown observed enemy row")?
            .action;
        self.runtime[actor].enemy_choice = Some(row);
        // An independent selection begins a new attack chain, even without travel.
        self.actors[actor].attack_power = 100;
        Ok(action)
    }

    #[cfg(feature = "test-support")]
    pub fn finish_fixture_enemy_chains(&self) -> Result<()> {
        requirements!("unused enemy chain inputs" =>
            self.fixture_enemy_chains.as_ref().is_none_or(|inputs| inputs.is_empty())
        );
        Ok(())
    }

    pub(crate) fn chain_enemy(
        &mut self,
        id: crate::ActionId,
        sequence: &mut crate::action::Sequence,
        cues: &mut Vec<Cue>,
    ) -> Result<bool> {
        // Escape suppresses followup decisions and their random draws.
        if self.escape_ending_phase() {
            return Ok(false);
        }
        let actor = sequence.actor;
        if self.actors[actor].control != Control::Enemy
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
        let Some(index) = self.runtime[actor].enemy_choice else {
            return Ok(false);
        };
        let row = &self.enemy_decision(actor)?.choices[index.0];
        let chance = row.followup_chance;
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
                "enemy chain decision differs: expected actor {:?}, row {}, combat tick {}; \
                 observed actor {:?}, row {}, combat tick {}",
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
            requirements!("unused chain selection draw" =>
                recorded.is_none_or(|input| input.1.is_none())
            );
            return Ok(false);
        }
        let Some(index) =
            self.sample_decision(|b, r| b.choose_enemy_row(actor, Some(group), recorded, r))?
        else {
            return Ok(false);
        };
        let Some(target) = self.select_enemy_recipient(actor, index, Some(sequence.target))? else {
            return Ok(false);
        };
        let action = self.enemy_decision(actor)?.choices[index.0].action;
        self.runtime[actor].enemy_choice = Some(index);
        self.start_admitted_action(actor.request(action, target), cues)?;
        if matches!(self.prepared.actions[action].execution, Attack(_)) {
            self.actors[actor].reduce_chain_power();
        }
        cues.push(Cue::Completed { action: id });
        Ok(true)
    }

    pub(crate) fn record_enemy_contact(
        &mut self,
        owner: ActorId,
        result: crate::HitResult,
        defeated: bool,
    ) {
        self.runtime[owner].enemy_effective_hit |=
            (result.is_unblocked_damage() && !result.suppresses_reaction()) || defeated;
    }

    pub(crate) fn update_enemy_overrides(&mut self, actor: ActorId) {
        let Some(definition) = self.prepared.actor_setup[actor].enemy_decision.as_ref() else {
            return;
        };
        if let Some(rule) = definition.cast_override
            && self.runtime[actor].enemy_cast_base_ticks.is_none()
            && definition.difficulty as u8 >= rule.minimum_difficulty
            && self.live_side(actor, true).count() == usize::from(rule.allies_remaining)
        {
            self.runtime[actor].enemy_cast_base_ticks = Some(rule.base_ticks);
        }
        let Some(value) = definition.walk_override else {
            return;
        };
        if self.runtime[actor].enemy_walk_override.is_none()
            && self.actors[actor].hp_percent() <= i16::from(value.hp_percent)
        {
            self.runtime[actor].enemy_walk_override = Some(value.speed);
            let (clip, replacement) = value.motion_alias;
            self.model_requests
                .push(crate::ModelRequest::MotionAliases {
                    actor,
                    aliases: [(clip, Some(replacement))].into(),
                });
            if self.runtime[actor].task().approach().is_some() {
                self.movement_pose(
                    actor,
                    definition.walk_motion,
                    0.5,
                    crate::control::RUN_BLEND_TICKS,
                    true,
                );
            }
        }
    }

    pub(crate) fn advance_enemy_ai(&mut self, owner: ActorId, cues: &mut Vec<Cue>) -> Result<()> {
        if self.defense_arm_waiting(owner)
            || self.is_hosted(owner)
            || !self.decision_ready(owner)
            || !self.actors[owner].movement.hover_ready()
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
        let request = owner.request(action, target);
        if matches!(self.prepared.actions[action].execution, LeaveArena) {
            return self.start_admitted_action(request, cues);
        }
        let state = &self.runtime[owner];
        let parameters = definition.approach_parameters(row, state.enemy_walk_override);
        let ally = definition
            .targets_allies(row)
            .then_some(state.support_target);
        self.begin_approach(owner, target, Directed(action, parameters, ally))?;
        Ok(())
    }
}

#[cfg(test)]
mod tests;
