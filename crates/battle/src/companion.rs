//! Companion policy using prepared character defaults and skill limits.
use crate::{ActorId, Battle, Control::Auto, Cue, Side};
use anyhow::{Context, Result, ensure};

mod selection;
use selection::{OpeningAction, Selection};

pub use resonance_content::battle_profile::CompanionLimits as PolicyLimits;
use resonance_content::battle_profile::CompanionTactics;

#[derive(Debug, Clone, Copy)]
pub struct StrategyRefresh {
    pub actor: ActorId,
    pub choices: [u8; 3],
}

#[derive(Debug, Clone)]
pub struct CompanionDefinition {
    pub tactics: CompanionTactics,
    pub initial_policy: [u8; 3],
    pub defaults: [u8; 3],
    pub target_strategies: [crate::TargetPolicy; 8],
    pub positioning: resonance_content::battle_profile::CompanionPositioning,
    pub normal_selection: resonance_content::battle_profile::CompanionNormalSelection,
    pub limits: [PolicyLimits; 8],
}

pub(crate) use resonance_content::strategy::PositionStrategy;
use resonance_content::strategy::{ResolvedChoices, TechniqueStrategy};

#[derive(Debug, Clone, Copy)]
pub(crate) struct ResolvedPolicy {
    raw: [u8; 3],
    tactics: CompanionTactics,
    normal_selection: resonance_content::battle_profile::CompanionNormalSelection,
    pub(crate) positioning: resonance_content::battle_profile::CompanionPositioning,
    pub(crate) target: crate::TargetPolicy,
    pub(crate) position: PositionStrategy,
    opening_weapon: Option<bool>,
    opening_spell: Option<bool>,
    idle_techniques: bool,
    reduced_offense: bool,
    limits: PolicyLimits,
}

impl CompanionDefinition {
    pub(crate) fn resolve(&self, choices: [u8; 3]) -> Result<ResolvedPolicy> {
        self.positioning.validate()?;
        self.normal_selection.validate()?;
        self.tactics.validate()?;
        ensure!(
            self.target_strategies
                .iter()
                .all(|target| crate::TargetPolicy::PARTY.contains(target)),
            "companion strategy needs living-opponent target handlers"
        );
        for limits in self.limits {
            limits.validate()?;
        }
        let raw = choices;
        let choices = ResolvedChoices::resolve(choices, self.defaults)?;
        Ok(ResolvedPolicy {
            raw,
            tactics: self.tactics,
            normal_selection: self.normal_selection,
            positioning: self.positioning,
            target: self.target_strategies[usize::from(choices.target - 1)],
            opening_weapon: match choices.position {
                PositionStrategy::Frontlines => Some(true),
                position if position.is_ranged() => Some(false),
                _ => None,
            },
            opening_spell: (choices.explicit_position && choices.position.is_ranged())
                .then_some(choices.position == PositionStrategy::LongRangeMagic),
            position: choices.position,
            idle_techniques: choices.techniques != TechniqueStrategy::DoNotUse,
            reduced_offense: matches!(
                choices.techniques,
                TechniqueStrategy::Moderation
                    | TechniqueStrategy::Heal
                    | TechniqueStrategy::Support
            ),
            limits: self.limits[choices.techniques as usize - 1],
        })
    }
}

impl Battle {
    /// An enchantment can change a companion's choice before the action starts.
    /// A defensive buff cannot replace a requested heal.
    pub(crate) fn autonomous_technique(
        &self,
        actor: ActorId,
        row: crate::PreparedTechnique,
    ) -> Option<crate::PreparedTechnique> {
        let effective = self.selection_technique(actor, row);
        if !self.technique_enabled(actor, row.action)
            || effective.action != row.action
                && (!self.technique_enabled(actor, effective.action)
                    || row.capabilities.healing && !effective.capabilities.healing)
        {
            return None;
        }
        Some(effective)
    }

    /// Raw saved choices, including Default values.
    pub fn companion_choices(&self, actor: ActorId) -> Option<[u8; 3]> {
        self.companion_policy(actor).map(|policy| policy.raw)
    }

    pub(crate) fn companion_policy(&self, actor: ActorId) -> Option<ResolvedPolicy> {
        self.runtime.get(actor.index())?.companion_policy
    }

    pub fn refresh_strategy(&mut self, rows: &[StrategyRefresh]) -> Result<()> {
        ensure!(
            matches!(
                self.phase(),
                crate::BattlePhase::Entry | crate::BattlePhase::Combat
            ),
            "strategy refresh requires battle entry or combat"
        );
        let party_count = self.actors.iter().filter(|a| a.side == Side::Party).count();
        ensure!(
            rows.len() == party_count,
            "strategy refresh needs every party actor"
        );
        // Validate the full party before replacing any live policies.
        let mut policies = vec![None; self.actors.len()];
        for &StrategyRefresh { actor, choices } in rows {
            let i = actor.index();
            ensure!(
                self.actor(actor)?.side == Side::Party && policies[i].is_none(),
                "strategy refresh needs unique party actors"
            );
            let def = self.prepared.actor_setup[i]
                .companion
                .as_ref()
                .context("actor has no companion policy")?;
            policies[i] = Some(def.resolve(choices)?);
        }
        for (i, policy) in policies.into_iter().enumerate() {
            let Some(policy) = policy else {
                continue;
            };
            self.runtime[i].companion_policy = Some(policy);
            let guard = &mut self.actors[i].guard;
            guard.recovery_bonus = guard.recovery_rule.bonus(policy.position as u8);
        }
        Ok(())
    }

    /// Selection borrows an immutable battle. Commit every draw before
    /// applying a command, including draws made by a failed targeting probe.
    fn select_companion<T>(
        &mut self,
        owner: ActorId,
        choose: impl FnOnce(&mut Selection<'_, '_>) -> Result<T>,
    ) -> Result<T> {
        let policy = self
            .companion_policy(owner)
            .context("actor has no companion policy")?;
        let mut random = self.random;
        let chosen = choose(&mut Selection {
            battle: self,
            owner,
            policy,
            random: &mut random,
        });
        self.random = random;
        chosen
    }

    pub(crate) fn advance_companion_ai(
        &mut self,
        owner: ActorId,
        cues: &mut Vec<Cue>,
    ) -> Result<()> {
        if self.actors[owner.index()].control != Auto || !self.decision_ready(owner) {
            return Ok(());
        }
        if self.pending_technique(owner).is_some() {
            self.request_queued_technique(owner, cues)?;
            return Ok(());
        }
        let decision = self.select_companion(owner, |selector| selector.opening())?;
        for target in decision.target_visits.into_iter().flatten() {
            self.set_decision_target(owner, target)?;
        }
        let (opponent, request) = match decision.action {
            OpeningAction::None => return Ok(()),
            OpeningAction::Formation => return self.maintain_companion_formation(owner),
            OpeningAction::Action { opponent, request } => (opponent, request),
        };
        let i = owner.index();
        // An offensive opening can become an ally-targeted finisher.
        let allied = self.actors[request.target.index()].side == self.actors[i].side;
        self.runtime[i].support_target = if allied { request.target } else { owner };
        let range = if let Some(row) = self.prepared.technique(owner, request.action) {
            let selected = self.selection_technique(owner, *row);
            let spell = self.prepared.casting(selected.action);
            // Keep the ally in the spell area instead of retreating from the enemy.
            if allied && spell.is_some_and(|cast| cast.release.caster_area(request.target == owner))
            {
                [0., f32::MAX]
            } else {
                selected.ai_range
            }
        } else {
            self.selection_range(owner, request.action)
        };
        self.request_approach(request, opponent, self.controls_for(i).approach(range))?;
        Ok(())
    }

    fn maintain_companion_formation(&mut self, owner: ActorId) -> Result<()> {
        let index = owner.index();
        if self.return_position(owner)? {
            let definition = self.prepared.actor_setup[index].control.as_ref().unwrap();
            let actor = &mut self.actors[index];
            actor.walk(definition.walk_speed);
            crate::control::face(actor, actor.facing_direction, definition.turn_step());
            self.request_pose(
                owner,
                definition.motions.map(|motions| motions.walk),
                crate::Pose {
                    repeat: true,
                    restart: false,
                    ..Default::default()
                },
            );
        } else {
            self.runtime[index].idle_timer = 30;
            self.maintain_ai_idle(owner);
        }
        Ok(())
    }

    pub(crate) fn advance_ai_combo(
        &mut self,
        owner: ActorId,
        normal: Option<crate::control::NormalState>,
    ) -> Result<bool> {
        if self.actors[owner.index()].control != Auto {
            return Ok(false);
        }
        if let Some(accepted) = self.queue_pending_technique_chain(owner)? {
            return Ok(accepted);
        }
        let next = self.select_companion(owner, |selector| Ok(selector.combo(normal)))?;
        self.runtime[owner.index()].combo.buffered = next;
        Ok(next.is_some())
    }

    pub(crate) fn advance_ai_approach(&mut self, owner: ActorId) -> Result<()> {
        if self.prepared.actor_setup[owner.index()].companion.is_none() {
            return Ok(());
        }
        let Some(previous) = self.approach_normal(owner) else {
            return Ok(());
        };
        let target = self.runtime[owner.index()].target;
        let next = self.select_companion(owner, |s| {
            let actors = &s.battle.actors;
            Ok(selection::approach(
                &actors[owner.index()],
                &actors[target.index()],
                s.policy,
                previous,
                s.random,
                || s.battle.body_gap(owner, target),
            ))
        })?;
        if let Some(next) = next {
            self.reselect_approach_normal(owner, next)?;
        }
        Ok(())
    }
}

#[cfg(test)]
pub(crate) mod tests;
