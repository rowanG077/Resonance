use crate::{ActorId, Battle, Control, PreparedBattle};
use anyhow::{Context, Result, ensure};
use std::collections::BTreeSet;

pub use resonance_content::arte::{
    ArteFamily, RegalArteFamily, TechniqueCapabilities, TechniqueTarget,
};

impl crate::Actor {
    /// Only a live companion can be ordered to cast by another player.
    pub fn accepts_assist(&self) -> bool {
        self.side == crate::Side::Party && self.control == Control::Auto && self.available()
    }
}

/// Identity in the shared technique catalogue, distinct from an action handle or use count.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct TechniqueId(pub u16);

impl TechniqueId {
    pub fn index(self) -> usize {
        usize::from(self.0)
    }
}

impl std::fmt::Display for TechniqueId {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        self.0.fmt(f)
    }
}

/// Immutable technique metadata shared by player commands and autonomous policy.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct PreparedTechnique {
    pub action: crate::ActionKey,
    pub catalogue: TechniqueId,
    pub player_range: [f32; 2],
    pub ai_range: [f32; 2],
    pub capabilities: TechniqueCapabilities,
    pub element: Option<crate::Element>,
}

impl PreparedTechnique {
    pub(crate) fn is_martial_finisher(&self) -> bool {
        !self.capabilities.spell && self.capabilities.family == Some(ArteFamily::Finisher)
    }
}

impl crate::ActorSetup {
    pub(crate) fn technique_by_id(&self, id: TechniqueId) -> Option<&PreparedTechnique> {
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
    pub(crate) fn is_spirit_summon(&self, action: crate::ActionKey) -> bool {
        self.casting(action)
            .is_some_and(|cast| cast.release.summon.is_some())
    }

    pub(crate) fn meets_activation_requirements(
        &self,
        owner: &crate::Actor,
        technique: PreparedTechnique,
    ) -> bool {
        // Spirit summons spend Over Limit on release, finishers spend it on admission.
        let requires_overlimit =
            technique.capabilities.requires_overlimit || self.is_spirit_summon(technique.action);
        (!requires_overlimit || owner.overlimit.is_active())
            && technique
                .capabilities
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
        action: crate::ActionKey,
    ) -> Option<&PreparedTechnique> {
        self.actor_setup
            .get(actor.index())?
            .techniques
            .iter()
            .find(|row| row.action == action)
    }
}

impl PreparedBattle {
    pub fn with_elemental_variants(
        mut self,
        variants: impl IntoIterator<Item = (TechniqueId, crate::Element, TechniqueId, u16)>,
    ) -> Result<Self> {
        let links = &mut self.resources.elemental_variants;
        for (base, element, variant, minimum) in variants {
            ensure!(
                base != variant && links.insert(variant, (base, element, minimum)).is_none(),
                "ambiguous elemental arte relationship"
            );
        }
        Ok(self)
    }

    pub(crate) fn validate_actor_techniques(&self) -> Result<()> {
        let mut substitutions = BTreeSet::new();
        for (&variant, &(base, element, _)) in &self.resources.elemental_variants {
            ensure!(
                self.resources.elemental_base(base).is_none(),
                "an elemental variant cannot itself be a base"
            );
            let mut admitted = false;
            for (index, setup) in self.resources.actor_setup.iter().enumerate() {
                let Some(row) = setup.technique_by_id(variant) else {
                    continue;
                };
                let source = setup
                    .technique_by_id(base)
                    .context("elemental variant has no prepared base")?;
                ensure!(
                    substitutions.insert((index, base, element)),
                    "ambiguous elemental arte relationship for actor {index}, base {base}, element {element:?}"
                );
                ensure!(
                    row.element == Some(element),
                    "elemental variant has no matching element"
                );
                admitted = true;
                if setup.guard_in_pair(source, row) {
                    continue;
                }
                row.capabilities
                    .validate_elemental_variant(source.capabilities)?;
                if row.capabilities.spell {
                    ensure!(
                        [source, row].iter().all(|arte| self
                            .resources
                            .casting(arte.action)
                            .is_some_and(|cast| cast.release.summon.is_none())),
                        "elemental substitution needs two prepared non-summon casts"
                    );
                    continue;
                }
                let attack = |key| {
                    self.resources.actions.get(key).is_some_and(|action| {
                        matches!(action.execution, crate::ActionExecution::Attack(_))
                    })
                };
                ensure!(
                    attack(source.action) && attack(row.action),
                    "elemental substitution needs two prepared attacks"
                );
            }
            ensure!(admitted, "elemental variant is not prepared");
        }
        for (index, setup) in self.resources.actor_setup.iter().enumerate() {
            ensure!(
                setup.techniques.is_empty() || self.actors[index].side == crate::Side::Party,
                "techniques require a party actor"
            );
            for rule in &setup.cast_replacements {
                ensure!(
                    rule.input != rule.output
                        && !matches!(
                            rule.trigger,
                            crate::CastReplacementTrigger::Chance { one_in: 0 }
                        )
                        && !rule.required_uses.is_empty()
                        && [rule.input, rule.output].iter().all(|&action| {
                            self.resources.casting(action).is_some()
                                && setup.techniques.iter().any(|row| row.action == action)
                        })
                        && rule.required_uses.iter().all(|&(arte, minimum)| {
                            minimum > 0 && setup.technique_by_id(arte).is_some()
                        }),
                    "invalid prepared cast replacement"
                );
            }
            for rule in &setup.martial_finishers {
                rule.validate(setup, self.actors.len())?;
            }
            let mut actions = BTreeSet::new();
            let mut catalogues = BTreeSet::new();
            for row in &setup.techniques {
                ensure!(
                    row.capabilities.target != TechniqueTarget::Unavailable,
                    "technique target is unavailable"
                );
                ensure!(
                    actions.insert(row.action) && catalogues.insert(row.catalogue),
                    "duplicate prepared technique identity"
                );
                for [minimum, maximum] in [row.player_range, row.ai_range] {
                    ensure!(
                        minimum.is_finite()
                            && maximum.is_finite()
                            && minimum >= 0.
                            && (maximum > minimum
                                || row.capabilities.target == TechniqueTarget::SelfTarget
                                    && minimum == 0.
                                    && maximum == 0.),
                        "invalid prepared technique range"
                    );
                }
                ensure!(
                    self.resources
                        .actions
                        .get(row.action)
                        .is_some_and(|action| action.normal.is_none()),
                    "technique needs a prepared action distinct from normal attacks"
                );
            }
        }
        Ok(())
    }
}

impl Battle {
    pub(crate) fn learned_technique(
        &self,
        actor: ActorId,
        action: crate::ActionKey,
    ) -> Option<PreparedTechnique> {
        let row = self.prepared.technique(actor, action)?;
        (!self.is_form_finisher(actor, action)
            && self
                .technique_is_current(actor, row.catalogue)
                .unwrap_or(true))
        .then_some(*row)
    }

    /// Project the next use without spending TP, incrementing counts or rolling luck.
    fn elemental_variant(
        &self,
        actor: ActorId,
        base: &PreparedTechnique,
    ) -> Option<(PreparedTechnique, u16)> {
        let element = crate::damage::resolve_element(
            crate::HitElement::Inherited,
            &self.actors[actor.index()],
        )?;
        let setup = &self.prepared.actor_setup[actor.index()];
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
        if !self.prepared.actor_setup[actor.index()].uses_elemental_range(&row) {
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
        mut random: crate::Random,
        selection: Option<crate::ActionKey>,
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
        random: &mut crate::Random,
    ) -> (
        PreparedTechnique,
        Option<&std::sync::Arc<crate::ActionDefinition>>,
    ) {
        let Some((variant, uses)) = self.elemental_variant(actor, &command) else {
            return (command, None);
        };
        // A lucky alternate takes precedence over the weapon element.
        if let crate::ActionExecution::Attack(attack) =
            &self.prepared.actions[command.action].execution
            && let Some(entry) = &attack.entry
            && entry.roll_lucky(uses, self.actors[actor.index()].equipment.luck, random)
        {
            return (command, Some(&entry.alternate));
        }
        (variant, None)
    }

    /// Elemental weapon bonuses select a complete arte before its use is counted.
    pub(crate) fn elemental_action(
        &mut self,
        actor: ActorId,
        action: crate::ActionKey,
    ) -> (
        crate::ActionKey,
        Option<std::sync::Arc<crate::ActionDefinition>>,
    ) {
        let Some(&command) = self.prepared.technique(actor, action) else {
            return (action, None);
        };
        let mut random = self.random;
        let (selected, alternate) = self.resolve_elemental(actor, command, &mut random);
        let alternate = alternate.cloned();
        self.random = random;
        (selected.action, alternate)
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

    /// Shared by menu confirmation and command admission. Revival selects a
    /// fallen actor. Other casts may select an unavailable actor only when
    /// their targeted recovery can help that actor.
    pub fn technique_target_eligible(
        &self,
        actor: ActorId,
        action: crate::ActionKey,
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
        if recipient.available() {
            return true;
        }
        let Some(cast) = self.prepared.casting(row.action) else {
            return revival;
        };
        cast.release
            .targeted_recovery(&self.actors, actor, target)
            .any(|pulse| pulse.accepts(recipient))
    }

    pub(crate) fn queued_technique(
        &self,
        actor: ActorId,
    ) -> Option<crate::control::PendingTechnique> {
        self.runtime
            .get(actor.index())?
            .control
            .as_ref()?
            .queued_technique
    }

    pub fn pending_technique(&self, actor: ActorId) -> Option<crate::ActionKey> {
        Some(self.queued_technique(actor)?.action)
    }

    pub fn pending_technique_issuer(&self, actor: ActorId) -> Option<crate::ControllerPort> {
        self.queued_technique(actor)?.issuer
    }

    /// Target retained by an explicit Tech command, kept separate from the
    /// actor's ordinary decision target until the command is released.
    pub fn pending_technique_target(&self, actor: ActorId) -> Option<ActorId> {
        self.queued_technique(actor)?.target
    }

    pub(crate) fn clear_technique_command(&mut self, actor: ActorId) {
        if let Some(control) = &mut self.runtime[actor.index()].control {
            control.queued_technique = None;
        }
    }

    pub(crate) fn clear_matching_technique_command(
        &mut self,
        actor: ActorId,
        action: crate::ActionKey,
    ) {
        if self
            .pending_technique(actor)
            .is_some_and(|pending| pending == action)
        {
            self.clear_technique_command(actor);
        }
    }

    pub(crate) fn resolve_queued_target(
        &mut self,
        actor: ActorId,
        command: crate::control::PendingTechnique,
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
        let mut eligible = self.actors.iter().enumerate().filter(|(index, _)| {
            self.technique_target_eligible(actor, action, ActorId(*index as u8))
        });
        let recipient = if row.capabilities.revives {
            eligible.next()
        } else {
            eligible.min_by_key(|(_, candidate)| {
                (
                    candidate.hp_percent(),
                    std::cmp::Reverse(candidate.control_slot.index()),
                )
            })
        };
        Ok(recipient.map(|(index, _)| ActorId(index as u8)))
    }

    pub(crate) fn request_queued_technique(
        &mut self,
        actor: ActorId,
        cues: &mut Vec<crate::Cue>,
    ) -> Result<bool> {
        let index = actor.index();
        if self.actors[index].control != Control::Auto || !self.decision_ready(actor) {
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
        if !self
            .prepared
            .meets_activation_requirements(&self.actors[index], binding)
        {
            self.clear_technique_command(actor);
            return Ok(false);
        }
        let Some(target) = self.resolve_queued_target(actor, pending)? else {
            // Another party member may have revived the last fallen ally while we waited.
            if binding.capabilities.revives {
                self.clear_technique_command(actor);
            }
            return Ok(false);
        };
        if !self.technique_target_eligible(actor, action, target) {
            self.clear_technique_command(actor);
            return Ok(false);
        }
        if self.prepared.special_guard(actor) == Some(action) {
            return self.start_special_guard(actor, action, cues);
        }
        let range = self.selection_technique(actor, binding).player_range;
        // A queued dive jumps on arrival and checks its attack height on descent.
        let jump_before_attack = binding.capabilities.target == TechniqueTarget::Enemy
            && self.pending_aerial_jump(actor, Some(action));
        let Ok(candidate) = self.approach_candidate(actor, action, range, jump_before_attack, None)
        else {
            return Ok(false);
        };
        if binding.capabilities.target != TechniqueTarget::Enemy {
            let request = crate::ActionRequest {
                actor,
                target,
                action,
            };
            if self.action_rejection(request)?.is_some() {
                return Ok(false);
            }
            if crate::conditions::paralysis_controller_roll(&self.actors[index], &mut self.random) {
                self.clear_technique_command(actor);
                self.begin_paralysis(actor, cues);
                return Ok(true);
            }
            self.runtime[index].support_target = target;
            self.actors[index].movement.forward = 0.;
            self.start_admitted_action(request, cues)?;
            return Ok(true);
        }
        let definition = self.prepared.actor_setup[index]
            .control
            .as_ref()
            .context("queued command has no controller")?;
        let parameters = crate::ApproachParameters {
            minimum: candidate.range[0],
            maximum: candidate.range[1],
            motion: definition.motions.map(|motions| motions.run),
            motion_rate: 0.5,
            speed: definition.run_speed,
            turn_ticks: definition.turn_ticks,
        };
        let accepted = self.begin_approach(
            crate::ActionRequest {
                actor,
                target,
                action,
            },
            None,
            parameters,
            self.approach_range_required(actor),
        )?;
        if accepted {
            self.set_decision_target(actor, target)?;
        }
        Ok(accepted)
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
        cues: &mut Vec<crate::Cue>,
    ) -> Result<()> {
        if self.phase() != crate::BattlePhase::Combat
            || actor == owner
            || !self
                .actors
                .get(actor.index())
                .is_some_and(crate::Actor::accepts_assist)
        {
            return Ok(());
        }
        let Some(binding) = self.assigned_action(actor, technique) else {
            return Ok(());
        };
        if self.with_command_cues(cues, |battle| {
            battle.queue_technique_command(actor, binding, None, owner)
        })? {
            let count = &mut self.ledger.achievements[owner.index()].assist_commands;
            *count = count.saturating_add(1);
        }
        Ok(())
    }
}

#[cfg(test)]
mod elemental_tests {
    use super::*;
    use crate::{ActionKey, ActionRequest, BattleInput, Element, Side};
    use std::sync::Arc;

    fn prepared_pair(battle_form: bool, element: Element, minimum: u16) -> Result<PreparedBattle> {
        let base = crate::tests::technique(ActionKey(0), 0);
        let mut variant = crate::tests::technique(ActionKey(1), 1);
        variant.element = Some(element);
        let mut owner = crate::tests::actor(Side::Party);
        owner.control = Control::Auto;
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
            prepared.resources.actions.entries[0] = Arc::new(crate::tests::cast(1, 7));
            let error = prepared.finish().err().expect("attack replacing a spell");
            assert!(format!("{error:#}").contains("two martial artes or two spells"));

            // Even a cast missing its spell and summon flags cannot replace an attack.
            let mut prepared = pair()?;
            prepared.resources.actions.entries[1] = Arc::new(crate::tests::cast(1, 0));
            assert!(prepared.finish().is_err());
        }
        Ok(())
    }

    fn assert_selection(battle: &mut Battle, actor: ActorId, expected: PreparedTechnique) {
        let base = battle.prepared_techniques(actor)[0];
        assert_eq!(battle.selection_technique(actor, base), expected);
        assert_eq!(
            battle.elemental_action(actor, base.action).0,
            expected.action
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
                let learner = catalogue.member(ActorId(0), &[0], &[(0, 199), (1, 49)])?;
                let mut battle = prepared_pair(battle_form, element, 200)?
                    .with_technique_learning_members(vec![learner])?
                    .finish()?;
                let request = ActionRequest {
                    actor: ActorId(0),
                    target: ActorId(1),
                    action: ActionKey(0),
                };
                battle.record_unison_use(ActorId(0), ActionKey(1))?;
                assert_eq!(battle.technique_uses(ActorId(0), TechniqueId(1)), Some(49));
                battle.start(request, &mut vec![])?;
                let (&id, action) = battle.sequences().next().expect("elemental action starts");
                assert_eq!(action.action, ActionKey(1));
                assert_eq!(battle.technique_uses(ActorId(0), TechniqueId(0)), Some(200));
                assert_eq!(battle.technique_uses(ActorId(0), TechniqueId(1)), Some(50));
                assert_eq!(battle.actors[0].proficiency, 4);
                assert_eq!(battle.technique_acquisitions().len(), usize::from(enabled));
                while battle.timed_hold_remaining().is_some() {
                    battle.step(BattleInput::default())?;
                }
                battle.step(BattleInput::default())?;
                assert_eq!(battle.actors[0].tp, if enabled { 8 } else { 1 });
                battle.step(BattleInput {
                    interrupt: vec![id],
                    ..Default::default()
                })?;
                battle.actors[0].equipment.base_element = None;
                assert_eq!(
                    battle.learned_technique(ActorId(0), ActionKey(1)).is_some(),
                    enabled
                );
                if enabled {
                    battle.actors[0].tp = 15;
                    battle.start(
                        ActionRequest {
                            action: ActionKey(1),
                            ..request
                        },
                        &mut vec![],
                    )?;
                    assert_eq!(battle.technique_uses(ActorId(0), TechniqueId(1)), Some(51));
                    assert_eq!(battle.actors[0].proficiency, 4);
                    assert_eq!(battle.technique_acquisitions().len(), 1);
                    battle.step(BattleInput::default())?;
                    assert_eq!(battle.actors[0].tp, 3);
                }
            }
        }
        Ok(())
    }
}
