//! Prepared technique identities, command policy, targeting and queued release.
use crate::prelude::*;
use crate::{
    ActionDefinition::Attack, BattlePhase::Combat, PreparedAttack, PreparedBattle, Random,
    control::PendingTechnique,
};

pub use resonance_content::arte::{
    ArteFamily, RegalArteFamily, TechniqueCapabilities, TechniqueId, TechniqueTarget,
};

impl crate::Actor {
    /// Only a live companion can be ordered to cast by another player.
    pub fn accepts_assist(&self) -> bool {
        self.side == Side::Party && self.control == Control::Auto && self.available()
    }
}

state_record! {
    /// Immutable technique metadata shared by player commands and autonomous policy.
    #[derive(Debug, Clone, Copy, PartialEq)]
    pub struct PreparedTechnique {
        /// Bind a catalogue entry with matching player and autonomous reach.
        pub fn new(action: ActionKey, catalogue: TechniqueId) -> Self {}
        pub action: ActionKey = action,
        pub catalogue: TechniqueId = catalogue,
        pub player_range: [f32; 2] = [0., 120.],
        pub ai_range: [f32; 2] = [0., 120.],
        pub capabilities: TechniqueCapabilities,
        pub element: Option<crate::Element>,
    }
}

impl PreparedTechnique {
    pub(crate) fn is_martial_finisher(&self) -> bool {
        !self.capabilities.spell && self.capabilities.family == Some(ArteFamily::Finisher)
    }
}

impl crate::ActorSetup {
    pub fn technique_by_id(&self, id: TechniqueId) -> Option<&PreparedTechnique> {
        self.techniques.iter().find(|row| row.catalogue == id)
    }

    pub(crate) fn uses_elemental_range(&self, row: &PreparedTechnique) -> bool {
        row.capabilities.spell || self.battle_form
    }

    // A reassigned guard keeps its own startup and self-targeting on this actor.
    fn guard_in_pair(&self, base: &PreparedTechnique, variant: &PreparedTechnique) -> bool {
        self.special_guard == Some(base.action) || self.special_guard == Some(variant.action)
    }
}

impl crate::prepare::BattleResources {
    pub(crate) fn is_spirit_summon(&self, action: ActionKey) -> bool {
        self.casting(action)
            .is_some_and(|cast| cast.release.summon.is_some())
    }

    pub(crate) fn meets_activation_requirements(
        &self,
        owner: &Actor,
        technique: PreparedTechnique,
    ) -> bool {
        // Spirit summons spend Over Limit on release, finishers spend it on admission.
        let caps = technique.capabilities;
        let requires_overlimit = caps.requires_overlimit || self.is_spirit_summon(technique.action);
        (!requires_overlimit || owner.overlimit.is_active())
            && caps
                .hp_below_percent
                .is_none_or(|limit| owner.hp_percent() < i16::from(limit))
    }

    pub(crate) fn elemental_base(&self, variant: TechniqueId) -> Option<TechniqueId> {
        self.elemental_variants
            .get(&variant)
            .map(|&(base, _, _)| base)
    }

    pub(crate) fn technique(
        &self,
        actor: ActorId,
        action: ActionKey,
    ) -> Option<&PreparedTechnique> {
        let setup = self.actor_setup.get(actor.index())?;
        setup.techniques.iter().find(|row| row.action == action)
    }
}

impl PreparedBattle {
    pub fn with_elemental_variants(
        mut self,
        variants: impl IntoIterator<Item = (TechniqueId, crate::Element, TechniqueId, u16)>,
    ) -> Result<Self> {
        let links = &mut self.resources.elemental_variants;
        for (base, element, variant, minimum) in variants {
            (base != variant && links.insert(variant, (base, element, minimum)).is_none())
                .require("ambiguous elemental arte relationship")?;
        }
        Ok(self)
    }

    pub(crate) fn validate_elemental_variants(&self) -> Result<()> {
        let mut substitutions = BTreeSet::new();
        let data = &self.resources;
        let attack = |key| {
            data.actions
                .get(key)
                .is_some_and(|a| matches!(a, Attack(_)))
        };
        let spell = |key| {
            data.casting(key)
                .is_some_and(|cast| cast.release.summon.is_none())
        };
        for (&variant, &(base, element, _)) in &data.elemental_variants {
            self.resources
                .elemental_base(base)
                .is_none()
                .require("an elemental variant cannot itself be a base")?;
            let mut admitted = false;
            for (index, setup) in self.resources.actor_setup.iter().enumerate() {
                let Some(row) = setup.technique_by_id(variant) else {
                    continue;
                };
                let source = setup
                    .technique_by_id(base)
                    .context("elemental variant has no prepared base")?;
                substitutions
                    .insert((index, base, element))
                    .require_with(|| {
                        format!(
                            "ambiguous elemental arte relationship for actor {index}, \
                     base {base}, element {element:?}"
                        )
                    })?;
                (row.element == Some(element))
                    .require("elemental variant has no matching element")?;
                admitted = true;
                if setup.guard_in_pair(source, row) {
                    continue;
                }
                row.capabilities
                    .validate_elemental_variant(source.capabilities)?;
                let pair = [source.action, row.action];
                if row.capabilities.spell {
                    pair.into_iter()
                        .all(spell)
                        .require("elemental substitution needs two prepared non-summon casts")?;
                } else {
                    pair.into_iter()
                        .all(attack)
                        .require("elemental substitution needs two prepared attacks")?;
                }
            }
            admitted.require("elemental variant is not prepared")?;
        }
        Ok(())
    }
}

impl crate::ActorSetup {
    pub(crate) fn validate_techniques(
        &self,
        data: &crate::prepare::BattleResources,
        actors: usize,
        party: bool,
    ) -> Result<()> {
        let mut actions = BTreeSet::new();
        let mut catalogues = BTreeSet::new();
        for row in &self.techniques {
            (row.capabilities.target != TechniqueTarget::Unavailable)
                .require("technique target is unavailable")?;
            (actions.insert(row.action) && catalogues.insert(row.catalogue))
                .require("duplicate prepared technique identity")?;
            let self_target = row.capabilities.target == TechniqueTarget::SelfTarget;
            for [min, max] in [row.player_range, row.ai_range] {
                let stationary = self_target && min == 0. && max == 0.;
                (min.is_finite() && max.is_finite() && min >= 0. && (max > min || stationary))
                    .require("invalid prepared technique range")?;
            }
            data.actions
                .get(row.action)
                .is_some_and(|a| a.normal_attack().is_none())
                .require("technique needs a prepared action distinct from normal attacks")?;
        }
        self.repertoire
            .validate(party, self.control.is_some(), &actions)?;
        if let Some(guard) = self.special_guard {
            actions
                .contains(&guard)
                .require("Special Guard has no prepared technique metadata")?;
            data.actions
                .get(guard)
                .is_some_and(|a| matches!(a, Attack(_)))
                .require("Special Guard action is not a prepared actor action")?;
        }
        let cast = |key| actions.contains(&key) && data.casting(key).is_some();
        for rule in &self.cast_replacements {
            let valid = |&(id, n): &(TechniqueId, _)| n > 0 && catalogues.contains(&id);
            use crate::CastReplacementTrigger::Chance;
            (rule.input != rule.output
                && !matches!(rule.trigger, Chance { one_in: 0 })
                && !rule.required_uses.is_empty()
                && cast(rule.input)
                && cast(rule.output)
                && rule.required_uses.iter().all(valid))
            .require("invalid prepared cast replacement")?;
        }
        for rule in &self.martial_finishers {
            rule.validate(self, actors)?;
        }
        Ok(())
    }
}

enum Recipient {
    Current,
    Pinned(ActorId),
    OnRelease,
}

impl Battle {
    pub(crate) fn learned_technique(
        &self,
        actor: ActorId,
        action: ActionKey,
    ) -> Option<PreparedTechnique> {
        self.prepared
            .technique(actor, action)
            .copied()
            .filter(|row| self.learned(actor, row))
    }

    pub(crate) fn learned(&self, actor: ActorId, row: &PreparedTechnique) -> bool {
        !self.is_form_finisher(actor, row.action)
            && self
                .technique_is_current(actor, row.catalogue)
                .unwrap_or(true)
    }

    /// Project the next use without spending TP, incrementing counts or rolling luck.
    fn elemental_variant(
        &self,
        actor: ActorId,
        base: &PreparedTechnique,
    ) -> Option<(PreparedTechnique, u16)> {
        let element =
            crate::damage::resolve_element(crate::HitElement::Inherited, &self.actors[actor])?;
        let setup = &self.prepared.actor_setup[actor];
        let links = &self.prepared.elemental_variants;
        let (variant, minimum) = setup.techniques.iter().find_map(|row| {
            let &(source, required, minimum) = links.get(&row.catalogue)?;
            (source == base.catalogue && required == element).then_some((row, minimum))
        })?;
        let uses = self
            .technique_uses(actor, base.catalogue)
            .unwrap_or(0)
            .saturating_add(1)
            .min(resonance_content::arte::MAX_USES);
        (uses >= minimum && !setup.guard_in_pair(base, variant)).then_some((*variant, uses))
    }

    /// Spells and battle forms use the variant's reach. Other martial commands
    /// keep the original reach even when the attack changes at admission.
    pub(crate) fn selection_technique(
        &self,
        actor: ActorId,
        row: PreparedTechnique,
    ) -> PreparedTechnique {
        let Some((mut variant, _)) = self.elemental_variant(actor, &row) else {
            return row;
        };
        if !self.prepared.actor_setup[actor].uses_elemental_range(&row) {
            variant.ai_range = row.ai_range;
            variant.player_range = row.player_range;
            variant.capabilities.uses_weapon_reach = row.capabilities.uses_weapon_reach;
        }
        variant
    }

    /// Combo checks preview the same attack that admission will record. Only
    /// admission advances the gameplay stream for a lucky alternate.
    pub(crate) fn combo_descriptor(
        &self,
        actor: ActorId,
        command: PreparedTechnique,
        mut random: Random,
        selection: Option<ActionKey>,
    ) -> PreparedTechnique {
        // A finisher takes precedence over an elemental or lucky substitution.
        // Its source command must still be legal in the combo.
        if selection
            .or_else(|| self.attack_finisher(actor, command.action))
            .is_some_and(|chosen| chosen != command.action)
        {
            command
        } else {
            self.resolve_elemental(actor, command, &mut random).0
        }
    }

    fn resolve_elemental(
        &self,
        actor: ActorId,
        command: PreparedTechnique,
        random: &mut Random,
    ) -> (PreparedTechnique, Option<&Arc<PreparedAttack>>) {
        let Some((variant, uses)) = self.elemental_variant(actor, &command) else {
            return (command, None);
        };
        // A lucky alternate takes precedence over the weapon element.
        if let Attack(attack) = &self.prepared.actions[command.action]
            && let Some(entry) = &attack.entry
            && entry.roll_lucky(uses, self.actors[actor].equipment.luck, random)
        {
            return (command, Some(&entry.alternate));
        }
        (variant, None)
    }

    /// Elemental weapon bonuses select a complete arte before its use is counted.
    pub(crate) fn elemental_action(
        &mut self,
        actor: ActorId,
        action: ActionKey,
    ) -> (ActionKey, Option<Arc<PreparedAttack>>) {
        let Some(&command) = self.prepared.technique(actor, action) else {
            return (action, None);
        };
        self.sample_decision(|battle, random| {
            let (selected, alternate) = battle.resolve_elemental(actor, command, random);
            (selected.action, alternate.cloned())
        })
    }

    pub fn prepared_techniques(&self, actor: ActorId) -> &[PreparedTechnique] {
        self.prepared
            .actor_setup
            .get(actor.index())
            .map_or(&[], |setup| &setup.techniques)
    }

    pub fn prepared_technique(
        &self,
        actor: ActorId,
        catalogue: TechniqueId,
    ) -> Option<&PreparedTechnique> {
        self.prepared
            .actor_setup
            .get(actor.index())?
            .technique_by_id(catalogue)
    }

    pub(crate) fn assigned_action(
        &self,
        actor: ActorId,
        catalogue: TechniqueId,
    ) -> Option<ActionKey> {
        self.prepared_technique(actor, catalogue)
            .filter(|row| self.learned(actor, row))
            .map(|row| row.action)
    }

    pub fn technique_enabled(&self, actor: ActorId, action: ActionKey) -> bool {
        self.runtime
            .get(actor.index())
            .is_none_or(|state| state.repertoire.enabled(action))
    }

    /// Keep prepared bindings and existing work intact when editing the live policy.
    pub fn set_technique_enabled(
        &mut self,
        actor: ActorId,
        action: ActionKey,
        enabled: bool,
    ) -> Result<bool> {
        (self.phase() == Combat).require("Tech enable edit requires active combat")?;
        self.party_member(actor)
            .require("Tech actor is not a party member")?;
        self.learned_technique(actor, action)
            .is_some()
            .require("Tech action is not prepared")?;
        self.controller(actor)
            .is_some()
            .require("Tech actor has no live controller")?;
        Ok(self.runtime[actor].repertoire.set_enabled(action, enabled))
    }

    pub fn forget_technique(&mut self, actor: ActorId, action: ActionKey) -> Result<()> {
        let technique = self.forgettable(actor, action)?;
        self.runtime[actor].repertoire.forget(technique)
    }

    pub fn validate_forget_technique(&self, actor: ActorId, action: ActionKey) -> Result<()> {
        self.forgettable(actor, action).map(drop)
    }

    fn forgettable(&self, actor: ActorId, action: ActionKey) -> Result<PreparedTechnique> {
        self.current_techniques(actor)
            .is_some()
            .require("Tech forget needs a learning member")?;
        (self.phase() == Combat).require("Tech forget requires active combat")?;
        let technique = self
            .learned_technique(actor, action)
            .context("Tech forget action is not prepared")?;
        let control = self
            .controller(actor)
            .context("Tech actor has no live controller")?;
        (self.runtime[actor].combo.buffered.is_none() && control.queued_technique.is_none())
            .require("Tech cannot forget a queued technique")?;
        self.party_member(actor)
            .require("Tech forget owner is not a party member")?;
        Ok(technique)
    }

    /// Queue a prepared player action for the next eligible callback. This is
    /// deliberately separate from immediate `start_actor_command`: the page
    /// closes while the current action/cast/target/RNG owner remains intact.
    pub fn queue_technique(&mut self, actor: ActorId, action: ActionKey) -> Result<bool> {
        self.enqueue(actor, action, actor, Recipient::Current)
    }

    /// Current deterministic price, without reserving TP or drawing a payment waiver.
    pub fn technique_tp_cost(&self, actor: ActorId, action: ActionKey) -> Option<u32> {
        self.actors.get(actor.index())?;
        self.prepared.actions.get(action)?;
        let selected = if self.prepared.actor_setup[actor].battle_form {
            self.technique_readiness(actor, action).unwrap_or(action)
        } else {
            action
        };
        Some(self.action_quote(actor, selected))
    }

    pub fn technique_queue_admitted(&self, actor: ActorId, action: ActionKey) -> bool {
        self.phase() == Combat
            && self.actors.get(actor.index()).is_some_and(Actor::available)
            && self.technique_readiness(actor, action).is_ok()
    }

    /// Queue an explicit Tech command against the page's selected target.
    /// The normal combo buffer keeps its own target and remains untouched.
    pub fn queue_technique_target(
        &mut self,
        actor: ActorId,
        action: ActionKey,
        target: ActorId,
    ) -> Result<bool> {
        self.queue_technique_target_from(actor, action, target, actor)
    }

    pub fn queue_technique_target_from(
        &mut self,
        actor: ActorId,
        action: ActionKey,
        target: ActorId,
        issuer: ActorId,
    ) -> Result<bool> {
        self.enqueue(actor, action, issuer, Recipient::Pinned(target))
    }

    fn enqueue(
        &mut self,
        actor: ActorId,
        action: ActionKey,
        issuer: ActorId,
        recipient: Recipient,
    ) -> Result<bool> {
        let prepared = self.prepared.technique(actor, action).copied();
        let binding = prepared.filter(|row| self.learned(actor, row));
        let selected = binding.map(|row| self.selection_technique(actor, row));
        let eligible = |&id: &ActorId| {
            selected.is_some_and(|row| self.prepared_target_eligible(actor, &row, id))
        };
        // Auto support picks its patient on release. Ordinary commands pin the first
        // eligible recipient, preferring the current target over roster order.
        let auto_support = || {
            prepared.is_some_and(|row| {
                row.capabilities.target == TechniqueTarget::Ally
                    && !row.capabilities.revives
                    && self.actors[actor].control == Control::Auto
                    && self.prepared.casting(action).is_some()
            })
        };
        let (target, valid) = match recipient {
            Recipient::Pinned(id) => (Some(id), eligible(&id)),
            Recipient::Current if !auto_support() => {
                let current = self.target(actor).into_iter();
                let Some(id) = current.chain(self.actor_ids()).find(eligible) else {
                    return Ok(false);
                };
                (Some(id), true)
            }
            _ => (None, self.actor_ids().any(|id| eligible(&id))),
        };

        let issuer = self.actor(issuer)?;
        (issuer.side == Side::Party).require("invalid Tech issuing controller")?;
        let issuer = issuer.control_slot;
        (self.phase() == Combat).require("Tech queue requires active combat")?;
        self.party_member(actor)
            .require("Tech queue owner is not a party member")?;

        let Some(binding) = binding else {
            return Ok(false);
        };

        if !self.actors[actor].available() || !valid {
            return Ok(false);
        }
        if let Err(reason) = self.technique_readiness_for(actor, binding, None) {
            if reason == crate::Rejection::InsufficientTp {
                self.pending_cues.push(Cue::Rejected { actor, reason });
            }
            return Ok(false);
        }
        let control = self
            .controller_mut(actor)
            .context("Tech queue owner has no live controller")?;
        if control.queued_technique.is_some() {
            return Ok(false);
        }
        // The explicit menu command is independent of the companion policy
        // toggle. Disabled techniques only gate automatic admissions.
        control.queued_technique = Some(PendingTechnique {
            action,
            target,
            issuer,
            dive_selection: None,
        });
        self.pending_cues.push(Cue::TechniqueQueued { actor });
        Ok(true)
    }

    /// Shared by menu confirmation and command admission. Revival selects a
    /// fallen actor. Other casts may select an unavailable actor only when
    /// their targeted recovery can help that actor.
    pub fn technique_target_eligible(
        &self,
        actor: ActorId,
        action: ActionKey,
        target: ActorId,
    ) -> bool {
        self.learned_technique(actor, action).is_some_and(|row| {
            self.prepared_target_eligible(actor, &self.selection_technique(actor, row), target)
        })
    }

    /// An admitted cast can become a hidden finisher the actor hasn't learned.
    pub(crate) fn prepared_target_eligible(
        &self,
        actor: ActorId,
        row: &PreparedTechnique,
        target: ActorId,
    ) -> bool {
        let Some(owner) = self.actors.get(actor.index()) else {
            return false;
        };
        let Some(recipient) = self.actors.get(target.index()) else {
            return false;
        };
        let allied = recipient.side == owner.side;
        let side_matches = match row.capabilities.target {
            TechniqueTarget::Unavailable => false,
            TechniqueTarget::Enemy => !allied && !self.target_excluded(target),
            TechniqueTarget::Ally => allied,
            TechniqueTarget::SelfTarget => target == actor,
        };
        let revival = row.capabilities.revives;
        if !side_matches || (revival && recipient.availability != crate::ActorAvailability::Dead) {
            return false;
        }
        recipient.available()
            || self
                .spell_recovers(actor, row.action, target)
                .unwrap_or(revival)
    }

    pub(crate) fn spell_recovers(
        &self,
        actor: ActorId,
        action: ActionKey,
        target: ActorId,
    ) -> Option<bool> {
        let cast = self.prepared.casting(action)?;
        let mut pulses = cast.release.targeted_recovery(&self.actors, actor, target);
        Some(pulses.any(|pulse| pulse.accepts(&self.actors[target])))
    }

    pub(crate) fn queued_technique(&self, actor: ActorId) -> Option<PendingTechnique> {
        self.controller(actor)?.queued_technique
    }

    pub fn pending_technique(&self, actor: ActorId) -> Option<ActionKey> {
        Some(self.queued_technique(actor)?.action)
    }

    pub fn pending_technique_issuer(&self, actor: ActorId) -> Option<crate::ControllerPort> {
        Some(self.queued_technique(actor)?.issuer)
    }

    /// Target retained by an explicit Tech command, kept separate from the
    /// actor's ordinary decision target until the command is released.
    pub fn pending_technique_target(&self, actor: ActorId) -> Option<ActorId> {
        self.queued_technique(actor)?.target
    }

    pub(crate) fn clear_technique_command(&mut self, actor: ActorId) {
        if let Some(control) = self.controller_mut(actor) {
            control.queued_technique = None;
        }
    }

    pub(crate) fn clear_matching_technique_command(&mut self, actor: ActorId, action: ActionKey) {
        if self.pending_technique(actor) == Some(action) {
            self.clear_technique_command(actor);
        }
    }

    pub(crate) fn resolve_queued_target(
        &mut self,
        actor: ActorId,
        command: PendingTechnique,
    ) -> Result<Option<ActorId>> {
        if let Some(target) = command.target {
            return Ok(Some(target));
        }
        let action = command.action;
        let Some(row) = self.prepared.technique(actor, action) else {
            return Ok(None);
        };
        if row.capabilities.target == TechniqueTarget::Enemy {
            let policy = self
                .companion_policy(actor)
                .context("actor has no companion policy")?
                .target;
            return self.decision_target(actor, policy);
        }
        if !self.learned(actor, row) {
            return Ok(None);
        }
        let selected = self.selection_technique(actor, *row);
        let mut eligible = self
            .actor_ids()
            .filter(|&id| self.prepared_target_eligible(actor, &selected, id));

        Ok(if row.capabilities.revives {
            eligible.next()
        } else {
            eligible.min_by_key(|&id| {
                let actor = &self.actors[id];
                (
                    actor.hp_percent(),
                    std::cmp::Reverse(actor.control_slot.index()),
                )
            })
        })
    }

    pub(crate) fn request_queued_technique(&mut self, actor: ActorId) -> Result<bool> {
        if self.actors[actor].control != Control::Auto || !self.decision_ready(actor) {
            return Ok(false);
        }
        let Some(pending) = self.queued_technique(actor) else {
            return Ok(false);
        };
        let action = pending.action;
        let Some(binding) = self.learned_technique(actor, action) else {
            return Ok(false);
        };
        // Activation requirements can expire while waiting. Keep ordinary TP and status retries.
        let owner = &self.actors[actor];
        let active = self.prepared.meets_activation_requirements(owner, binding);
        let target = if active {
            self.resolve_queued_target(actor, pending)?
        } else {
            None
        };
        // Another party member may have revived the last fallen ally while we waited.
        let selected = self.selection_technique(actor, binding);
        let eligible = target.filter(|&id| self.prepared_target_eligible(actor, &selected, id));
        let Some(target) = eligible else {
            if !active || target.is_some() || binding.capabilities.revives {
                self.clear_technique_command(actor);
            }
            return Ok(false);
        };
        if self.prepared.special_guard(actor) == Some(action) {
            return self.start_special_guard(actor, action);
        }
        if binding.capabilities.target == TechniqueTarget::Enemy {
            // A queued dive jumps on arrival and checks its attack height on descent.
            let dive = self.pending_aerial_jump(actor, Some(action));
            let Ok(candidate) =
                self.approach_candidate(actor, action, selected.player_range, dive, None)
            else {
                return Ok(false);
            };
            let command = crate::approach::ApproachCommand::Ground(candidate);
            return self.order_approach(actor, target, command);
        }
        let request = actor.request(action, target);
        let Ok(finisher) = self.admit_command(request, None, false) else {
            return Ok(false);
        };
        if self.check_command_paralysis(actor).is_none() {
            self.runtime[actor].support_target = target;
            self.actors[actor].movement.forward = 0.;
            self.start_selected_action(request, finisher)?;
        }
        Ok(true)
    }

    pub(crate) fn queue_pending_technique_chain(&mut self, actor: ActorId) -> Result<Option<bool>> {
        let Some(action) = self.pending_technique(actor) else {
            return Ok(None);
        };
        if !self
            .technique_readiness(actor, action)
            .is_ok_and(|selected| self.prepared.casting(selected).is_none())
        {
            return Ok(Some(false));
        }
        Ok(Some(self.queue_companion_chain(actor, action)?))
    }

    pub(crate) fn consume_assist_input(
        &mut self,
        owner: ActorId,
        actor: ActorId,
        technique: TechniqueId,
    ) -> Result<()> {
        if self.phase() != Combat
            || actor == owner
            || !self
                .actors
                .get(actor.index())
                .is_some_and(Actor::accepts_assist)
        {
            return Ok(());
        }
        let Some(binding) = self.assigned_action(actor, technique) else {
            return Ok(());
        };
        if self.with_command_cues(|battle| {
            battle.enqueue(actor, binding, owner, Recipient::OnRelease)
        })? {
            let count = &mut self.ledger.achievements[owner].assist_commands;
            *count = count.saturating_add(1);
        }
        Ok(())
    }
}

#[cfg(test)]
mod elemental_tests {
    use super::*;
    use crate::tests::scenario::Step::Interrupt;
    use crate::{ActionKey, ActionRequest, Element, Side};

    fn prepared_pair(battle_form: bool, element: Element, minimum: u16) -> Result<PreparedBattle> {
        let base = crate::tests::technique(ActionKey(0), 0);
        let mut variant = crate::tests::technique(ActionKey(1), 1);
        variant.element = Some(element);
        let mut owner = crate::tests::actor(Side::Party).controlled(Control::Auto);
        owner.equipment.base_element = Some(element);
        owner.tp = 8;
        let mut target = crate::tests::actor(Side::Enemy);
        target.position[0] = 100.;
        let setup = crate::ActorSetup {
            techniques: vec![base, variant],
            battle_form,
            ..Default::default()
        };
        // Enough TP for automatic substitution, too little to use the variant directly.
        let attack = |cost| crate::ActionDefinition::attack(crate::tests::attack(1), cost);
        PreparedBattle::new(
            vec![(owner, setup), (target, Default::default())],
            vec![attack(7), attack(12)].into(),
            1,
        )?
        .with_elemental_variants([(base.catalogue, element, variant.catalogue, minimum)])
    }

    #[test]
    fn elemental_links_are_checked_before_party_or_unison_admission() -> Result<()> {
        for battle_form in [false, true] {
            let pair = || prepared_pair(battle_form, Element::Ice, 1);
            pair()?.finish()?;
            for (requires_overlimit, hp_below_percent, target) in [
                (true, None, TechniqueTarget::Enemy),
                (false, Some(50), TechniqueTarget::Enemy),
                (false, None, TechniqueTarget::Ally),
            ] {
                let mut prepared = pair()?;
                let caps = &mut prepared.resources.actor_setup[0].techniques[1].capabilities;
                caps.requires_overlimit = requires_overlimit;
                caps.hp_below_percent = hp_below_percent;
                caps.target = target;
                assert!(prepared.finish().is_err());
            }
            let mut prepared = pair()?;
            prepared.resources.actor_setup[0].techniques[0]
                .capabilities
                .spell = true;
            prepared.resources.actions.entries[0] = crate::tests::cast(1, 7);
            let error = prepared.finish().err().expect("attack replacing a spell");
            assert!(format!("{error:#}").contains("two martial artes or two spells"));

            // Even a cast missing its spell and summon flags cannot replace an attack.
            let mut prepared = pair()?;
            prepared.resources.actions.entries[1] = crate::tests::cast(1, 0);
            assert!(prepared.finish().is_err());
        }
        Ok(())
    }

    fn assert_selection(battle: &mut Battle, actor: ActorId, expected: PreparedTechnique) {
        let base = battle.prepared_techniques(actor)[0];
        resonance_content::observe!(
            battle.selection_technique(actor, base) => expected,
            battle.elemental_action(actor, base.action).0 => expected.action,
        );
    }

    #[test]
    fn elemental_variants_are_unique_per_fighter() -> Result<()> {
        let ice = Element::Ice;
        let base = crate::tests::technique(ActionKey(0), 0);
        let [first, second] = [1, 2].map(|id| PreparedTechnique {
            element: Some(ice),
            ..crate::tests::technique(ActionKey(id as usize), id)
        });
        let fighter = |techniques| {
            let mut actor = crate::tests::actor(Side::Party);
            actor.equipment.base_element = Some(ice);
            let setup = crate::ActorSetup {
                techniques,
                battle_form: true,
                ..Default::default()
            };
            (actor, setup)
        };
        let prepare = |techniques| {
            PreparedBattle::new(
                vec![
                    fighter(techniques),
                    fighter(vec![base, second]),
                    fighter(vec![base, first]),
                    fighter(vec![base]),
                    (crate::tests::actor(Side::Enemy), Default::default()),
                ],
                vec![crate::tests::action(1); 3].into(),
                1,
            )?
            .with_elemental_variants([
                (base.catalogue, ice, first.catalogue, 1),
                (base.catalogue, ice, second.catalogue, 1),
            ])?
            .finish()
        };
        let mut battle = prepare(vec![base, first])?;
        for (index, expected) in [first, second, first, base].into_iter().enumerate() {
            assert_selection(&mut battle, ActorId(index as u8), expected);
        }
        let error = prepare(vec![base, first, second])
            .err()
            .expect("ambiguous variants");
        assert!(error.to_string().contains("ambiguous elemental arte"));
        Ok(())
    }

    #[test]
    fn elemental_substitution_cannot_replace_or_select_a_guard() -> Result<()> {
        for (guard, expected) in [(None, 1usize), (Some(0usize), 0), (Some(1), 0)] {
            let mut prepared = prepared_pair(true, Element::Ice, 1)?;
            let setup = &mut prepared.resources.actor_setup[0];
            if let Some(index) = guard {
                setup.special_guard = Some(setup.techniques[index].action);
                setup.techniques[index].capabilities.target = TechniqueTarget::SelfTarget;
            }
            let expected = setup.techniques[expected];
            assert_selection(&mut prepared.finish()?, ActorId(0), expected);
        }
        Ok(())
    }

    #[test]
    fn elemental_use_learns_at_fifty_and_remains_available_without_equipment() -> Result<()> {
        for (battle_form, enabled) in [(false, false), (false, true), (true, false), (true, true)] {
            for element in Element::ALL {
                let mut catalogue = crate::tests::learning_catalogue(2, &[0, 1]);
                catalogue.link_elemental(0, 1, element);
                catalogue.elemental_learning = enabled;
                let learner = catalogue.member(&[0], &[(0, 199), (1, 49)])?;
                let mut prepared = prepared_pair(battle_form, element, 200)?;
                prepared.resources.actor_setup[0].repertoire =
                    crate::learning::Repertoire::new(learner);
                let mut battle = prepared.finish()?;
                let request = ActorId(0).request(ActionKey(0), ActorId(1));
                battle.record_unison_use(ActorId(0), ActionKey(1))?;
                assert_eq!(battle.technique_uses(ActorId(0), TechniqueId(1)), Some(49));
                battle.start(request)?;
                let action = battle.sequences().next().expect("elemental action starts");
                let id = action.id;
                assert_eq!(action.action, ActionKey(1));
                assert_eq!(battle.technique_uses(ActorId(0), TechniqueId(0)), Some(200));
                assert_eq!(battle.technique_uses(ActorId(0), TechniqueId(1)), Some(50));
                assert_eq!(battle.actors[0].proficiency, 4);
                assert_eq!(battle.technique_acquisitions().len(), usize::from(enabled));
                while battle.timed_hold_remaining().is_some() {
                    battle.idle()?;
                }
                battle.idle()?;
                assert_eq!(battle.actors[0].tp, if enabled { 8 } else { 1 });
                battle.play(Interrupt(id))?;
                battle.actors[0].equipment.base_element = None;
                assert_eq!(
                    battle.learned_technique(ActorId(0), ActionKey(1)).is_some(),
                    enabled
                );
                if enabled {
                    battle.actors[0].tp = 15;
                    battle.start(ActionRequest {
                        action: ActionKey(1),
                        ..request
                    })?;
                    assert_eq!(battle.technique_uses(ActorId(0), TechniqueId(1)), Some(51));
                    assert_eq!(battle.actors[0].proficiency, 4);
                    assert_eq!(battle.technique_acquisitions().len(), 1);
                    battle.idle()?;
                    assert_eq!(battle.actors[0].tp, 3);
                }
            }
        }
        Ok(())
    }
}
