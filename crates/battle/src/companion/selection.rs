//! Autonomous selection. This module cannot mutate a Battle: its only mutable
//! input is the explicitly supplied gameplay random stream.
use super::{PositionStrategy, ResolvedPolicy};
use crate::NormalAttack::{Finisher, Low, Neutral, Rising, Thrust};
use crate::action_selection::BufferedAction;
use crate::conditions::{Buff, Cure};
use crate::control::NormalState::{self, Attack};
use crate::{
    ActionRequest, Actor, ActorId, NormalAttack, PreparedTechnique, Random, TechniqueTarget,
};
use anyhow::Result;

#[derive(Debug, Clone, Copy)]
pub(super) enum OpeningAction {
    None,
    Formation,
    Action {
        opponent: ActorId,
        request: ActionRequest,
    },
}
#[derive(Debug, Clone, Copy)]
pub(super) struct OpeningDecision {
    pub target_visits: [Option<ActorId>; 2],
    pub action: OpeningAction,
}

enum Support {
    Revival,
    Healing,
    Condition(Option<Cure>),
}

pub(super) struct Selection<'a, 'r> {
    pub battle: &'a crate::Battle,
    pub owner: ActorId,
    pub policy: ResolvedPolicy,
    pub random: &'r mut Random,
}

impl Selection<'_, '_> {
    fn request(&self, action: crate::ActionKey, target: ActorId) -> ActionRequest {
        ActionRequest {
            actor: self.owner,
            action,
            target,
        }
    }

    fn allies(&self) -> impl Iterator<Item = (ActorId, &Actor)> {
        let side = self.battle.actors[self.owner.index()].side;
        self.battle
            .actors
            .iter()
            .enumerate()
            .filter(move |(_, actor)| actor.side == side)
            .map(|(index, actor)| (ActorId(index as u8), actor))
    }

    fn summons_only(&self) -> bool {
        self.policy.tactics.overlimit_summons_only
            && self.battle.actors[self.owner.index()].overlimit.is_active()
    }

    pub(super) fn techniques(&self) -> impl Iterator<Item = &PreparedTechnique> {
        self.battle.prepared.actor_setup[self.owner.index()]
            .techniques
            .as_slice()
            .iter()
            .filter(|row| {
                self.battle.prepared.special_guard(self.owner) != Some(row.action)
                    && self.battle.technique_ready(self.owner, row.action)
                    && self.battle.technique_enabled(self.owner, row.action)
                    && (!self.summons_only() || row.capabilities.summon)
            })
    }

    fn can_open(&self, row: &PreparedTechnique) -> bool {
        self.battle
            .action_candidate(self.owner, row.action, row.ai_range)
            .is_ok()
    }

    pub(super) fn opening(&mut self) -> Result<OpeningDecision> {
        let battle = self.battle;
        let owner = self.owner;
        let strategy = self.policy;
        let mut decision = OpeningDecision {
            target_visits: [None; 2],
            action: OpeningAction::None,
        };
        if strategy.position == PositionStrategy::HoldPosition {
            decision.action = OpeningAction::Formation;
            return Ok(decision);
        }
        let mut targets = battle.target_roster();
        let Some(first) =
            crate::target::select_target(&targets, owner, strategy.target, &mut || {
                self.random.next_u16()
            })?
        else {
            return Ok(decision);
        };
        decision.target_visits[0] = Some(first);
        targets[owner.index()].target = Some(first);
        let limits = strategy.limits;
        let support = if strategy.idle_techniques {
            self.revival()
                .or_else(|| self.healing(limits.healing_threshold_percent))
                .or_else(|| self.condition_category(Some(Cure::Physical)))
                .or_else(|| self.condition_category(Some(Cure::AntiMagic)))
                .or_else(|| {
                    if battle.prepared.companion_level_advantage <= limits.buff_max_level_advantage
                    {
                        self.condition_category(None)
                    } else {
                        None
                    }
                })
        } else {
            None
        };
        let action = match support {
            Some(action) => Some(action),
            None if self.prefers_normal_opening() => None,
            None => self.offensive_opening_choice(first),
        };
        if let Some(request) = action {
            decision.action = OpeningAction::Action {
                opponent: first,
                request,
            };
            return Ok(decision);
        }
        // Normal fallback and ranged waiting perform their own target visit.
        let Some(opponent) =
            crate::target::select_target(&targets, owner, strategy.target, &mut || {
                self.random.next_u16()
            })?
        else {
            return Ok(decision);
        };
        decision.target_visits[1] = Some(opponent);
        decision.action = if strategy.position.is_ranged()
            && self.battle.actors[self.owner.index()].tp_percent()
                > i16::from(limits.idle_tp_reserve_percent)
            && self.can_wait_at_range(opponent)
            && battle
                .actors
                .iter()
                .filter(|actor| actor.side == crate::Side::Party && actor.available())
                .count()
                > 1
        {
            OpeningAction::Formation
        } else {
            OpeningAction::Action {
                opponent,
                request: self.normal_choice(opponent),
            }
        };
        Ok(decision)
    }

    pub(super) fn combo(&mut self, normal: Option<NormalState>) -> Option<BufferedAction> {
        let battle = self.battle;
        let owner = self.owner;
        let target = battle.runtime[owner.index()].target;
        let combo = battle.runtime[owner.index()].combo;
        if let Some(action) = self.offensive_combo_choice(target, normal)
            && battle.player_ground_attack(owner, action)
            && battle.chain_count_available(owner, combo.normal_links)
        {
            return Some(BufferedAction::Technique(action));
        }
        let normal = normal?;
        let control = battle.prepared.actor_setup[owner.index()]
            .control
            .as_deref()
            .unwrap();
        let equipment = &battle.actors[self.owner.index()].equipment;
        if combo.normal_links + 1 >= equipment.normal_combo_limit
            || normal.airborne() && !equipment.combo_traits.sky_combo
        {
            return None;
        }
        let continuation = normal.continuations(control, equipment.combo_traits.jump_combo);
        let neutral = matches!(normal, Attack(Neutral));
        let tactics = self.policy.tactics;
        let mut selected = loop {
            let choice = NormalAttack::ALL[usize::from(self.random.next_u16()) % 5];
            if choice != Rising
                || self.battle.actors[target.index()].position[1]
                    >= self.policy.normal_selection.airborne_target_height
            {
                break choice;
            }
        };
        if neutral && selected != Rising {
            selected = tactics.neutral_followup.unwrap_or(selected);
        }
        let next = if continuation.directions & (1 << selected as u8) != 0 {
            selected
        } else {
            let fallback = continuation.fallback?;
            if neutral && fallback == Finisher {
                tactics.neutral_finisher_fallback.unwrap_or(fallback)
            } else {
                fallback
            }
        };
        let action = control.normals[next as usize].action;
        (combo.history.is_empty()
            && battle
                .action_candidate(
                    self.owner,
                    action,
                    battle.selection_range(self.owner, action),
                )
                .is_ok())
        .then_some(BufferedAction::Normal(next))
    }

    pub(super) fn revival(&mut self) -> Option<ActionRequest> {
        let mut fallen: Vec<_> = self
            .allies()
            .filter(|(_, actor)| actor.availability == crate::ActorAvailability::Dead)
            .map(|(id, _)| id)
            .collect();
        // Retail draws a fallen target even when the leader wins or no spell is ready.
        let sampled = sample(&fallen, self.random)?;
        let leader = self.battle.preferred_party_leader();
        fallen.sort_unstable_by_key(|&id| (Some(id) != leader, id != sampled));
        let group = fallen.len() >= 2;
        fallen
            .into_iter()
            .find_map(|target| self.support_spell(target, Support::Revival, group))
    }

    fn healing(&mut self, threshold: u8) -> Option<ActionRequest> {
        let actors = &self.battle.actors;
        let mut wounded: Vec<_> = self
            .allies()
            .filter(|(_, actor)| {
                actor.available()
                    && actor.hp < actor.hp_recovery_cap()
                    && actor.hp_percent() <= i16::from(threshold)
            })
            .map(|(id, _)| id)
            .collect();
        // Prefer a martial self-heal.
        if wounded.contains(&self.owner)
            && let Some(row) = self.techniques().copied().find(|row| {
                row.capabilities.target == TechniqueTarget::SelfTarget
                    && !row.capabilities.revives
                    && !row.capabilities.spell
                    && self
                        .battle
                        .autonomous_technique(self.owner, *row)
                        .is_some_and(|effective| effective.capabilities.healing)
                    && self.can_open(row)
            })
        {
            return Some(self.request(row.action, self.owner));
        }
        let group = wounded.len() >= 2;
        wounded
            .sort_unstable_by_key(|&id| (actors[id.index()].hp_percent(), std::cmp::Reverse(id)));
        wounded
            .into_iter()
            .find_map(|target| self.support_spell(target, Support::Healing, group))
    }

    fn condition_category(&mut self, category: Option<Cure>) -> Option<ActionRequest> {
        let targets: Vec<_> = self
            .allies()
            .filter(|(_, actor)| match category {
                Some(cure) => actor.conditions.needs_cure(cure),
                None => actor.available(),
            })
            .map(|(id, _)| id)
            .collect();
        let target = sample(&targets, self.random)?;
        self.support_spell(target, Support::Condition(category), targets.len() >= 2)
    }

    fn support_spell(
        &mut self,
        target: ActorId,
        need: Support,
        prefer_group: bool,
    ) -> Option<ActionRequest> {
        use crate::RecoveryBenefit::{Hp, HpByDistance, Restore, ReviveByDistance};
        let heals = |benefit: &crate::SpellBenefit| {
            matches!(
                benefit,
                crate::SpellBenefit::Recovery(
                    Hp { .. } | HpByDistance { .. } | Restore { .. } | ReviveByDistance(_)
                )
            )
        };
        let actors = &self.battle.actors;
        let mut choices = Vec::new();
        for row in self.techniques() {
            // Check the actual spell's coverage but issue the affordable base command.
            let Some(effective) = self.battle.autonomous_technique(self.owner, *row) else {
                continue;
            };
            let caps = effective.capabilities;
            if (matches!(need, Support::Healing) && !caps.healing) || !self.can_open(row) {
                continue;
            }
            let selected = match caps.target {
                TechniqueTarget::Ally => target,
                TechniqueTarget::SelfTarget => self.owner,
                _ => continue,
            };
            if !self
                .battle
                .prepared_target_eligible(self.owner, &effective, selected)
            {
                continue;
            }
            let Some(cast) = self.battle.prepared.casting(effective.action) else {
                continue;
            };
            let request = self.request(row.action, selected);
            let center = cast
                .release
                .recovery_center(&actors[self.owner.index()], &actors[selected.index()]);
            let useful = cast.release.recovery.iter().any(|pulse| {
                let reaches = |id: ActorId| {
                    let actor = &actors[id.index()];
                    pulse.allied()
                        && pulse.accepts(actor)
                        && pulse.covers(self.owner, selected, center, id, actor)
                };
                match need {
                    Support::Revival => reaches(target),
                    Support::Healing => reaches(target) && pulse.benefits.iter().any(heals),
                    Support::Condition(category) => self.allies().any(|(id, actor)| {
                        reaches(id)
                            && pulse.benefits.iter().any(|&benefit| {
                                condition_benefit_needed(actor, actors, category, benefit)
                            })
                    }),
                }
            });
            if useful {
                choices.push((caps.ai_target_scope, request));
            }
        }
        let group = prefer_group && choices.iter().any(|(scope, _)| scope.group());
        choices.retain(|(scope, _)| if group { scope.group() } else { scope.single() });
        sample(&choices, self.random).map(|(_, request)| request)
    }

    fn battle_form(&self) -> bool {
        self.battle.prepared.actor_setup[self.owner.index()].battle_form
    }

    fn can_wait_at_range(&self, opponent: ActorId) -> bool {
        if !self.battle_form() {
            return self.techniques().next().is_some();
        }
        // A form can lose its only ranged opener to an elemental change.
        self.policy.idle_techniques && self.opening_candidates(opponent).next().is_some()
    }

    fn opening_candidates(&self, target: ActorId) -> impl Iterator<Item = PreparedTechnique> {
        self.offensive_candidates(target).filter(move |row| {
            self.policy
                .opening_weapon
                .is_none_or(|v| v == row.capabilities.uses_weapon_reach)
                && self
                    .policy
                    .opening_spell
                    .is_none_or(|v| v == row.capabilities.spell)
                && self.can_open(row)
        })
    }

    pub(super) fn offensive_opening_choice(&mut self, target: ActorId) -> Option<ActionRequest> {
        let battle = self.battle;
        let owner = self.owner;
        let strategy = self.policy;
        let limits = strategy.limits;
        let reserve_reached = strategy.position != PositionStrategy::SkillsAndMagic
            && battle.actors[owner.index()].tp_percent() <= i16::from(limits.tp_reserve_percent);
        if !strategy.idle_techniques || !strategy.reduced_offense && reserve_reached {
            return None;
        }
        let opponent = &battle.actors[target.index()];
        let mut choices: Vec<_> = self.opening_candidates(target).collect();
        if opponent.weakness_known
            && self.battle.prepared.companion_level_advantage <= 2
            && choices
                .iter()
                .any(|row| opponent.affinity(row.element) == crate::Affinity::Weak)
        {
            choices.retain(|row| opponent.affinity(row.element) == crate::Affinity::Weak);
        }

        let choice = sample(&choices, self.random)?;
        // Moderation, healing and support policies reduce offensive use below
        // their reserve instead of refusing every affordable technique.
        let summons_only = self.summons_only();
        if reserve_reached && !summons_only && self.random.next_u16() % 100 >= 25 {
            return None;
        }
        let capabilities = choice.capabilities;
        // Ordinary melee techniques remain available at the combo boundary;
        // ranged techniques and spells can also open a new action.
        let allowed = !capabilities.uses_weapon_reach
            || capabilities.spell
            || strategy.position == PositionStrategy::SkillsAndMagic
            || strategy.tactics.allow_melee_openers
            || summons_only;
        allowed.then(|| self.request(choice.action, target))
    }

    pub(super) fn offensive_candidates(
        &self,
        target: ActorId,
    ) -> impl Iterator<Item = PreparedTechnique> {
        let opponent = &self.battle.actors[target.index()];
        let owner = &self.battle.actors[self.owner.index()];
        let inherited = self
            .battle_form()
            .then(|| crate::damage::resolve_element(crate::HitElement::Inherited, owner))
            .flatten();
        self.techniques()
            .filter_map(move |row| {
                // Score the altered arte, but submit the original command.
                let effective = if self.battle_form()
                    && let Some(output) = self.battle.attack_finisher(self.owner, row.action)
                {
                    *self.battle.prepared.technique(self.owner, output)?
                } else {
                    self.battle.autonomous_technique(self.owner, *row)?
                };
                if effective.capabilities.target == TechniqueTarget::Enemy
                    && !self
                        .battle
                        .prepared_target_eligible(self.owner, &effective, target)
                {
                    return None;
                }
                Some(PreparedTechnique {
                    action: row.action,
                    element: effective.element.or(inherited),
                    ..effective
                })
            })
            .filter(|row| row.capabilities.offensive && row.capabilities.ai_target_scope.single())
            .filter(move |row| {
                !opponent.resistance_known
                    || !matches!(
                        opponent.affinity(row.element),
                        crate::Affinity::Absorb | crate::Affinity::Immune
                    )
            })
    }

    pub(super) fn offensive_combo_admitted(&mut self, normal: Option<NormalState>) -> bool {
        let owner = self.owner;
        let strategy = self.policy;
        let actor = &self.battle.actors[owner.index()];
        let low_tp = actor.tp_percent() <= i16::from(strategy.limits.tp_reserve_percent);
        let unrestricted = strategy.position == PositionStrategy::SkillsAndMagic;
        if !unrestricted && !strategy.reduced_offense && low_tp {
            return false;
        }
        if unrestricted || self.summons_only() {
            return true;
        }
        let throwing = strategy.tactics.throws.is_some_and(|throws| {
            matches!(normal, Some(Attack(role)) if role == throws.ground || role == throws.flying)
        });
        // Preserve the two throw visits around the ordinary gate: each draw
        // happens only if all earlier paths have rejected the continuation.
        if throwing && (!low_tp || self.random.next_u16() % 100 < 50) {
            return true;
        }
        let links = self.battle.runtime[owner.index()].combo.normal_links;
        let last_normal = links >= actor.equipment.normal_combo_limit.saturating_sub(1);
        // A form can run out of legal arte links before it runs out of normals.
        let last_link = self.battle_form()
            && self.battle.chain_count_available(owner, links)
            && !self
                .battle
                .chain_count_available(owner, links.saturating_add(1));
        let ordinary = if last_normal || last_link {
            !low_tp || self.random.next_u16() % 100 < 25
        } else {
            let level = actor.equipment.stats.level;
            level < 30
                && self
                    .random
                    .next_u16()
                    .is_multiple_of(u16::from(level / 2 + 1))
        };
        ordinary || throwing && (!low_tp || self.random.next_u16() % 100 < 50)
    }

    fn offensive_combo_choice(
        &mut self,
        target: ActorId,
        normal: Option<NormalState>,
    ) -> Option<crate::ActionKey> {
        let form = self.battle_form();
        if form {
            // Explicit orders have already been handled. Do Not Use also
            // blocks random form artes in the Skills and Magic position.
            if !self.policy.idle_techniques {
                return None;
            }
            if let Some(action) = self.battle.overlimit_finisher(self.owner) {
                return self
                    .battle
                    .chain_descriptor_available_at(self.owner, action, *self.random, None)
                    .then_some(action);
            }
        }
        if !self.offensive_combo_admitted(normal) {
            return None;
        }
        // A form's basic arte can chain on a miss, but its finishers require a hit.
        let combo = &self.battle.runtime[self.owner.index()].combo;
        let allow_finisher = !form || combo.confirmed_contact;
        let candidates: Vec<_> = self
            .offensive_candidates(target)
            .filter(|row| {
                allow_finisher || row.capabilities.family != Some(crate::ArteFamily::Finisher)
            })
            .collect();
        let can_change = candidates.iter().any(|row| {
            matches!(
                &self.battle.prepared.actions[row.action].execution,
                crate::ActionExecution::Attack(attack) if attack.entry.is_some()
            )
        });
        let mut choices: Vec<&PreparedTechnique> = Vec::with_capacity(candidates.len());
        for _ in 0..(100 * 9) {
            // Admission rolls luck after the sample. A spell retry shifts that
            // roll again, while an empty candidate set must spend no draw.
            if choices.is_empty() || can_change {
                let mut after_sample = *self.random;
                after_sample.next_u16();
                choices.clear();
                choices.extend(candidates.iter().filter(|row| {
                    self.battle.chain_descriptor_available_at(
                        self.owner,
                        row.action,
                        after_sample,
                        None,
                    )
                }));
            }
            let choice = sample(&choices, self.random)?;
            if !choice.capabilities.spell {
                return Some(choice.action);
            }
        }
        None
    }

    pub(super) fn normal_choice(&mut self, target: ActorId) -> ActionRequest {
        let battle = self.battle;
        let definition = self.battle.prepared.actor_setup[self.owner.index()]
            .control
            .as_deref()
            .unwrap();
        let roll = usize::from(self.random.next_u16()) % 4;
        let selection = [Neutral, Rising, Thrust, Low][roll];
        let selection = select_normal(
            &battle.actors[self.owner.index()],
            &battle.actors[target.index()],
            self.policy,
            selection,
            || battle.body_gap(self.owner, target),
        );
        self.request(definition.normals[selection as usize].action, target)
    }

    pub(super) fn prefers_normal_opening(&self) -> bool {
        let owner = self.owner;
        let strategy = self.policy;
        !strategy.position.is_ranged()
            && strategy.position != PositionStrategy::SkillsAndMagic
            && strategy
                .tactics
                .normal_opening_min_hp_percent
                .is_some_and(|hp| self.battle.actors[owner.index()].hp_percent() >= i16::from(hp))
    }
}

fn condition_benefit_needed(
    actor: &Actor,
    actors: &[Actor],
    category: Option<Cure>,
    benefit: crate::SpellBenefit,
) -> bool {
    use crate::{RecoveryBenefit as Benefit, SpellBenefit::Recovery};
    if !benefit.accepts(actor) {
        return false;
    }
    if let Some(category) = category {
        let eligible = actor
            .conditions
            .base()
            .intersection(category.eligible_conditions());
        return benefit
            .cure()
            .is_some_and(|cure| cure.eligible_base(eligible));
    }
    match benefit {
        Recovery(Benefit::Stat { condition, .. }) => {
            !crate::conditions::MAGICAL_AILMENTS.contains(condition)
                && !actor.conditions.rejects(condition)
                && !actor.conditions.effective().contains(condition)
        }
        Recovery(Benefit::Revive { .. }) => {
            actor.available() && actor.conditions.needs_buff(Buff::Revive)
        }
        Recovery(Benefit::Haste { percent, .. }) => percent > 0 && actor.haste.remaining() == 0,
        _ => benefit.buff().is_some_and(|buff| {
            actor.conditions.needs_buff(buff)
                && match buff {
                    Buff::Enchant { element, .. } => actors.iter().any(|foe| {
                        foe.side != actor.side
                            && foe.weakness_known
                            && foe.affinity(Some(element)) == crate::Affinity::Weak
                    }),
                    _ => true,
                }
        }),
    }
}

/// Approach ticks inspect height first. Only the close-range throw rule needs
/// geometry after a grounded Rising normal needs reselection.
pub(super) fn approach(
    owner: &Actor,
    target: &Actor,
    policy: ResolvedPolicy,
    previous: NormalAttack,
    random: &mut Random,
    body_gap: impl FnOnce() -> f32,
) -> Option<NormalAttack> {
    let airborne = target.position[1] >= policy.normal_selection.airborne_target_height;
    if airborne && previous != Rising {
        return Some(Rising);
    }
    if airborne || previous != Rising {
        return None;
    }
    let next = loop {
        let next = NormalAttack::ALL[usize::from(random.next_u16()) % 4];
        if next != Rising {
            break next;
        }
    };
    Some(select_normal(owner, target, policy, next, body_gap))
}

fn select_normal(
    owner: &Actor,
    target: &Actor,
    policy: ResolvedPolicy,
    requested: NormalAttack,
    body_gap: impl FnOnce() -> f32,
) -> NormalAttack {
    let Some(throws) = policy.tactics.throws else {
        return requested;
    };
    let selected = match policy.position {
        PositionStrategy::Frontlines => Neutral,
        PositionStrategy::DontPursue
        | PositionStrategy::LongRangeSkills
        | PositionStrategy::LongRangeMagic => {
            if target.movement.flying {
                throws.flying
            } else {
                throws.ground
            }
        }
        _ => requested,
    };
    if target.position[1] < policy.normal_selection.airborne_target_height
        && owner.hp_percent() >= i16::from(throws.melee_min_hp_percent)
        && body_gap() < throws.melee_gap
    {
        Neutral
    } else {
        selected
    }
}

fn sample<T: Copy>(choices: &[T], random: &mut Random) -> Option<T> {
    (!choices.is_empty()).then(|| choices[usize::from(random.next_u16()) % choices.len()])
}
