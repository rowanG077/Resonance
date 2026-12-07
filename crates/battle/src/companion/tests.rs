use super::*;
use crate::tests::scenario::Step::{Hold, Wait};
use crate::{
    ActionId, ActionKey, Activity, ActorAvailability, Cue, Random, RecoveryTargets,
    TechniqueCapabilities, TechniqueTarget, tests::action_request,
};
use crate::{
    NormalAttack::{Low, Neutral, Thrust},
    action_selection::BufferedAction::{Normal, Technique},
    control::NormalState::Attack,
};
use crate::{
    RecoveryBenefit::{Restore, Resurrect},
    RecoveryTargets::{Caster, LivingAllies, OpponentTarget, OtherAllies, SceneTarget, Target},
    SpellOrigin::{SceneCasterRoot, SceneFixed},
    TechniqueTarget::{Ally, Enemy, SelfTarget},
    conditions::Condition::{Flare, PoisonMild, Weak},
    tests::heal,
};
use resonance_content::arte::AiTargetScope::{self, Group, Single};
use resonance_content::{observe, scenarios};

use crate::tests::{cast_mut, recovery};
use crate::{Control, DecisionDefinition, RecoveryBenefit, Side};
use crate::{NormalAttack, PreparedBattle, TechniqueId};
use std::sync::Arc;

#[path = "movement_tests.rs"]
mod movement_tests;

#[path = "probability_tests.rs"]
mod probability_tests;

// All scenarios use party slot 2 as the autonomous fighter. Its decision
// stream remains independent from the battle while inspecting selections.
const AI: ActorId = ActorId(2);
const SPELL: ActionKey = ActionKey(7);
const LEADER: ActorId = ActorId(0);
const ALLY: ActorId = ActorId(1);
const REVIVE: RecoveryBenefit = Resurrect { percent: 30 };
const RESTORE: RecoveryBenefit = Restore { percent: 30 };
const OPPONENT: ActorId = ActorId(3);

impl selection::Selection<'_, '_> {
    #[track_caller]
    fn opening_request(&mut self) -> Result<crate::ActionRequest> {
        match self.opening()?.action {
            OpeningAction::Action(r) => Ok(r),
            other => panic!("expected opening command, chose {other:?}"),
        }
    }
}

impl Battle {
    fn selector<'a, 'r>(&'a self, random: &'r mut Random) -> selection::Selection<'a, 'r> {
        selection::Selection {
            battle: self,
            owner: AI,
            policy: self.companion_policy(AI).unwrap(),
            random,
        }
    }

    fn moderate<'a, 'r>(&'a self, random: &'r mut Random) -> Result<Selection<'a, 'r>> {
        let mut s = self.selector(random);
        let definition = self.prepared.actor_setup[AI].companion.as_ref().unwrap();
        s.policy = definition.resolve([1, 6, 2])?;
        Ok(s)
    }

    fn first_offense(&self) -> Option<ActionKey> {
        let mut random = self.random;
        self.selector(&mut random)
            .offensive_candidates(OPPONENT, selection::Choice::Combo)
            .next()
            .map(|r| r.action)
    }

    fn set_strategy(&mut self, choices: [u8; 3]) -> Result<()> {
        self.refresh_strategy(&rows(self, choices))
    }

    fn decide(&mut self) -> Result<()> {
        self.advance_companion_ai(AI, &mut Vec::new())
    }

    fn start_companion_normal(&mut self) -> Result<ActionId> {
        let mut cues = vec![];
        self.start_admitted_action(action_request(2, ActionKey(0), 3), &mut cues)?;
        crate::tests::cue_values!(cues, Cue::Started { action, .. } => *action)
            .next()
            .context("companion normal did not start")
    }

    fn next_companion_action(&mut self, limit: usize) -> Result<&crate::action::Sequence> {
        self.idle_until(limit, |battle, _| battle.actor_sequence(AI).is_some())?;
        Ok(self.actor_sequence(AI).unwrap().1)
    }
}

pub(crate) fn inert_decision(prepared: &mut PreparedBattle, actor: ActorId) -> DecisionDefinition {
    let definition = DecisionDefinition {
        idle_ticks: 0,
        idle_variation: 0,
    };
    prepared.resources.actor_setup[actor].decision = Some(definition);
    definition
}

pub(crate) fn prepared() -> Result<PreparedBattle> {
    use Control::*;
    let mut prepared = crate::tests::scenario::formation(
        0x3456,
        Some(10.),
        [
            (Side::Party, Manual, [-300., 100.]),
            (Side::Party, SemiAuto, [-300., -100.]),
            (Side::Party, Auto, [0.; 2]),
            (Side::Enemy, Enemy, [200., 0.]),
            (Side::Enemy, Enemy, [900., 0.]),
        ],
    );
    for actor in &mut prepared.actors {
        actor.guard.recovery_rule.position_bonuses[6] = 13;
        actor.guard.auto_chance = 67;
        actor.guard.pressure = 9;
        actor.guard.recent_hurt_ticks = 11;
    }
    let controls = prepared.controls(3., crate::tests::attack(30));
    for slot in 0..3 {
        let id = ActorId(slot);
        inert_decision(&mut prepared, id);
        let setup = &mut prepared.resources.actor_setup[id];
        setup.control = Some(controls.clone());
        setup.companion = Some(crate::tests::companion_profile(
            [1, 5, 2],
            std::array::from_fn(|index| {
                let reserve = (index as u8 + 1) * 10;
                PolicyLimits {
                    tp_reserve_percent: reserve,
                    healing_threshold_percent: 90 - reserve,
                    buff_max_level_advantage: 8,
                    idle_tp_reserve_percent: reserve,
                }
            }),
        ));
    }
    prepared.resources.actions.insert(recovery_cast(
        crate::tests::heal(30),
        RecoveryTargets::Target,
        0,
    ));
    Ok(prepared)
}

fn recovery_cast(
    benefit: RecoveryBenefit,
    targets: RecoveryTargets,
    cost: u16,
) -> crate::ActionDefinition {
    let mut action = crate::tests::cast(30, cost);
    let release = Arc::make_mut(&mut cast_mut(&mut action).release);
    release.projectiles.clear();
    release.recovery = vec![recovery(0, targets, benefit)];
    action
}

impl PreparedBattle {
    fn party_hp(&mut self, hp: [i32; 3]) {
        for (actor, value) in self.actors.iter_mut().zip(hp) {
            actor.hp = value;
        }
    }

    fn support_spell(&mut self) -> &mut crate::PreparedSpell {
        let spell = self.resources.actor_setup[AI].techniques[0].action;
        Arc::make_mut(&mut cast_mut(self.action_mut(spell.0)).release)
    }

    fn set_area(&mut self, origin: crate::SpellOrigin, inclusive: bool) {
        let spell = self.support_spell();
        spell.origin = origin;
        spell.recovery[0].at = spell.transition_ticks + 1;
        spell.recovery[0].targets = RecoveryTargets::Area {
            radius: 10.,
            inclusive,
        };
    }

    fn fallen(&mut self, id: ActorId) {
        self.actors[id].hp = 0;
        self.actors[id].availability = ActorAvailability::Dead;
    }

    fn elemental_spell(
        mut self,
        action: ActionKey,
        capabilities: TechniqueCapabilities,
    ) -> Result<Self> {
        let element = crate::Element::Ice;
        let mut variant = technique(action, 67, capabilities);
        variant.element = Some(element);
        let setup = &mut self.resources.actor_setup[AI];
        let base = setup.techniques[0].catalogue;
        setup.techniques.push(variant);
        self.with_elemental_variants([(base, element, variant.catalogue, 1)])
    }
}

fn rows(battle: &Battle, choices: [u8; 3]) -> Vec<StrategyRefresh> {
    battle
        .actor_ids()
        .filter(|&id| battle.actors[id].side == Side::Party)
        .map(|actor| StrategyRefresh { actor, choices })
        .collect()
}

fn technique(
    action: ActionKey,
    catalogue: u16,
    capabilities: TechniqueCapabilities,
) -> crate::PreparedTechnique {
    crate::PreparedTechnique {
        capabilities,
        player_range: [0., 800.],
        ai_range: [0., 800.],
        ..crate::tests::technique(action, catalogue)
    }
}

fn spell_capabilities(healing: bool) -> TechniqueCapabilities {
    TechniqueCapabilities {
        spell: true,
        offensive: !healing,
        healing,
        target: if healing { Ally } else { Enemy },
        ..Default::default()
    }
}

fn prepared_with_spell(capabilities: TechniqueCapabilities) -> Result<PreparedBattle> {
    let mut prepared = prepared()?;
    prepared.resources.actor_setup[AI].techniques = vec![technique(SPELL, 66, capabilities)];
    Ok(prepared)
}

fn support(healing: bool, ai_target_scope: AiTargetScope) -> TechniqueCapabilities {
    TechniqueCapabilities {
        healing,
        ai_target_scope,
        ..spell_capabilities(true)
    }
}

fn revival(cost: u16, healing: bool, targets: RecoveryTargets) -> Result<PreparedBattle> {
    let mut prepared = prepared_with_spell(TechniqueCapabilities {
        revives: true,
        healing,
        ..spell_capabilities(targets != RecoveryTargets::OpponentTarget)
    })?;
    *prepared.action_mut(SPELL.0) = recovery_cast(REVIVE, targets, cost);
    Ok(prepared)
}

fn support_opening(prepared: PreparedBattle) -> Result<Option<ActorId>> {
    let mut battle = prepared.finish()?;
    battle.set_strategy([1, 8, 2])?;
    let mut random = battle.random;
    let request = battle.selector(&mut random).opening_request()?;
    let spell = &battle.prepared.actor_setup[2].techniques[0];
    if request.action != spell.action {
        return Ok(None);
    }
    // HP recovery samples the spell once, even if a weaker ally was out of reach.
    if spell.capabilities.healing {
        let mut one_draw = battle.random;
        one_draw.next_u16();
        assert_eq!(random.state(), one_draw.state());
    }
    Ok(Some(request.target))
}

fn revival_candidate(
    benefit: Option<RecoveryBenefit>,
    scope: AiTargetScope,
) -> Result<PreparedBattle> {
    let mut setup = prepared_with_spell(TechniqueCapabilities {
        revives: !matches!(benefit, Some(Restore { .. })),
        ..support(true, scope)
    })?;
    if let Some(benefit) = benefit {
        setup.set_area(SceneCasterRoot, true);
        setup.support_spell().recovery[0].benefits = vec![benefit];
    } else {
        setup.resources.actor_setup[AI].techniques.clear();
    }
    Ok(setup)
}

fn replacement() -> Result<(Battle, ActionKey)> {
    let mut setup = prepared_with_spell(TechniqueCapabilities {
        family: Some(crate::ArteFamily::Finisher),
        ..spell_capabilities(true)
    })?;
    let input = setup.resources.actions.insert(crate::tests::cast(1, 0));
    setup.resources.companion_mut(2).initial_policy = [1, 1, 6];
    let actor = &mut setup.resources.actor_setup[AI];
    actor
        .techniques
        .push(technique(input, 65, spell_capabilities(false)));
    actor.cast_replacements.push(crate::CastReplacement {
        input,
        output: SPELL,
        required_uses: vec![(TechniqueId(65), 50)],
        trigger: crate::CastReplacementTrigger::Chance { one_in: 1 },
    });
    let b = setup.trained(AI, &[65], &[(65, 50), (66, 0)])?.finish()?;
    Ok((b, input))
}

scenarios! {
    automatic_offensive_cast_replaced_by_an_ally_spell_targets_the_caster(
        @owned (mut b, input) = replacement()?; queued in [false, true]
    ) {
        {
            b.runtime[AI].support_target = LEADER;
            if queued {
                assert!(b.queue_technique_target(AI, input, OPPONENT)?);
            }
            b.decide()?;
        } => [
            b.target(AI) => Some(OPPONENT),
            b.actor(b.runtime[AI].support_target)?.side => Side::Party,
        ];
        { b.play(Wait(45))?; } => [
            b.technique_uses(AI, TechniqueId(66)) => Some(1),
            b.actor(AI)?.hp => 80, b.actor(LEADER)?.hp => 50,
        ];
    }

    revival_prefers_the_player_then_the_leader_and_preserves_area_coverage(
        @owned mut setup = revival(48, false, Target)?;
        (control, area, expected) in [
            (Control::Manual, false, ALLY), (Control::Auto, false, LEADER),
            (Control::Manual, true, LEADER),
        ]
    ) {
        {
            for id in [LEADER, ALLY] {
                setup.actors[id].equipment.max_hp = 2000;
                setup.fallen(id);
            }
            if area {
                // Retreating to 500 would leave both outside.
                setup.set_area(SceneCasterRoot, true);
                setup.resources.actor_setup[AI].techniques[0].ai_range = [500., 8000.];
                setup.actors[LEADER].position = [10., 0., 0.];
            }
            setup.actors[LEADER].control = Control::Auto;
            setup.actors[ALLY].control = control;
            setup.actors[AI].equipment.max_tp = 100;
            setup.actors[AI].tp = 100;
            setup.resources.companion_mut(2).initial_policy = [1, 8, 2];
            let mut b = setup.finish()?;
            b.decide()?;
        } => [b.runtime[AI].support_target => expected];
        { b.idle_until(120, |b, _| b.actors[expected].available())?; } =>
            [b.actors[expected].hp => 600, b.actors[AI].tp => 52];
    }

    revival_prefers_a_reachable_leader_without_extra_draws(
        @owned mut setup = revival_candidate(benefit, scope)?;
        (benefit, scope, positions, expected) in [
            (Some(REVIVE), Single, [10., 5.], Some(LEADER)),
            (Some(REVIVE), Single, [11., 5.], Some(ALLY)),
            (Some(REVIVE), Single, [11., 12.], None),
            (Some(heal(30)), Single, [10., 5.], None),
            (None, Single, [10., 5.], None),
            (Some(RESTORE), Single, [10., 5.], Some(LEADER)),
            (Some(REVIVE), Group, [10., 5.], Some(LEADER)),
        ]
    ) {
        {
            let candidates = [LEADER, ALLY].into_iter().zip(positions);
            for (id, x) in candidates.clone() {
                setup.fallen(id);
                setup.actors[id].position = [x, 0., 0.];
            }
            let b = setup.finish()?;
            if let Some(benefit) = benefit {
                for (id, x) in candidates {
                    let allowed = b.technique_target_eligible(AI, SPELL, id);
                    assert_eq!(allowed, x <= 10. && benefit != heal(30), "manual at {x}");
                }
            }
            let mut random = b.random;
            let request = b.selector(&mut random).revival();
            let mut draws = b.random;
            draws.next_u16();
            if expected.is_some() {
                draws.next_u16();
            }
        } => [request.map(|r| r.target) => expected, random.state() => draws.state()];
    }

    companion_heals_the_weakest_reachable_ally_with_one_draw(
        @owned mut setup = prepared_with_spell(TechniqueCapabilities {
            target, ..support(true, if targets == LivingAllies { Group } else { Single })
        })?;
        (target, targets, leader_hp, owner_hp, expected) in [
            (Ally, Caster, 1, 100, None),
            (Ally, Caster, 50, 1, Some(AI)),
            (SelfTarget, Target, 1, 100, None),
            (SelfTarget, SceneTarget, 50, 1, Some(AI)),
            (SelfTarget, LivingAllies, 1, 100, Some(AI)),
            (Ally, LivingAllies, 1, 100, Some(LEADER)),
            (SelfTarget, OtherAllies, 1, 100, Some(AI)),
            (Ally, OtherAllies, 50, 1, None),
            (Ally, OpponentTarget, 1, 100, None),
            (Enemy, Target, 1, 100, None),
            (SelfTarget, Caster, 1, 2, Some(AI)),
            (Ally, Target, 1, 2, Some(LEADER)),
            (Ally, Target, 1, 1, Some(AI)),
        ]
    ) {
        {
            setup.support_spell().recovery[0].targets = targets;
            setup.actors[LEADER].hp = leader_hp;
            setup.actors[AI].hp = owner_hp;
            if targets == LivingAllies {
                setup.actors[ALLY].hp = 2;
            }
        } => [support_opening(setup)? => expected];
    }

    companion_uses_elemental_heal_scope_and_coverage_for_the_base_command(
        @owned mut setup = prepared_with_spell(spell_capabilities(true))?;
        (caster_hp, expected) in [(100, None), (1, Some(LEADER))]
    ) {
        {
            setup.party_hp([2, 100, caster_hp]);
            setup.actors[AI].equipment.base_element = Some(crate::Element::Ice);
            // Only the base spell is affordable. Its group variant excludes the caster.
            let action = setup.resources.actions.insert(recovery_cast(heal(40), OtherAllies, 50));
            setup.resources.actor_setup[AI].battle_form = true;
            let setup = setup.elemental_spell(action, support(true, Group))?;
        } => [support_opening(setup)? => expected];
    }

    autonomous_heal_reconsiders_a_changed_spell_but_player_orders_still_cast(
        @owned mut setup = prepared_with_spell(spell_capabilities(true))?;
        (benefit, targets, healing) in [
            (RecoveryBenefit::Haste { percent: 20, updates: 1800 }, Target, false),
            (heal(40), Caster, true),
        ]
    ) {
        {
            setup.actors[LEADER].hp = 1;
            let action = setup.resources.actions.insert(recovery_cast(benefit, targets, 0));
            setup.resources.companion_mut(2).initial_policy = [1, 8, 2];
            let mut b = setup.elemental_spell(action, support(healing, Single))?.finish()?;
            // Haste is disabled. The caster-only heal is enabled but misses the ally.
            b.set_technique_enabled(AI, action, healing)?;
            let mut explicit = b.clone();
            b.decide()?;
        } => [b.runtime[AI].support_target => LEADER, b.runtime[AI].task().approach().is_some()];
        {
            b.actors[AI].equipment.base_element = Some(crate::Element::Ice);
            b.update_approach(AI, &mut Vec::new())?;
        } => [b.runtime[AI].task().approach().is_none(), b.actor_sequence(AI).is_none()];
        { explicit.actors[AI].equipment.base_element = Some(crate::Element::Ice); } =>
            [explicit.queue_technique_target(AI, SPELL, LEADER)?];
        { explicit.decide()?; } => [explicit.actor_sequence(AI).unwrap().1.action => action];
    }

    companion_skips_restore_at_a_weak_allys_hp_cap(
        @owned mut setup = prepared_with_spell(spell_capabilities(true))?; hp in [49, 50]
    ) {
        {
            for limits in &mut setup.resources.companion_mut(2).limits {
                limits.healing_threshold_percent = 65;
            }
            setup.party_hp([hp, 100, 100]);
            setup.actors[LEADER].conditions = crate::tests::base_condition(Weak);
            setup.support_spell().recovery[0].benefits = vec![RESTORE];
        } => [support_opening(setup)? => (hp < 50).then_some(LEADER)];
    }

    companion_checks_the_area_of_a_self_targeted_heal(
        @owned mut setup = prepared_with_spell(TechniqueCapabilities {
            target: SelfTarget, ..spell_capabilities(true)
        })?;
        (origin, inclusive, x, expected) in [
            (SceneCasterRoot, true, 110., true), (SceneCasterRoot, false, 110., false),
            (SceneFixed { position: [0.; 3] }, false, 9., true),
            (SceneFixed { position: [0.; 3] }, true, 100., false),
        ]
    ) {
        {
            setup.set_area(origin, inclusive);
            setup.actors[AI].hp = 100;
            setup.actors[AI].position = [100., 0., 0.];
            setup.actors[LEADER].hp = 1;
            setup.actors[LEADER].position = [x, 0., 0.];
        } => [support_opening(setup)?.is_some() => expected];
    }

    companion_uses_cleanse_for_either_ailment_category_but_not_for_buffs(
        @owned mut setup = prepared_with_spell(support(false, scope))?;
        (condition, scope, count, should_cast) in [
            (PoisonMild, Single, 1, true), (Weak, Single, 1, true), (Flare, Single, 1, false),
            (PoisonMild, Group, 1, false), (PoisonMild, Group, 2, true),
        ]
    ) {
        {
            let pulse = &mut setup.support_spell().recovery[0];
            pulse.benefits = vec![crate::conditions::Cure::Ailments.into()];
            if scope == Group {
                pulse.targets = LivingAllies;
            }
            for actor in &mut setup.actors[..count] {
                actor.conditions = crate::tests::base_condition(condition);
            }
            let selected = support_opening(setup)?;
        } => [selected.is_some() => should_cast, selected.is_none_or(|id| id.index() < count)];
    }
}

#[test]
fn companions_seek_beneficial_heals_and_buffs_for_living_allies() -> Result<()> {
    use crate::RecoveryBenefit::{Hp, Revive, ReviveByDistance, Stat};
    use crate::conditions::Condition::{AttackUp, LongChant};
    let stat = |condition| Stat {
        condition,
        percent: 10,
        duration: Some(600),
    };
    let boost = stat(AttackUp);
    let hp = heal(20);
    let distance = ReviveByDistance(resonance_content::battle_scene::DistanceRecovery {
        percent: 50,
        distance_step: 36,
        threshold: 25,
        far_percent: 30,
    });
    for (revives, benefits, should_cast) in [
        (true, vec![REVIVE, boost], false),
        (false, vec![REVIVE, boost], false),
        (false, vec![REVIVE, hp], false),
        (true, vec![boost], false),
        (true, vec![hp], false),
        (true, vec![distance], false),
        (false, vec![boost], true),
        (false, vec![stat(LongChant)], false),
        (false, vec![hp], true),
        (false, vec![RESTORE], true),
        (false, vec![distance], true),
        (false, vec![Revive { fallen_hp: 75 }], true),
    ] {
        let healing = benefits
            .iter()
            .any(|b| matches!(b, Hp { .. } | Restore { .. } | ReviveByDistance(_)));
        let mut setup = prepared_with_spell(TechniqueCapabilities {
            revives,
            healing,
            ..spell_capabilities(true)
        })?;
        setup.support_spell().recovery[0].benefits = benefits.clone();
        setup.actors[LEADER].hp = 1;
        assert_eq!(
            support_opening(setup)?.is_some(),
            should_cast,
            "revives={revives} {benefits:?}"
        );
    }
    Ok(())
}

scenarios! {
    strategy_changes_only_policy_and_applies_atomically(@owned mut prepared = prepared()?) {
        {
            prepared.resources.actor_setup[2].decision = None;
            let mut b = prepared.finish()?;
            b.actors[2].hp = 42;
            b.actors[2].movement.forward = 3.;
            b.runtime[2].idle_timer = 17;
            let mut refresh = rows(&b, [2, 1, 6]);
            refresh[2].choices = [255, 0, 0];
        } => [
            b.refresh_strategy(&refresh).is_err(), b.companion_choices(LEADER).unwrap() => [0; 3],
        ];
        { b.set_strategy([2, 1, 6])?; } => [
            b.companion_policy(AI).unwrap().position => PositionStrategy::SkillsAndMagic,
            b.actors[2].guard.recovery_bonus => 13,
            (b.actors[2].hp, b.runtime[2].idle_timer) => (42, 17),
            b.actors[2].movement.forward => 3., b.refresh_strategy(&refresh[..2]).is_err(),
        ];
    }
}

scenarios! {
    normal_fallback_repeats_scatter_and_keeps_modded_target_handlers(@owned mut setup = prepared()?) {
        {
            setup.resources.companion_mut(2).defaults = [4, 5, 2];
            let mut b = setup.finish()?;
            b.set_decision_target(LEADER, OPPONENT)?;
            b.set_decision_target(ALLY, ActorId(4))?;
            // Two exhausted 16-draw visits, then a normal direction draw.
            let mut expected = b.random;
            for _ in 0..33 {
                expected.next_u16();
            }
            b.decide()?;
        } => [b.random.state() => expected.state(), b.target(AI) => Some(OPPONENT)];
        {
            let mut setup = prepared()?;
            let definition = setup.resources.companion_mut(2);
            definition.defaults = [1, 5, 2];
            definition.target_strategies[0] = crate::TargetPolicy::Farthest;
            let mut b = setup.finish()?;
            let definition = b.prepared.actor_setup[AI].companion.as_ref().unwrap();
        } => [definition.resolve([0; 3])?.target => crate::TargetPolicy::Farthest];
        { b.set_strategy([1, 5, 2])?; b.decide()?; } => [b.target(AI) => Some(ActorId(4))];
    }
}

#[path = "command_tests.rs"]
mod command_tests;

scenarios! {
    repertoire_tracks_acquisition_forgetting_and_live_enable_masks(
        @owned mut prepared = prepared_with_spell(spell_capabilities(false))?
    ) {
        {
            prepared.resources.actor_setup[2].techniques[0].catalogue = TechniqueId(1);
            let mut b = prepared.trained(AI, &[], &[(1, 0)])?.finish()?;
            let mut random = b.random;
            let mut repertoire = |b: &Battle| b.selector(&mut random).techniques().count();
            let action = SPELL;
        } => [repertoire(&b) => 0];
        { b.record_technique_acquisition(AI, TechniqueId(1))?; } => [repertoire(&b) => 1];
        { b.set_technique_enabled(AI, action, false)?; } =>
            [b.learned_technique(AI, action).is_some(), repertoire(&b) => 0];
        { b.forget_technique(AI, action)?; } => [repertoire(&b) => 0];
        { b.record_technique_acquisition(AI, TechniqueId(1))?; } => [repertoire(&b) => 1];
    }
}

#[test]
fn idle_charge_accumulates_once_per_visit_including_action_admission() -> Result<()> {
    let mut battle = prepared()?.finish().unwrap();

    battle.actors[2].equipment.control_ex.charge = true;
    let slot = battle.actors[2].control_slot.index();
    battle.cast_inputs[slot].attack_held = true;
    battle.runtime[2].idle_timer = 2;
    battle.check_steps([(1, 1), (2, 2), (3, 3), (4, 3)], |battle, &visit| {
        battle.advance_ai(AI, &mut Vec::new())?;
        if visit == 3 {
            assert_eq!(battle.activity(AI), Activity::Approaching);
        }
        Ok(battle.actors[2].control_ex_state.charge_hold)
    })?;
    Ok(())
}

#[test]
fn save_frontlines_selects_support_buffs_by_level_and_known_weakness() -> Result<()> {
    use crate::{
        Element::{Fire, Water},
        RecoveryBenefit::Haste,
        conditions::Buff::{Enchant, PhysicalBoost},
    };
    use resonance_content::battle_conditions::Duration;

    let water = RecoveryBenefit::from(Enchant {
        element: Water,
        duration: Duration {
            ticks: 1200,
            prolonged: 1800,
        },
    });
    let boost = RecoveryBenefit::from(PhysicalBoost {
        percent: 10,
        duration: 1800,
    });
    let haste = Haste {
        percent: 20,
        updates: 1800,
    };
    for (benefit, party_level, known_water, hasted, should_cast) in [
        (water, 20, false, false, false),
        (water, 20, true, false, true),
        (boost, 20, false, false, true),
        (boost, 21, false, false, false),
        (haste, 20, false, false, true),
        (haste, 20, false, true, false),
    ] {
        let (scope, targets, cost) = if benefit == boost {
            (Group, LivingAllies, 35)
        } else {
            (Single, Target, 14)
        };
        let mut p = prepared_with_spell(support(false, scope))?;
        let policy = p.resources.companion_mut(2);
        policy.initial_policy = [1, 4, 1]; // Nearest, Save, Frontlines.
        policy.limits[3].tp_reserve_percent = 75;
        policy.limits[3].buff_max_level_advantage = 0;
        *p.action_mut(SPELL.0) = recovery_cast(benefit, targets, cost);
        for actor in &mut p.actors {
            let party = actor.side == Side::Party;
            actor.equipment.stats.level = if party { party_level } else { 20 };
            if party && hasted {
                actor.haste = crate::ActionRate::new(20, 1800);
            }
        }
        p.actors[AI].equipment.max_tp = 100;
        p.actors[AI].tp = 74;
        // Only the farther enemy is weak to water.
        for (actor, element, known) in [(3, Fire, benefit == water), (4, Water, known_water)] {
            p.actors[actor].weakness_known = known;
            p.actors[actor].equipment.affinities[element as usize + 1] = crate::Affinity::Weak;
        }
        let mut b = p.finish()?;
        let next = b.next_companion_action(120)?;
        let target = next.target;
        if should_cast {
            assert_eq!(next.action, SPELL, "{benefit:?}");
            assert_eq!(b.actors[target].side, Side::Party);
        } else {
            assert!(next.normal.is_some(), "{benefit:?}");
            assert_eq!(target, OPPONENT);
        }
        assert_eq!(b.target(AI), Some(OPPONENT));
    }
    Ok(())
}

scenarios! {
    hold_position_keeps_current_spot_and_suppresses_autonomous_healing(
        @owned mut setup = prepared_with_spell(spell_capabilities(true))?
    ) {
        {
            setup.resources.companion_mut(2).defaults = [1, 7, 3];
            setup.actors[LEADER].hp = 1;
            let mut b = setup.finish()?;
            b.set_control_mode(AI, Control::Manual)?;
            let mut input = crate::ControlInput::neutral(AI);
            input.stick = [100, 0];
            // Run beyond the formation arrival distance before handing control back.
            b.play(Hold(input.into(), 4))?;
        } => [b.actors[AI].movement.locomotion => crate::Locomotion::Run];
        {
            let position = b.actors[AI].position;
            b.set_control_mode(AI, Control::Auto)?;
            let random = b.random.state();
            b.idle()?;
        } => [
            b.activity(AI) => Activity::Idle, b.actors[AI].position => position,
            b.actors[AI].movement.forward => 0.,
            b.actors[AI].movement.locomotion => crate::Locomotion::Idle,
            b.controller(AI).unwrap().run_ticks => 0, b.random.state() => random,
            b.sequences().next().is_none(),
        ];
        { b.set_technique_enabled(AI, SPELL, false)?; } =>
            [b.queue_technique_target(AI, SPELL, LEADER)?];
        {
            b.runtime[AI].idle_timer = 0;
            b.advance_ai(AI, &mut Vec::new())?;
        } => [b.runtime[AI].support_target => LEADER,
            matches!(b.activity(AI), Activity::Casting { .. })];
    }

    hold_position_stops_an_uncommitted_approach_and_preserves_a_queued_order(
        @owned mut setup = prepared_with_spell(spell_capabilities(false))?;
        explicit in [false, true]
    ) {
        {
            setup.resources.actor_setup[AI].techniques[0].player_range = [0., 50.];
            let mut b = setup.finish()?;
            if explicit {
                assert!(b.queue_technique_target(AI, SPELL, OPPONENT)?);
            }
            b.advance_ai(AI, &mut Vec::new())?;
        } => [b.runtime[AI].task().approach().is_some()];
        {
            b.set_strategy([1, 5, 3])?;
            b.update_approach(AI, &mut Vec::new())?;
        } => [
            b.runtime[AI].task().approach().is_some() => explicit,
            b.pending_technique(AI) => explicit.then_some(SPELL),
        ];
    }

    imported_positioning_controls_idle_boundaries_and_timeout(@owned mut prepared = prepared()?) {
        {
            let policy = prepared.resources.companion_mut(2);
            policy.defaults = [1, 5, 3];
            policy.positioning.formation_radius = 600.;
            policy.positioning.idle_arrival_distance = 10.;
            policy.positioning.approach_timeout_ticks = 2;
            let mut b = prepared.finish()?;

            // Request a formation point outside the editable limit, with no obstacle there.
            b.actors[0].movement.steering.home[0] += 1000.;
        } => [b.formation_home(AI)?[0] => 600.];
        { b.actors[2].position = [591., 0., 0.]; } => [!b.return_position(AI)?];
        { b.actors[2].position[0] = 589.; } => [b.return_position(AI)?];
        {
            b.actors[2].position = [0.; 3];
            b.set_strategy([1, 5, 2])?;
            b.decide()?;
            for _ in 0..2 {
                assert!(b.update_approach(AI, &mut Vec::new())?);
            }
        } => [!b.update_approach(AI, &mut Vec::new())?, b.runtime[2].task().approach().is_none()];
    }
}

fn configure_checkpoints(prepared: &mut PreparedBattle) {
    let attack = prepared.attack_mut(0);
    attack.chain_at = Some(2);
    attack.chain_retry_at = Some(6);
}

fn prepared_combo_arte(weapon_reach: bool) -> Result<PreparedBattle> {
    let mut prepared = prepared()?;
    let action = prepared
        .resources
        .actions
        .insert(crate::ActionDefinition::attack(crate::tests::attack(10), 5));
    prepared.resources.actor_setup[2].techniques = vec![technique(
        action,
        10,
        TechniqueCapabilities {
            offensive: true,
            uses_weapon_reach: weapon_reach,
            ..Default::default()
        },
    )];
    Ok(prepared)
}

fn form_replacement(dive: bool) -> Result<(Battle, ActionKey, ActionKey)> {
    let mut prepared = prepared_combo_arte(false)?;
    let finisher = prepared.resources.actions.insert(crate::tests::action(6));
    let setup = &mut prepared.resources.actor_setup[2];
    setup.battle_form = true;
    let policy = setup.companion.as_mut().unwrap();
    policy.defaults = [1, 1, 6];
    let input = setup.techniques[0];
    let mut output = technique(finisher, 11, input.capabilities);
    output.capabilities.family = Some(crate::ArteFamily::Finisher);
    output.capabilities.requires_overlimit = true;
    output.element = Some(crate::Element::Fire);
    output.ai_range = [300., 400.];
    output.player_range = [0., 400.];
    setup.techniques.push(output);
    setup.martial_finishers.push(crate::MartialFinisher {
        trigger: crate::MartialTrigger::Replace(vec![input.catalogue]),
        output: finisher,
        learn_on_victory: None,
    });
    if dive {
        for row in &mut setup.techniques {
            row.capabilities.regal_family = Some(crate::RegalArteFamily::Aerial);
        }
    }
    let mut battle = prepared.finish()?;
    battle.actors[AI].overlimit = crate::OverLimit::active(100)?;
    Ok((battle, input.action, finisher))
}

scenarios! {
    queued_dive_keeps_the_approach_choice_when_over_limit_expires(
        @owned (mut b, command, finisher) = form_replacement(true)?
    ) {
        {} => [b.queue_technique_target(AI, command, OPPONENT)?];
        {
            b.decide()?;
            b.update_approach(AI, &mut vec![])?;
        } => [b.activity(AI) => Activity::Jumping];
        { b.end_overlimit(AI)?; } => [b.next_companion_action(60)?.action => finisher];
    }

    companion_scores_the_finisher_but_accepts_orders_for_the_original_command(
        @owned (mut b, input, finisher) = form_replacement(false)?
    ) {
        {
            b.actors[OPPONENT].resistance_known = true;
            let fire = crate::Element::Fire as usize + 1;
            b.actors[OPPONENT].equipment.affinities[fire] = crate::Affinity::Absorb;
        } => [b.first_offense() => None];
        { b.actors[OPPONENT].equipment.affinities[fire] = crate::Affinity::Normal; } =>
            [b.first_offense() => Some(input)];
        {
            let mut automatic = b.clone();
            automatic.decide()?;
        } => [automatic.approach_normal(AI).is_none(), automatic.approach_moving(2)];
        { b.set_technique_enabled(AI, input, false)?; } => [
            b.first_offense() => None, b.queue_technique_target(AI, input, OPPONENT)?,
        ];
        { b.decide()?; } => [b.approach_within_range(2)];
        {
            for _ in 0..10 {
                b.update_approach(AI, &mut vec![])?;
                if b.actor_sequence(AI).is_some() {
                    break;
                }
            }
            let (_, seq) = b.actor_sequence(AI).unwrap();
        } => [(seq.action, seq.target) => (finisher, OPPONENT)];
    }

    companion_does_not_spend_a_revival_on_a_live_opponent(
        b = revival(10, false, OpponentTarget)?.finish()?
    ) {
        {} => [b.first_offense().is_none()];
    }

    ranged_companion_with_a_melee_only_form_falls_back_to_normals(
        @owned mut setup = prepared_combo_arte(true)?
    ) {
        {
            setup.resources.companion_mut(2).defaults = [1, 6, 5];
            let mut b = setup.finish()?;
            let mut random = b.random;
            let opening = b.selector(&mut random).opening()?;
        } => [matches!(opening.action, OpeningAction::Formation)];
        {
            b.prepared.actor_setup[AI].battle_form = true;
            let request = b.selector(&mut random).opening_request()?;
        } => [b.prepared.actions[request.action].normal.is_some()];
    }
}

scenarios! {
    melee_openers_and_normal_hp_preference_follow_the_profile(
        @owned mut p = prepared_combo_arte(true)?;
        (hp, allow, expected) in [(42, true, false), (41, true, true), (41, false, false)]
    ) {
        {
            let melee = p.resources.actor_setup[AI].techniques[0].action;
            let tactics = &mut p.resources.companion_mut(2).tactics;
            tactics.normal_opening_min_hp_percent = Some(42);
            tactics.allow_melee_openers = true;
            p.actors[AI].equipment.max_hp = 100;
            let mut b = p.finish()?;
            b.set_strategy([1, 1, 1])?;
            b.actors[AI].hp = hp;
            let mut random = b.random;
            let mut s = b.selector(&mut random);
            s.policy.tactics.allow_melee_openers = allow;
        } => [s.opening_request()?.action == melee => expected];
    }
    opening_melee_rejection_happens_after_sampling_and_the_reserve_roll(
        @owned mut p = prepared_combo_arte(true)?
    ) {
        {
            let mut ranged = p.resources.actor_setup[AI].techniques[0];
            let definition = (*p.resources.actions[ranged.action]).clone();
            ranged.action = p.resources.actions.insert(definition);
            ranged.catalogue = TechniqueId(1);
            ranged.capabilities.uses_weapon_reach = false;
            p.resources.actor_setup[AI].techniques.push(ranged);
            p.actors[AI].equipment.max_tp = 100;
            p.actors[AI].tp = 20;
            let b = p.finish()?;
            let mut branches = std::collections::BTreeSet::new();
            for seed in 0..128 {
                let mut random = Random::new(seed);
                let mut expected = random;
                let sampled = expected.next_u16() % 2 == 1;
                let admitted = expected.next_u16() % 100 < 25;
                branches.insert((sampled, admitted));
                let chosen = b.moderate(&mut random)?.offensive_opening_choice(OPPONENT);
                observe!(format_args!("seed {seed}");
                    chosen.map(|r| r.action) => (sampled && admitted).then_some(ranged.action);
                    random.state() => expected.state(), "draw order";
                );
            }
        } => [branches.len() => 4];
    }
}

#[test]
fn martial_self_healing_checks_posture_element_and_the_weak_recovery_cap() -> Result<()> {
    let ice = crate::Element::Ice;
    let mut prepared = prepared_combo_arte(false)?;
    let setup = &mut prepared.resources.actor_setup[2];
    setup.techniques[0].capabilities = TechniqueCapabilities {
        target: TechniqueTarget::SelfTarget,
        ..Default::default()
    };
    let base = setup.techniques[0];
    let mut buff = base;
    buff.action = prepared.resources.actions.insert(crate::tests::action(10));
    buff.catalogue = TechniqueId(11);
    buff.element = Some(ice);
    setup.techniques.push(buff);
    prepared.actors[2].conditions =
        crate::tests::base_condition(crate::conditions::Condition::Weak);
    let mut battle = prepared
        .with_elemental_variants([(base.catalogue, ice, buff.catalogue, 1)])?
        .trained(AI, &[10], &[(10, 0), (11, 0)])?
        .finish()?;
    battle.set_strategy([1, 1, 1])?;
    let mut random = battle.random;
    for (hp, element, family, variant_heals, heal) in [
        (49, None, None, false, true),
        (50, None, None, false, false),
        (49, Some(ice), None, false, false),
        (49, Some(ice), None, true, true),
        (49, None, Some(crate::RegalArteFamily::Aerial), false, false),
    ] {
        battle.actors[2].hp = hp;
        battle.actors[2].equipment.base_element = element;
        let rows = &mut battle.prepared.actor_setup[2].techniques;
        rows[0].capabilities.healing = !variant_heals;
        rows[1].capabilities.healing = variant_heals;
        for row in rows {
            row.capabilities.regal_family = family;
        }
        let request = battle.selector(&mut random).opening_request()?;
        assert_eq!(request.target == AI, heal);
    }
    Ok(())
}

fn aerial_order() -> Result<(Battle, ActionKey)> {
    let mut prepared = prepared_combo_arte(true)?;
    prepared.resources.companion_mut(2).initial_policy = [1, 1, 6];
    let row = &mut prepared.resources.actor_setup[AI].techniques[0];
    row.capabilities.regal_family = Some(crate::RegalArteFamily::Aerial);
    row.player_range = [0., 50.];
    let action = row.action;
    prepared.actors[4].position = [0., 0., 300.];
    Ok((prepared.finish()?, action))
}

scenarios! {
    grounded_companion_uses_normals_unless_ordered_to_jump_for_an_aerial_arte(
        @owned (mut b, action) = aerial_order()?; during_normal in [false, true]
    ) {
        {
            let tp = b.actors[AI].tp;
            let target = if during_normal {
                b.idle()?;
                assert!(b.approach_normal(AI).is_some());
                assert_eq!(b.target(AI), Some(OPPONENT));
                let target = ActorId(4);
                assert!(b.queue_technique_target_from(AI, action, target, LEADER)?);
                target
            } else {
                let input = command_tests::assist_input(&b, AI, action)?;
                b.step(input.into())?;
                OPPONENT
            };
        } => [b.activity(AI) => Activity::Approaching];
        {
            let mut attacked = false;
            b.idle_until(180, |b, _| {
                let Some((_, seq)) = b.actor_sequence(AI) else { return false };
                if seq.normal.is_none() {
                    return true;
                }
                assert_eq!(seq.target, OPPONENT);
                assert_eq!(b.pending_technique_target(AI), Some(target));
                attacked = true;
                false
            })?;
            let (_, seq) = b.actor_sequence(AI).unwrap();
        } => [
            (seq.action, seq.target) => (action, target), b.approach_body_gap(AI, target) <= 50.,
            b.actors[AI].position[1] > 175., b.actors[AI].movement.vertical <= 0.,
            attacked => during_normal, b.pending_technique(AI) => None, b.actors[AI].tp => tp - 5,
        ];
    }

    grounded_normal_opening_preserves_rising_until_an_approach_reselects_it(
        b = prepared()?.finish()?;
        expected in [
            Neutral, Thrust, Low,
        ]
    ) {
        {
            let target = OPPONENT;
            let sample = |roll| {
                Random::new(
                    (0..100)
                        .find(|&seed| Random::new(seed).next_u16() % 4 == roll)
                        .unwrap(),
                )
            };
            let selected = b.selector(&mut sample(1)).normal_choice(target);
            let controls = b.controls_for(AI);
        } => [selected.action => controls.normals[NormalAttack::Rising as usize].action];
        {
            let parameters =
                crate::tests::scenario::approach(b.selection_range(AI, selected.action));
            b.request_approach(action_request(2, selected.action, 3), target, parameters)?;
            assert_eq!(b.approach_normal(AI), Some(NormalAttack::Rising));
            b.random = sample(expected as u16);
            b.advance_ai_approach(AI)?;
        } => [b.approach_normal(AI) => Some(expected)];
    }

    overlimit_summon_filter_applies_to_autonomous_choices_but_not_explicit_orders(
        @owned mut prepared = prepared_combo_arte(true)?
    ) {
        {
            prepared.actors[2].overlimit = crate::OverLimit::active(200)?;
            let companion = prepared.resources.companion_mut(2);
            companion.tactics.overlimit_summons_only = true;
            companion.initial_policy = [1, 1, 6];
            let mut b = prepared.finish()?;
            let mut random = b.random;

            let action = b.prepared.actor_setup[2].techniques[0].action;
        } => [
            b.selector(&mut random).techniques().next().is_none(),
            b.queue_technique_target(AI, action, OPPONENT)?,
            b.request_queued_technique(AI, &mut Vec::new())?,
            b.runtime[2].task().approach().is_some(),
        ];
        {
            b.prepared.actor_setup[2].techniques[0]
                .capabilities
                .summon = true;
        } => [b.selector(&mut random).techniques().next().is_some()];
    }
}

#[test]
fn rejected_automatic_combo_checks_wait_for_the_authored_retry() -> Result<()> {
    let mut p = prepared_combo_arte(true)?;
    configure_checkpoints(&mut p);
    p.actors[AI].equipment.stats.level = 30;
    p.actors[AI].equipment.max_tp = 100;
    p.actors[AI].tp = 20;
    p.resources.companion_mut(2).initial_policy = [1, 6, 1];
    let mut b = p.finish()?;
    let id = b.start_companion_normal()?;
    let mut sequence = b.take_sequence(AI, id).unwrap();
    b.update = sequence.started_at + 1;
    b.runtime[AI].combo.normal_links = 2;
    b.confirm_actor_contact(AI);
    b.random = (0..100)
        .map(Random::new)
        .find(|r| {
            let mut r = *r;
            r.next_u16() % 100 >= 25 && r.next_u16() % 100 >= 25
        })
        .unwrap();
    let mut expected = b.random;
    for age in 2..=7 {
        if matches!(age, 2 | 6) {
            expected.next_u16();
        }
        sequence.age = age;
        observe!(format_args!("age {age}");
            !b.chain_normal(id, &sequence, 0., &mut Vec::new())?;
            b.random => expected, "unexpected retry";
        );
    }
    Ok(())
}

scenarios! {
    auto_doll_uses_the_last_legal_normal_to_link_its_arte(
        @owned mut p = prepared_combo_arte(true)?;
        (super_blast, hit, use_arte) in [
            (false, 2, false), (false, 3, true), (true, 3, false), (true, 6, true)
        ]
    ) {
        {
            use crate::ArteFamily::{Basic, Advanced};
            let advanced = p.resources.actions.insert(crate::tests::action(6));
            let setup = &mut p.resources.actor_setup[AI];
            setup.battle_form = true;
            setup.arte_chain_limit = Some(3);
            setup.companion.as_mut().unwrap().initial_policy = [1, 1, 1];
            setup.techniques[0].capabilities.family = Some(Basic);
            let basic = setup.techniques[0];
            setup.techniques.push(technique(advanced, 11, TechniqueCapabilities {
                family: Some(Advanced), ..basic.capabilities
            }));
            let actor = &mut p.actors[AI];
            actor.equipment.normal_combo_limit = 6;
            actor.equipment.stats.level = 30;
            actor.tp = actor.equipment.max_tp;
            let mut b = p.finish()?;
            b.runtime[AI].target = OPPONENT;
            b.actors[AI].equipment.combo_traits.super_blast = super_blast;
            b.runtime[AI].combo.normal_links = hit - 1;
            let mut random = b.random;
            let next = b.selector(&mut random).combo(Some(Attack(Neutral)));
        } => [if use_arte { matches!(next, Some(Technique(_))) } else { matches!(next, Some(Normal(_))) }];
        {
            if !use_arte { continue; }
            // An arte retains the preceding normal count for the Basic to Advanced link.
            b.runtime[AI].combo.record(basic.action, Some(basic.capabilities));
            b.confirm_actor_contact(AI);
        } => [b.selector(&mut random).combo(None) => Some(Technique(advanced))];
    }

    neutral_combo_preference_precedes_the_automatic_finisher_fallback(
        b = prepared()?.finish()?;
        (preferred, fallback, expected) in [
            (NormalAttack::Finisher, None, NormalAttack::Finisher),
            (NormalAttack::Finisher, Some(Low), Low),
            (Thrust, Some(Low), Thrust),
        ]
    ) {
        {
            let mut random = b.random;
            let mut s = b.selector(&mut random);
            s.policy.tactics.neutral_followup = Some(preferred);
            s.policy.tactics.neutral_finisher_fallback = fallback;
        } => [s.combo(Some(Attack(Neutral))) => Some(Normal(expected))];
    }
    automatic_normal_requests_use_the_authored_fallback_after_sampling(@owned mut p = prepared()?) {
        {
            let control = p.resources.control_mut(2);
            control.normals[Neutral as usize].continuation = crate::NormalContinuation {
                directions: 1 << Thrust as u8, fallback: Some(Low), buffer_aerial_input: false,
            };
            let mut b = p.finish()?;
            let mut seen = std::collections::BTreeSet::new();
            for seed in 0..30 {
                b.random = Random::new(seed);
                assert!(b.advance_ai_combo(AI, Some(Attack(Neutral)))?, "seed {seed}");
                let Some(Normal(normal)) = b.runtime[AI].combo.buffered.take() else {
                    panic!("normal continuation missing for seed {seed}")
                };
                seen.insert(normal);
            }
        } => [seen => [Thrust, Low].into_iter().collect()];
    }
}

scenarios! {
    unchanged_approach_does_not_query_geometry_or_consume_randomness(
        setup = prepared()?; throws in [None, Some(crate::tests::companion_throws())]
    ) {
        {
            let mut policy = setup.resources.companion_mut(2).resolve([1, 5, 2])?;
            policy.tactics.throws = throws;
            let mut random = Random::new(7);
            let before = random.state();
            let next = selection::approach(
                &setup.actors[AI], &setup.actors[OPPONENT], policy, Neutral, &mut random,
                || panic!("unchanged approach queried geometry")
            );
        } => [next => None, random.state() => before];
    }
}
