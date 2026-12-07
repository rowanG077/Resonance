//! Autonomous selection. This module cannot mutate a Battle: its only mutable
//! input is the explicitly supplied gameplay random stream.
use super::{PositionStrategy, ResolvedPolicy};
use crate::NormalAttack::{Finisher, Neutral, Rising};
use crate::action_selection::BufferedAction;
use crate::conditions::{Buff, Cure};
use crate::control::NormalState::{self, Attack};
use crate::{
    ActionKey, ActionRequest, Actor,
    ActorAvailability::Dead,
    ActorId,
    Affinity::{Absorb, Immune, Weak},
    NormalAttack, PreparedTechnique, Random, RecoveryBenefit,
    TechniqueTarget::{Ally, Enemy, SelfTarget},
    release::BenefitExt,
};
use PositionStrategy::{Frontlines, SkillsAndMagic};
use anyhow::Result;

#[derive(Debug, Clone, Copy)]
pub(super) enum OpeningAction {
    None,
    Formation,
    Action(ActionRequest),
}
#[derive(Debug, Clone, Copy)]
pub(super) struct OpeningDecision {
    pub target_visits: [Option<ActorId>; 2],
    pub action: OpeningAction,
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum Choice {
    Support,
    Opening,
    Combo,
}

#[derive(Clone, Copy)]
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

impl<'a> Selection<'a, '_> {
    fn actor(&self) -> &'a Actor {
        &self.battle.actors[self.owner]
    }

    fn allies(&self) -> impl Iterator<Item = (ActorId, &'a Actor)> {
        let side = self.actor().side;
        self.battle
            .actor_ids()
            .zip(&self.battle.actors)
            .filter(move |(_, actor)| actor.side == side)
    }
    fn recipients(&self, eligible: impl Fn(&Actor) -> bool) -> Vec<ActorId> {
        self.allies()
            .filter_map(|(id, actor)| eligible(actor).then_some(id))
            .collect()
    }
    fn reserve_reached(&self) -> bool {
        self.policy.position != SkillsAndMagic
            && self.actor().tp_percent() <= i16::from(self.policy.limits.tp_reserve_percent)
    }

    fn summons_only(&self) -> bool {
        self.policy.tactics.overlimit_summons_only && self.actor().overlimit.is_active()
    }

    pub(super) fn techniques(&self) -> impl Iterator<Item = (PreparedTechnique, ActionKey)> {
        let (b, id) = (self.battle, self.owner);
        let guard = b.prepared.special_guard(id);
        let summons = self.summons_only();
        b.prepared_techniques(id).iter().filter_map(move |&row| {
            if guard == Some(row.action)
                || summons && !row.capabilities.summon
                || !b.technique_enabled(id, row.action)
                || !b.learned(id, &row)
            {
                return None;
            }
            Some((row, b.technique_readiness_for(id, row, None).ok()?))
        })
    }

    // Score the altered arte, submit its original command. Combo posture is
    // checked later against the random stream *after* sampling a candidate.
    fn candidates(
        &self,
        usage: Choice,
    ) -> impl Iterator<Item = (PreparedTechnique, PreparedTechnique)> {
        let (b, id) = (self.battle, self.owner);
        let opening = usage != Choice::Combo;
        let replace = usage != Choice::Support && self.battle_form();
        self.techniques().filter_map(move |(row, selected)| {
            if opening
                && (!b.enemy_action_available(id, row.action)
                    || !b.technique_posture_allows(id, row, false, None))
            {
                return None;
            }
            if selected != row.action && (opening || replace) {
                let finisher = *b.prepared.technique(id, selected)?;
                if replace {
                    return Some((row, finisher));
                }
            }
            Some((row, b.autonomous_technique(id, row)?))
        })
    }

    pub(super) fn opening(&mut self) -> Result<OpeningDecision> {
        use OpeningAction::{Action, Formation};
        let mut decision = OpeningDecision {
            target_visits: [None; 2],
            action: Formation,
        };
        if self.policy.position == PositionStrategy::HoldPosition {
            return Ok(decision);
        }
        let mut roster = self.battle.target_roster();
        for (pass, visit) in decision.target_visits.iter_mut().enumerate() {
            *visit = crate::select_target(&roster, self.owner, self.policy.target, &mut || {
                self.random.next_u16()
            })?;
            let Some(target) = *visit else {
                decision.action = OpeningAction::None;
                break;
            };
            // The fallback visit sees the opener's target, even on a failed opener.
            roster[self.owner.index()].target = *visit;
            if pass != 0 {
                if !self.can_wait_at_range(target) {
                    decision.action = Action(self.normal_choice(target));
                }
            } else if let Some(request) = self.support_opening().or_else(|| {
                if self.prefers_normal_opening() {
                    None
                } else {
                    self.offensive_opening_choice(target)
                }
            }) {
                decision.action = Action(request);
                break;
            }
        }
        Ok(decision)
    }

    fn support_opening(&mut self) -> Option<ActionRequest> {
        if !self.policy.idle_techniques {
            return None;
        }
        let limits = self.policy.limits;
        let buff =
            self.battle.prepared.companion_level_advantage <= limits.buff_max_level_advantage;
        self.revival()
            .or_else(|| self.healing(limits.healing_threshold_percent))
            .or_else(|| {
                [Some(Cure::Physical), Some(Cure::AntiMagic), None]
                    .into_iter()
                    .filter(|c| buff || c.is_some())
                    .find_map(|c| self.condition_category(c))
            })
    }

    pub(super) fn combo(&mut self, normal: Option<NormalState>) -> Option<BufferedAction> {
        let battle = self.battle;
        let owner = self.owner;
        let target = battle.runtime[owner].target;
        let combo = battle.runtime[owner].combo;
        if let Some(action) = self.offensive_combo_choice(target, normal)
            && battle.player_ground_attack(owner, action)
            && battle.chain_count_available(owner, combo.normal_links)
        {
            return Some(BufferedAction::Technique(action));
        }
        let normal = normal?;
        let control = battle.controls_for(owner);
        let continuation = battle.normal_chain(owner, normal)?;
        let neutral = matches!(normal, Attack(Neutral));
        let tactics = self.policy.tactics;
        let high = battle.actors[target].position[1]
            >= self.policy.normal_selection.airborne_target_height;
        let mut selected = draw_normal(self.random, 5, high);
        if neutral && selected != Rising {
            selected = tactics.neutral_followup.unwrap_or(selected);
        }
        if !continuation.permits(selected) {
            selected = continuation.fallback?;
            if neutral && selected == Finisher {
                selected = tactics.neutral_finisher_fallback.unwrap_or(selected);
            }
        }
        let action = control.normals[selected as usize].action;
        (combo.history.is_empty() && battle.action_admission(owner, action, false, None).is_ok())
            .then_some(BufferedAction::Normal(selected))
    }

    pub(super) fn revival(&mut self) -> Option<ActionRequest> {
        let mut fallen = self.recipients(|actor| actor.availability == Dead);
        // Retail draws a fallen target even when the leader wins or no spell is ready.
        let sampled = sample(&fallen, self.random)?;
        let leader = self.battle.preferred_party_leader();
        fallen.sort_unstable_by_key(|&id| (Some(id) != leader, id != sampled));
        self.preferred_support(fallen, Support::Revival)
    }
    fn preferred_support(&mut self, targets: Vec<ActorId>, need: Support) -> Option<ActionRequest> {
        let group = targets.len() >= 2;
        targets
            .into_iter()
            .find_map(|target| self.support_spell(target, need, group))
    }

    fn healing(&mut self, threshold: u8) -> Option<ActionRequest> {
        let actors = &self.battle.actors;
        let mut wounded = self.recipients(|actor| {
            actor.available()
                && actor.hp < actor.hp_recovery_cap()
                && actor.hp_percent() <= i16::from(threshold)
        });
        // Prefer a martial self-heal.
        if wounded.contains(&self.owner)
            && let Some((row, _)) = self.candidates(Choice::Support).find(|(row, selected)| {
                let c = row.capabilities;
                c.target == SelfTarget && !c.revives && !c.spell && selected.capabilities.healing
            })
        {
            return Some(self.owner.request(row.action, self.owner));
        }
        wounded.sort_unstable_by_key(|&id| (actors[id].hp_percent(), std::cmp::Reverse(id)));
        self.preferred_support(wounded, Support::Healing)
    }

    fn condition_category(&mut self, category: Option<Cure>) -> Option<ActionRequest> {
        let targets = self.recipients(|actor| match category {
            Some(cure) => actor.conditions.needs_cure(cure),
            None => actor.available(),
        });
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
        let heals = |benefit: &RecoveryBenefit| {
            matches!(
                benefit,
                Hp { .. } | HpByDistance { .. } | Restore { .. } | ReviveByDistance(_)
            )
        };
        let battle = self.battle;
        let actors = &battle.actors;
        let mut choices = Vec::new();
        for (row, effective) in self.candidates(Choice::Support) {
            let caps = effective.capabilities;
            let selected = match caps.target {
                Ally => target,
                SelfTarget => self.owner,
                _ => continue,
            };
            if matches!(need, Support::Healing) && !caps.healing
                || !battle.prepared_target_eligible(self.owner, &effective, selected)
            {
                continue;
            }
            let Some(cast) = battle.prepared.casting(effective.action) else {
                continue;
            };
            let request = self.owner.request(row.action, selected);
            let center = cast
                .release
                .recovery_center(self.actor(), &actors[selected]);
            let useful = cast.release.recovery.iter().any(|pulse| {
                let reaches = |id: ActorId| {
                    let actor = &actors[id];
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
        self.battle.prepared.actor_setup[self.owner].battle_form
    }

    fn can_wait_at_range(&self, opponent: ActorId) -> bool {
        let policy = self.policy;
        // A form can lose its only ranged opener to an elemental change.
        policy.position.is_ranged()
            && self.actor().tp_percent() > i16::from(policy.limits.idle_tp_reserve_percent)
            && if self.battle_form() {
                policy.idle_techniques
                    && self
                        .offensive_candidates(opponent, Choice::Opening)
                        .next()
                        .is_some()
            } else {
                self.techniques().next().is_some()
            }
            && self
                .battle
                .actors
                .iter()
                .filter(|a| a.side == crate::Side::Party && a.available())
                .nth(1)
                .is_some()
    }

    pub(super) fn offensive_opening_choice(&mut self, target: ActorId) -> Option<ActionRequest> {
        let strategy = self.policy;
        let reserve_reached = self.reserve_reached();
        if !strategy.idle_techniques || !strategy.reduced_offense && reserve_reached {
            return None;
        }
        let opponent = &self.battle.actors[target];
        let mut choices: Vec<_> = self.offensive_candidates(target, Choice::Opening).collect();
        let weak = |row: &PreparedTechnique| opponent.affinity(row.element) == Weak;
        if opponent.weakness_known
            && self.battle.prepared.companion_level_advantage <= 2
            && choices.iter().any(weak)
        {
            choices.retain(weak);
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
            || strategy.position == SkillsAndMagic
            || strategy.tactics.allow_melee_openers
            || summons_only;
        allowed.then(|| self.owner.request(choice.action, target))
    }

    pub(super) fn offensive_candidates(
        &self,
        target: ActorId,
        usage: Choice,
    ) -> impl Iterator<Item = PreparedTechnique> {
        let (battle, id) = (self.battle, self.owner);
        let opponent = &battle.actors[target];
        let form = self.battle_form();
        let inherited = if form {
            crate::damage::resolve_element(crate::HitElement::Inherited, self.actor())
        } else {
            None
        };
        let policy = self.policy;
        self.candidates(usage).filter_map(move |(row, effective)| {
            let caps = effective.capabilities;
            if usage == Choice::Opening
                && (policy
                    .opening_weapon
                    .is_some_and(|v| v != caps.uses_weapon_reach)
                    || policy.opening_spell.is_some_and(|v| v != caps.spell))
            {
                return None;
            }
            let element = effective.element.or(inherited);
            let eligible =
                caps.target != Enemy || battle.prepared_target_eligible(id, &effective, target);
            (eligible
                && caps.offensive
                && caps.ai_target_scope.single()
                && !(opponent.resistance_known
                    && matches!(opponent.affinity(element), Absorb | Immune)))
            .then_some(PreparedTechnique {
                action: row.action,
                element,
                ..effective
            })
        })
    }

    pub(super) fn offensive_combo_admitted(&mut self, normal: Option<NormalState>) -> bool {
        let (battle, owner) = (self.battle, self.owner);
        let strategy = self.policy;
        let actor = self.actor();
        let low_tp = self.reserve_reached();
        let unrestricted = strategy.position == SkillsAndMagic;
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
        let links = battle.runtime[owner].combo.normal_links;
        let last_normal = links >= actor.equipment.normal_combo_limit.saturating_sub(1);
        // A form can run out of legal arte links before it runs out of normals.
        let can_chain = |count| battle.chain_count_available(owner, count);
        let last_link =
            self.battle_form() && can_chain(links) && !can_chain(links.saturating_add(1));
        let ordinary = if last_normal || last_link {
            !low_tp || self.random.next_u16() % 100 < 25
        } else {
            let level = actor.equipment.stats.level;
            let period = u16::from(level / 2 + 1);
            level < 30 && self.random.next_u16().is_multiple_of(period)
        };
        ordinary || throwing && (!low_tp || self.random.next_u16() % 100 < 50)
    }

    fn offensive_combo_choice(
        &mut self,
        target: ActorId,
        normal: Option<NormalState>,
    ) -> Option<ActionKey> {
        let form = self.battle_form();
        let (battle, id) = (self.battle, self.owner);
        let available =
            |action, random| battle.chain_descriptor_available(id, action, random, None);
        if form {
            // Explicit orders have already been handled. Do Not Use also
            // blocks random form artes in the Skills and Magic position.
            if !self.policy.idle_techniques {
                return None;
            }
            if let Some(action) = battle.overlimit_finisher(id) {
                return available(action, *self.random).then_some(action);
            }
        }
        if !self.offensive_combo_admitted(normal) {
            return None;
        }
        // A form's basic arte can chain on a miss, but its finishers require a hit.
        let combo = &self.battle.runtime[self.owner].combo;
        let allow_finisher = !form || combo.confirmed_contact;
        let candidates: Vec<_> = self
            .offensive_candidates(target, Choice::Combo)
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
                choices.extend(
                    candidates
                        .iter()
                        .filter(|row| available(row.action, after_sample)),
                );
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
        let definition = battle.controls_for(self.owner);
        let selection = draw_normal(self.random, 4, true);
        let selection = select_normal(
            &battle.actors[self.owner],
            &battle.actors[target],
            self.policy,
            selection,
            || battle.body_gap(self.owner, target),
        );
        self.owner
            .request(definition.normals[selection as usize].action, target)
    }

    pub(super) fn prefers_normal_opening(&self) -> bool {
        let policy = self.policy;
        let threshold = policy.tactics.normal_opening_min_hp_percent;
        !policy.position.is_ranged()
            && policy.position != SkillsAndMagic
            && threshold.is_some_and(|hp| self.actor().hp_percent() >= i16::from(hp))
    }
}

fn condition_benefit_needed(
    actor: &Actor,
    actors: &[Actor],
    category: Option<Cure>,
    benefit: RecoveryBenefit,
) -> bool {
    use RecoveryBenefit::{Haste, Revive, Stat};
    if !benefit.accepts(actor) {
        return false;
    }
    if let Some(category) = category {
        let eligible = actor
            .conditions
            .base()
            .intersection(category.eligible_conditions());
        return matches!(benefit, RecoveryBenefit::Cure { scope } if scope.eligible_base(eligible));
    }
    match benefit {
        Stat { condition, .. } => {
            !crate::conditions::MAGICAL_AILMENTS.contains(condition)
                && !actor.conditions.rejects(condition)
                && !actor.conditions.effective().contains(condition)
        }
        Revive { .. } => actor.available() && actor.conditions.needs_buff(Buff::Revive),
        Haste { percent, .. } => percent > 0 && actor.haste.remaining() == 0,
        RecoveryBenefit::Grant { buff } => {
            actor.conditions.needs_buff(buff)
                && match buff {
                    Buff::Enchant { element, .. } => actors.iter().any(|foe| {
                        foe.side != actor.side
                            && foe.weakness_known
                            && foe.affinity(Some(element)) == Weak
                    }),
                    _ => true,
                }
        }
        _ => false,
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
    let next = draw_normal(random, 4, false);
    Some(select_normal(owner, target, policy, next, body_gap))
}

fn draw_normal(random: &mut Random, count: usize, allow_rising: bool) -> NormalAttack {
    loop {
        let next = NormalAttack::ALL[usize::from(random.next_u16()) % count];
        if allow_rising || next != Rising {
            return next;
        }
    }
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
        Frontlines => Neutral,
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
