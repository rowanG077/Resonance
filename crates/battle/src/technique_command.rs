use crate::{ActorId, Battle, Control, PreparedBattle};
use anyhow::{Context, Result, ensure};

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
        for (base, element, variant, minimum) in variants {
            ensure!(
                base != variant
                    && self
                        .resources
                        .elemental_variants
                        .insert(variant, (base, element, minimum))
                        .is_none(),
                "ambiguous elemental arte relationship"
            );
        }
        Ok(self)
    }
    pub(crate) fn validate_actor_techniques(&self) -> Result<()> {
        let mut substitutions = std::collections::BTreeSet::new();
        for (&variant, &(base, element, _)) in &self.resources.elemental_variants {
            ensure!(
                self.resources.elemental_base(base).is_none(),
                "an elemental variant cannot itself be a base"
            );
            let mut admitted = false;
            for (index, setup) in self.resources.actor_setup.iter().enumerate() {
                let technique = |id| setup.techniques.iter().find(|row| row.catalogue == id);
                let Some(row) = technique(variant) else {
                    continue;
                };
                let source = technique(base).context("elemental variant has no prepared base")?;
                ensure!(
                    substitutions.insert((index, base, element)),
                    "ambiguous elemental arte relationship for actor {index}, base {base}, element {element:?}"
                );
                ensure!(
                    row.element == Some(element),
                    "elemental variant has no matching element"
                );
                admitted = true;
                // A reassigned guard is self-targeted and never substituted for this actor.
                if setup.special_guard == Some(source.action)
                    || setup.special_guard == Some(row.action)
                {
                    continue;
                }
                row.capabilities
                    .validate_elemental_variant(source.capabilities)?;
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
                            minimum > 0 && setup.techniques.iter().any(|row| row.catalogue == arte)
                        }),
                    "invalid prepared cast replacement"
                );
            }
            for rule in &setup.martial_finishers {
                rule.validate(setup, self.actors.len())?;
            }
            let mut actions = std::collections::BTreeSet::new();
            let mut catalogues = std::collections::BTreeSet::new();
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
        if self
            .learning_members
            .iter()
            .find(|member| member.actor == actor)
            .is_some_and(|member| !member.member.current().contains(&row.catalogue))
        {
            return None;
        }
        Some(*row)
    }

    /// Project the next use without spending TP, incrementing counts or rolling luck.
    fn elemental_variant(
        &self,
        actor: ActorId,
        base: &PreparedTechnique,
    ) -> Option<(PreparedTechnique, u16)> {
        let uses = self
            .technique_uses(actor, base.catalogue)
            .unwrap_or(0)
            .saturating_add(1)
            .min(resonance_content::arte::MAX_USES);
        let element = crate::damage::resolve_element(
            crate::HitElement::Inherited,
            &self.actors[actor.index()],
        )?;
        let links = &self.prepared.elemental_variants;
        let (variant, minimum) = self.prepared_techniques(actor).iter().find_map(|row| {
            let &(source, required, minimum) = links.get(&row.catalogue)?;
            (source == base.catalogue && required == element).then_some((row, minimum))
        })?;
        // Guard startup and self-targeting belong to the actor's exact action.
        let guard = self.prepared.special_guard(actor);
        if uses < minimum || guard == Some(base.action) || guard == Some(variant.action) {
            return None;
        }
        Some((*variant, uses))
    }

    /// A form's deterministic substitution sets reach and combo identity.
    /// The command still names the requested arte for admission and payment.
    pub(crate) fn selection_technique(
        &self,
        actor: ActorId,
        row: PreparedTechnique,
    ) -> PreparedTechnique {
        if self.prepared.actor_setup[actor.index()].battle_form
            && let Some((variant, _)) = self.elemental_variant(actor, &row)
        {
            return variant;
        }
        row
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
        let Some((variant, uses)) = self
            .prepared
            .technique(actor, action)
            .and_then(|base| self.elemental_variant(actor, base))
        else {
            return (action, None);
        };
        // A lucky alternate takes precedence over the weapon element.
        // Select its existing inline track here so the luck roll happens once.
        if let crate::ActionExecution::Attack(attack) = &self.prepared.actions[action].execution
            && let Some((
                0,
                crate::AttackEvent::ChooseLucky {
                    variants,
                    minimum_uses,
                    luck_divisor,
                },
            )) = attack.events.first()
            && crate::attack::roll_lucky_alternate(
                uses,
                *minimum_uses,
                self.actors[actor.index()].equipment.luck,
                *luck_divisor,
                &mut self.random,
            )
        {
            return (action, Some(std::sync::Arc::clone(&variants[1])));
        }
        (variant.action, None)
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
        self.prepared_techniques(actor)
            .iter()
            .find(|row| row.catalogue == catalogue)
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
        let Some(row) = self.learned_technique(actor, action) else {
            return false;
        };
        self.prepared_target_eligible(actor, &row, target)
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
        side_matches
            && if row.capabilities.revives {
                recipient.availability == crate::ActorAvailability::Dead
            } else {
                recipient.available()
                    || self.prepared.casting(row.action).is_some_and(|cast| {
                        cast.release
                            .targeted_recovery(allied)
                            .any(|pulse| pulse.accepts(recipient))
                    })
            }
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
        let Ok(candidate) = self.approach_candidate(actor, action, range, jump_before_attack)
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
        if !self.technique_ready(actor, action) || self.prepared.casting(action).is_some() {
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
    use crate::{ActionKey, ActionRequest, BattleInput, Side};
    use resonance_content::arte::elemental;
    use std::sync::Arc;

    fn prepared_pair(battle_form: bool, guard: Option<ActionKey>) -> Result<PreparedBattle> {
        let mut base = crate::tests::technique(ActionKey(0), 0);
        let mut variant = crate::tests::technique(ActionKey(1), 1);
        variant.element = Some(crate::Element::Ice);
        for row in [&mut base, &mut variant] {
            if guard == Some(row.action) {
                row.capabilities.target = TechniqueTarget::SelfTarget;
            }
        }
        let mut owner = crate::tests::actor(Side::Party);
        owner.equipment.base_element = variant.element;
        let setup = crate::ActorSetup {
            techniques: vec![base, variant],
            battle_form,
            special_guard: guard,
            ..Default::default()
        };
        PreparedBattle::new(
            vec![
                (owner, setup),
                (crate::tests::actor(Side::Enemy), Default::default()),
            ],
            vec![crate::tests::action(1), crate::tests::action(1)].into(),
            1,
        )?
        .with_elemental_variants([(
            base.catalogue,
            crate::Element::Ice,
            variant.catalogue,
            1,
        )])
    }

    #[test]
    fn elemental_links_are_checked_before_party_or_unison_admission() -> Result<()> {
        for battle_form in [false, true] {
            prepared_pair(battle_form, None)?.finish()?;
            for capabilities in [
                TechniqueCapabilities {
                    requires_overlimit: true,
                    ..Default::default()
                },
                TechniqueCapabilities {
                    hp_below_percent: Some(50),
                    ..Default::default()
                },
                TechniqueCapabilities {
                    target: TechniqueTarget::Ally,
                    ..Default::default()
                },
            ] {
                let mut prepared = prepared_pair(battle_form, None)?;
                prepared.resources.actor_setup[0].techniques[1].capabilities = capabilities;
                assert!(prepared.finish().is_err());
            }
            // Even a cast missing its spell and summon flags cannot replace an attack.
            let mut prepared = prepared_pair(battle_form, None)?;
            prepared.resources.actions.entries[1] = Arc::new(crate::tests::cast(1, 0));
            assert!(prepared.finish().is_err());
        }
        Ok(())
    }

    #[test]
    fn elemental_variants_are_unique_per_fighter() -> Result<()> {
        let ice = crate::Element::Ice;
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
            let actor = ActorId(index as u8);
            assert_eq!(battle.selection_technique(actor, base), expected);
            assert_eq!(
                battle.elemental_action(actor, base.action).0,
                expected.action
            );
        }
        let error = prepare(vec![base, first, second])
            .err()
            .expect("ambiguous variants");
        assert!(error.to_string().contains("ambiguous elemental arte"));
        Ok(())
    }

    #[test]
    fn elemental_substitution_cannot_replace_or_select_a_guard() -> Result<()> {
        let actor = ActorId(0);
        for guard in [None, Some(ActionKey(0)), Some(ActionKey(1))] {
            let mut battle = prepared_pair(true, guard)?.finish()?;
            let base = battle.prepared_techniques(actor)[0];
            let variant = battle.prepared_techniques(actor)[1];
            let expected = if guard.is_some() { base } else { variant };
            assert_eq!(battle.selection_technique(actor, base), expected);
            assert_eq!(
                battle.elemental_action(actor, base.action).0,
                expected.action
            );
        }
        Ok(())
    }

    #[test]
    fn elemental_use_learns_at_fifty_and_remains_available_without_equipment() -> Result<()> {
        for (battle_form, enabled) in [(false, false), (false, true), (true, false), (true, true)] {
            for variant in elemental::VARIANTS {
                let mut owner = crate::tests::actor(Side::Party);
                owner.control = crate::Control::Auto;
                owner.equipment.base_element = Some(variant.element);
                owner.tp = 8;
                let mut target = crate::tests::actor(Side::Enemy);
                target.position[0] = 100.;
                let definition = |tp_cost| crate::ActionDefinition {
                    normal: None,
                    tp_cost,
                    execution: crate::ActionExecution::Attack(crate::tests::attack(1)),
                };
                // Runtime catalogue positions deliberately differ from every native selector.
                let mut catalogue = crate::tests::learning_catalogue(2, &[0, 1]);
                catalogue.link_elemental(0, 1, variant.element);
                let member = crate::learning::LearningCatalogue::new(Arc::new(catalogue.build()))?
                    .with_elemental_learning(enabled)
                    .prepare_member(crate::learning::LearningEntry {
                        character: crate::tests::learning_owner(),
                        level: 1,
                        balance: 0,
                        angel_progress: 1,
                        current: [TechniqueId(0)].into_iter().collect(),
                        counts: [(TechniqueId(0), 199), (TechniqueId(1), 49)]
                            .into_iter()
                            .collect(),
                    })?;
                let mut promoted = crate::tests::technique(ActionKey(1), 1);
                promoted.element = Some(variant.element);
                let mut battle = PreparedBattle::new(
                    vec![
                        (
                            owner,
                            crate::ActorSetup {
                                battle_form,
                                techniques: vec![
                                    crate::tests::technique(ActionKey(0), 0),
                                    promoted,
                                ],
                                ..Default::default()
                            },
                        ),
                        (target, Default::default()),
                    ],
                    vec![definition(7), definition(12)].into(),
                    1,
                )?
                .with_elemental_variants([(TechniqueId(0), variant.element, TechniqueId(1), 200)])?
                .with_technique_learning_members(vec![crate::learning::TechniqueLearningMember {
                    actor: ActorId(0),
                    member,
                }])?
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
