use super::*;
use crate::tests::{cast_mut, recovery};
use crate::{Control, DecisionDefinition, RecoveryBenefit, Side, SpellBenefit};
use crate::{NormalAttack, PreparedBattle, TechniqueId};
use std::sync::Arc;

#[path = "movement_tests.rs"]
mod movement_tests;

#[path = "probability_tests.rs"]
mod probability_tests;

// Focused tests borrow the production view and own the random stream.
fn selector<'a, 'r>(
    battle: &'a Battle,
    owner: ActorId,
    random: &'r mut crate::Random,
    policy: Option<ResolvedPolicy>,
) -> selection::Selection<'a, 'r> {
    selection::Selection {
        battle,
        owner,
        policy: policy.unwrap_or_else(|| battle.companion_policy(owner).unwrap()),
        random,
    }
}

pub(crate) fn inert_decision(prepared: &mut PreparedBattle, actor: ActorId) -> DecisionDefinition {
    let definition = DecisionDefinition {
        idle_ticks: 0,
        idle_variation: 0,
    };
    prepared.resources.actor_setup[actor.index()].decision = Some(definition);
    definition
}

pub(crate) fn prepared() -> Result<PreparedBattle> {
    let mut actions = crate::ActionDefinitions::default();
    let normals = crate::tests::normal_controls(&mut actions, crate::tests::attack(30), [0., 120.]);
    let actors: Vec<_> = [
        Control::Manual,
        Control::SemiAuto,
        Control::Auto,
        Control::Enemy,
        Control::Enemy,
    ]
    .into_iter()
    .enumerate()
    .map(|(index, control)| {
        let mut actor = crate::tests::actor(if index < 3 { Side::Party } else { Side::Enemy });
        actor.control = control;
        actor.position = [
            [-300., 0., 100.],
            [-300., 0., -100.],
            [0.; 3],
            [200., 0., 0.],
            [900., 0., 0.],
        ][index];
        actor.body.collider = Some(crate::Collider::sphere(10.));
        actor.guard.recovery_rule.position_bonuses[6] = 13;
        actor.guard.auto_chance = 67;
        actor.guard.pressure = 9;
        actor.guard.recent_hurt_ticks = 11;
        actor
    })
    .collect();
    let setup: Vec<_> = (0..5)
        .map(|i| {
            if i >= 3 {
                return crate::ActorSetup::default();
            }
            crate::ActorSetup {
                control: Some(Arc::new(crate::ControlDefinition {
                    walk_speed: 3.,
                    run_speed: 6.,
                    turn_ticks: 8,
                    motions: None,
                    normals,
                })),
                companion: Some(CompanionDefinition {
                    tactics: Default::default(),
                    target_strategies: crate::TargetPolicy::PARTY,
                    positioning: crate::tests::companion_positioning(),
                    normal_selection: crate::tests::companion_normal_selection(),
                    initial_policy: [0; 3],
                    defaults: [1, 5, 2],
                    limits: std::array::from_fn(|index| {
                        let i = index + 1;
                        PolicyLimits {
                            tp_reserve_percent: i as u8 * 10,
                            healing_threshold_percent: 90 - i as u8 * 10,
                            buff_max_level_advantage: 8,
                            idle_tp_reserve_percent: i as u8 * 10,
                        }
                    }),
                }),
                decision: Some(DecisionDefinition {
                    idle_ticks: 0,
                    idle_variation: 0,
                }),
                ..crate::ActorSetup::default()
            }
        })
        .collect();
    let mut prepared =
        PreparedBattle::new((actors).into_iter().zip(setup).collect(), actions, 0x3456)?;
    prepared.resources.actions.insert(recovery_cast(
        crate::tests::heal(30),
        crate::RecoveryTargets::Target,
        0,
    ));
    Ok(prepared)
}

fn recovery_cast(
    benefit: impl Into<SpellBenefit>,
    targets: crate::RecoveryTargets,
    cost: u16,
) -> crate::ActionDefinition {
    let mut action = crate::tests::cast(30, cost);
    let release = Arc::make_mut(&mut cast_mut(&mut action).release);
    release.projectiles.clear();
    release.recovery = vec![recovery(0, targets, benefit)];
    action
}

fn support_spell(prepared: &mut PreparedBattle) -> &mut crate::PreparedSpell {
    let spell = prepared.resources.actor_setup[2].techniques[0].action;
    let action = Arc::make_mut(&mut prepared.resources.actions.entries[spell.0]);
    Arc::make_mut(&mut cast_mut(action).release)
}

fn set_area(prepared: &mut PreparedBattle, origin: crate::SpellOrigin, inclusive: bool) {
    let spell = support_spell(prepared);
    spell.origin = origin;
    spell.recovery[0].at = spell.transition_ticks + 1;
    spell.recovery[0].targets = crate::RecoveryTargets::Area {
        radius: 10.,
        inclusive,
    };
}

fn rows(battle: &Battle, choices: [u8; 3]) -> Vec<StrategyRefresh> {
    battle
        .actors
        .iter()
        .enumerate()
        .filter(|(_, actor)| actor.side == Side::Party)
        .map(|(index, _)| StrategyRefresh {
            actor: ActorId(index as u8),
            choices,
        })
        .collect()
}

fn technique(
    action: crate::ActionKey,
    catalogue: u16,
    capabilities: crate::TechniqueCapabilities,
) -> crate::PreparedTechnique {
    crate::PreparedTechnique {
        capabilities,
        player_range: [0., 800.],
        ai_range: [0., 800.],
        ..crate::tests::technique(action, catalogue)
    }
}

fn spell_capabilities(healing: bool) -> crate::TechniqueCapabilities {
    crate::TechniqueCapabilities {
        spell: true,
        offensive: !healing,
        healing,
        target: if healing {
            crate::TechniqueTarget::Ally
        } else {
            crate::TechniqueTarget::Enemy
        },
        ..Default::default()
    }
}

fn prepared_with_spell(capabilities: crate::TechniqueCapabilities) -> Result<PreparedBattle> {
    let mut prepared = prepared()?;
    prepared.resources.actor_setup[2].techniques =
        vec![technique(crate::ActionKey(7), 66, capabilities)];
    Ok(prepared)
}

#[test]
fn automatic_offensive_cast_replaced_by_an_ally_spell_targets_the_caster() -> Result<()> {
    let owner = ActorId(2);
    let mut prepared = prepared_with_spell(crate::TechniqueCapabilities {
        family: Some(crate::ArteFamily::Finisher),
        ..spell_capabilities(true)
    })?;
    let input = prepared.resources.actions.insert(crate::tests::cast(1, 0));
    let setup = &mut prepared.resources.actor_setup[owner.index()];
    setup.companion.as_mut().unwrap().initial_policy = [1, 1, 6];
    setup
        .techniques
        .push(technique(input, 65, spell_capabilities(false)));
    setup.cast_replacements.push(crate::CastReplacement {
        input,
        output: setup.techniques[0].action,
        required_uses: vec![(TechniqueId(65), 50)],
        trigger: crate::CastReplacementTrigger::Chance { one_in: 1 },
    });
    let initial = prepared
        .with_technique_learning_members(vec![crate::tests::counted_techniques(
            owner,
            &[65],
            &[(65, 50), (66, 0)],
        )])?
        .finish()?;
    let previous = ActorId(0);
    let enemy = ActorId(3);
    for queued in [false, true] {
        let mut battle = initial.clone();
        battle.runtime[owner.index()].support_target = previous;
        if queued {
            assert!(battle.queue_technique_target(owner, input, enemy)?);
        }
        battle.advance_companion_ai(owner, &mut Vec::new())?;
        assert_eq!(battle.target(owner), Some(enemy));
        let support = battle.runtime[owner.index()].support_target;
        assert_eq!(battle.actor(support)?.side, Side::Party);
        crate::tests::step_idle(&mut battle, 45)?;
        assert_eq!(battle.technique_uses(owner, TechniqueId(66)), Some(1));
        assert_eq!(battle.actor(owner)?.hp, 80);
        assert_eq!(battle.actor(previous)?.hp, 50);
    }
    Ok(())
}

#[test]
fn revival_prefers_the_player_then_the_leader_and_preserves_area_coverage() -> Result<()> {
    for (second_control, area, expected) in [
        (Control::Manual, false, ActorId(1)),
        (Control::Auto, false, ActorId(0)),
        (Control::Manual, true, ActorId(0)),
    ] {
        let mut prepared = prepared_with_spell(crate::TechniqueCapabilities {
            spell: true,
            revives: true,
            target: crate::TechniqueTarget::Ally,
            ..Default::default()
        })?;
        prepared.resources.actions.entries[7] = Arc::new(recovery_cast(
            RecoveryBenefit::Resurrect { percent: 30 },
            crate::RecoveryTargets::Target,
            48,
        ));
        for index in [0, 1] {
            prepared.actors[index].equipment.max_hp = 2000;
            prepared.actors[index].hp = 0;
            prepared.actors[index].availability = crate::ActorAvailability::Dead;
        }
        if area {
            // Only the leader is in range. Retreating to 500 would leave both outside.
            set_area(&mut prepared, crate::SpellOrigin::SceneCasterRoot, true);
            prepared.resources.actor_setup[2].techniques[0].ai_range = [500., 8000.];
            prepared.actors[0].position = [10., 0., 0.];
        }
        prepared.actors[0].control = Control::Auto;
        prepared.actors[1].control = second_control;
        prepared.actors[2].equipment.max_tp = 100;
        prepared.actors[2].tp = 100;
        prepared.resources.actor_setup[2]
            .companion
            .as_mut()
            .unwrap()
            .initial_policy = [1, 8, 2];
        let mut battle = prepared.finish()?;
        battle.advance_companion_ai(ActorId(2), &mut Vec::new())?;
        assert_eq!(battle.runtime[2].support_target, expected);
        for _ in 0..120 {
            battle.step(crate::BattleInput::default())?;
            if battle.actors[expected.index()].available() {
                break;
            }
        }
        assert_eq!(battle.actors[expected.index()].hp, 600);
        assert_eq!(battle.actors[2].tp, 52);
    }
    Ok(())
}

#[test]
fn revival_prefers_a_reachable_leader_without_extra_draws() -> Result<()> {
    use crate::RecoveryBenefit::{Restore, Resurrect};
    use resonance_content::arte::AiTargetScope::{Group, Single};

    let resurrect = Resurrect { percent: 30 };
    let heal = crate::tests::heal(30);
    for (benefit, scope, positions, expected) in [
        (Some(resurrect), Single, [10., 5.], Some(ActorId(0))),
        (Some(resurrect), Single, [11., 5.], Some(ActorId(1))),
        (Some(resurrect), Single, [11., 12.], None),
        (Some(heal), Single, [10., 5.], None),
        (None, Single, [10., 5.], None),
        (
            Some(Restore { percent: 30 }),
            Single,
            [10., 5.],
            Some(ActorId(0)),
        ),
        (Some(resurrect), Group, [10., 5.], Some(ActorId(0))),
    ] {
        let mut prepared = prepared_with_spell(crate::TechniqueCapabilities {
            revives: !matches!(benefit, Some(Restore { .. })),
            ai_target_scope: scope,
            ..spell_capabilities(true)
        })?;
        if let Some(benefit) = benefit {
            set_area(&mut prepared, crate::SpellOrigin::SceneCasterRoot, true);
            support_spell(&mut prepared).recovery[0].benefits = vec![benefit.into()];
        } else {
            prepared.resources.actor_setup[2].techniques.clear();
        }
        for (actor, x) in prepared.actors.iter_mut().zip(positions) {
            actor.hp = 0;
            actor.availability = crate::ActorAvailability::Dead;
            actor.position = [x, 0., 0.];
        }
        let battle = prepared.finish()?;
        if let Some(benefit) = benefit {
            let caster = ActorId(2);
            let action = battle.prepared.actor_setup[caster.index()].techniques[0].action;
            for (id, x) in positions.into_iter().enumerate() {
                assert_eq!(
                    battle.technique_target_eligible(caster, action, ActorId(id as u8)),
                    x <= 10. && benefit != heal,
                    "manual revival with {benefit:?} at {x}",
                );
            }
        }
        let mut random = battle.random;
        let request = selector(&battle, ActorId(2), &mut random, None).revival();
        assert_eq!(
            request.map(|request| request.target),
            expected,
            "{benefit:?} {scope:?}"
        );
        let mut draws = battle.random;
        draws.next_u16();
        if expected.is_some() {
            draws.next_u16();
        }
        assert_eq!(random.state(), draws.state());
    }
    Ok(())
}

fn support_opening(prepared: PreparedBattle) -> Result<Option<ActorId>> {
    let mut battle = prepared.finish()?;
    battle.refresh_strategy(&rows(&battle, [1, 8, 2]))?;
    let mut random = battle.random;
    let opening = selector(&battle, ActorId(2), &mut random, None).opening()?;
    let OpeningAction::Action { request, .. } = opening.action else {
        panic!("expected support or a normal attack");
    };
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

#[test]
fn companion_heals_the_weakest_reachable_ally_with_one_draw() -> Result<()> {
    use crate::RecoveryTargets::{
        Caster, LivingAllies, OpponentTarget, OtherAllies, SceneTarget, Target,
    };
    use crate::TechniqueTarget::{Ally, Enemy, SelfTarget};
    use resonance_content::arte::AiTargetScope::{Group, Single};

    let ally = ActorId(0);
    let owner = ActorId(2);
    for (target, targets, ally_hp, owner_hp, expected) in [
        (Ally, Caster, 1, 100, None),
        (Ally, Caster, 50, 1, Some(owner)),
        (SelfTarget, Target, 1, 100, None),
        (SelfTarget, SceneTarget, 50, 1, Some(owner)),
        (SelfTarget, LivingAllies, 1, 100, Some(owner)),
        (Ally, LivingAllies, 1, 100, Some(ally)),
        (SelfTarget, OtherAllies, 1, 100, Some(owner)),
        (Ally, OtherAllies, 50, 1, None),
        (Ally, OpponentTarget, 1, 100, None),
        (Enemy, Target, 1, 100, None),
        (SelfTarget, Caster, 1, 2, Some(owner)),
        (Ally, Target, 1, 2, Some(ally)),
        (Ally, Target, 1, 1, Some(owner)),
    ] {
        let group = targets == LivingAllies;
        let mut prepared = prepared_with_spell(crate::TechniqueCapabilities {
            target,
            ai_target_scope: if group { Group } else { Single },
            ..spell_capabilities(true)
        })?;
        support_spell(&mut prepared).recovery[0].targets = targets;
        prepared.actors[0].hp = ally_hp;
        prepared.actors[2].hp = owner_hp;
        if group {
            prepared.actors[1].hp = 2;
        }
        assert_eq!(
            support_opening(prepared)?,
            expected,
            "{target:?} {targets:?} ally={ally_hp} owner={owner_hp}"
        );
    }
    Ok(())
}

#[test]
fn companion_uses_elemental_heal_scope_and_coverage_for_the_base_command() -> Result<()> {
    let element = crate::Element::Ice;
    for (caster_hp, expected) in [(100, None), (1, Some(ActorId(0)))] {
        let mut prepared = prepared_with_spell(spell_capabilities(true))?;
        prepared.actors[0].hp = 2;
        prepared.actors[1].hp = 100;
        prepared.actors[2].hp = caster_hp;
        prepared.actors[2].equipment.base_element = Some(element);
        // Only the base spell is affordable. Its group variant excludes the caster.
        let action = prepared.resources.actions.insert(recovery_cast(
            crate::tests::heal(40),
            crate::RecoveryTargets::OtherAllies,
            50,
        ));
        let mut variant = technique(action, 67, spell_capabilities(true));
        variant.capabilities.ai_target_scope = resonance_content::arte::AiTargetScope::Group;
        variant.element = Some(element);
        let setup = &mut prepared.resources.actor_setup[2];
        setup.battle_form = true;
        setup.techniques.push(variant);
        let prepared =
            prepared.with_elemental_variants([(TechniqueId(66), element, variant.catalogue, 1)])?;
        assert_eq!(support_opening(prepared)?, expected);
    }
    Ok(())
}

#[test]
fn autonomous_heal_reconsiders_a_changed_spell_but_player_orders_still_cast() -> Result<()> {
    let owner = ActorId(2);
    let ally = ActorId(0);
    let ice = crate::Element::Ice;
    for (benefit, targets, healing) in [
        (
            RecoveryBenefit::Haste {
                percent: 20,
                updates: 1800,
            },
            crate::RecoveryTargets::Target,
            false,
        ),
        (crate::tests::heal(40), crate::RecoveryTargets::Caster, true),
    ] {
        let mut prepared = prepared_with_spell(spell_capabilities(true))?;
        prepared.actors[0].hp = 1;
        let action = prepared
            .resources
            .actions
            .insert(recovery_cast(benefit, targets, 0));
        let mut variant = technique(
            action,
            67,
            crate::TechniqueCapabilities {
                healing,
                ..spell_capabilities(true)
            },
        );
        variant.element = Some(ice);
        let setup = &mut prepared.resources.actor_setup[2];
        setup.companion.as_mut().unwrap().initial_policy = [1, 8, 2];
        let base = setup.techniques[0];
        setup.techniques.push(variant);
        let mut battle = prepared
            .with_elemental_variants([(base.catalogue, ice, variant.catalogue, 1)])?
            .finish()?;
        // Haste is disabled. The caster-only heal is enabled but misses the ally.
        battle.set_technique_enabled(owner, action, healing)?;
        let mut explicit = battle.clone();
        battle.advance_companion_ai(owner, &mut Vec::new())?;
        assert_eq!(battle.runtime[2].support_target, ally);
        assert!(battle.runtime[2].task().approach().is_some());
        battle.actors[2].equipment.base_element = Some(ice);
        battle.update_approach(owner, &mut Vec::new())?;
        assert!(battle.runtime[2].task().approach().is_none());
        assert!(battle.runtime[2].task().action().is_none());

        explicit.actors[2].equipment.base_element = Some(ice);
        assert!(explicit.queue_technique_target(owner, base.action, ally)?);
        explicit.advance_companion_ai(owner, &mut Vec::new())?;
        assert_eq!(
            explicit.runtime[2].task().action().unwrap().1.action,
            action
        );
    }
    Ok(())
}

#[test]
fn companion_skips_restore_at_a_weak_allys_hp_cap() -> Result<()> {
    for hp in [49, 50] {
        let mut prepared = prepared_with_spell(spell_capabilities(true))?;
        for limits in &mut prepared.resources.actor_setup[2]
            .companion
            .as_mut()
            .unwrap()
            .limits
        {
            limits.healing_threshold_percent = 65;
        }
        prepared.actors[1].hp = 100;
        prepared.actors[2].hp = 100;
        prepared.actors[0].hp = hp;
        prepared.actors[0].conditions =
            crate::conditions::Conditions::new(crate::conditions::Layers {
                base: crate::conditions::Condition::Weak.into(),
                ..Default::default()
            });
        support_spell(&mut prepared).recovery[0].benefits =
            vec![RecoveryBenefit::Restore { percent: 30 }.into()];
        assert_eq!(support_opening(prepared)?, (hp < 50).then_some(ActorId(0)));
    }
    Ok(())
}

#[test]
fn companion_checks_the_area_of_a_self_targeted_heal() -> Result<()> {
    use crate::SpellOrigin::{SceneCasterRoot, SceneFixed};
    let fixed = SceneFixed { position: [0.; 3] };
    for (origin, inclusive, x, expected) in [
        (SceneCasterRoot, true, 110., true),
        (SceneCasterRoot, false, 110., false),
        (fixed, false, 9., true),
        (fixed, true, 100., false),
    ] {
        let mut prepared = prepared_with_spell(crate::TechniqueCapabilities {
            target: crate::TechniqueTarget::SelfTarget,
            ..spell_capabilities(true)
        })?;
        set_area(&mut prepared, origin, inclusive);
        prepared.actors[2].hp = 100;
        prepared.actors[2].position = [100., 0., 0.];
        prepared.actors[0].hp = 1;
        prepared.actors[0].position = [x, 0., 0.];
        assert_eq!(
            support_opening(prepared)?.is_some(),
            expected,
            "{origin:?} at {x}"
        );
    }
    Ok(())
}

#[test]
fn companion_uses_cleanse_for_either_ailment_category_but_not_for_buffs() -> Result<()> {
    use crate::conditions::{Condition::*, Conditions, Layers};
    use resonance_content::arte::AiTargetScope::{Group, Single};

    for (condition, scope, count, should_cast) in [
        (PoisonMild, Single, 1, true),
        (Weak, Single, 1, true),
        (Flare, Single, 1, false),
        (PoisonMild, Group, 1, false),
        (PoisonMild, Group, 2, true),
    ] {
        let mut prepared = prepared_with_spell(crate::TechniqueCapabilities {
            spell: true,
            ai_target_scope: scope,
            target: crate::TechniqueTarget::Ally,
            ..Default::default()
        })?;
        let pulse = &mut support_spell(&mut prepared).recovery[0];
        pulse.benefits = vec![RecoveryBenefit::Cleanse.into()];
        if scope == Group {
            pulse.targets = crate::RecoveryTargets::LivingAllies;
        }
        for actor in &mut prepared.actors[..count] {
            actor.conditions = Conditions::new(Layers {
                base: condition.into(),
                ..Default::default()
            });
        }
        let selected = support_opening(prepared)?;
        assert_eq!(
            selected.is_some(),
            should_cast,
            "{condition:?} {scope:?} {count}"
        );
        if let Some(target) = selected {
            assert!(target.index() < count);
        }
    }
    Ok(())
}

#[test]
fn companions_seek_beneficial_heals_and_buffs_for_living_allies() -> Result<()> {
    use crate::RecoveryBenefit::{Hp, Restore, Resurrect, Revive, ReviveByDistance, Stat};
    use crate::conditions::Condition::{AttackUp, LongChant};

    let stat = |condition| Stat {
        condition,
        percent: 10,
        duration: Some(600),
    };
    let boost = stat(AttackUp);
    let resurrect = Resurrect { percent: 30 };
    let heal = crate::tests::heal(20);
    let distance_heal = ReviveByDistance(resonance_content::battle_scene::DistanceRecovery {
        percent: 50,
        distance_step: 36,
        threshold: 25,
        far_percent: 30,
    });
    for (revives, benefits, should_cast) in [
        (true, vec![resurrect, boost], false),
        (false, vec![resurrect, boost], false),
        (false, vec![resurrect, heal], false),
        (true, vec![boost], false),
        (true, vec![heal], false),
        (true, vec![distance_heal], false),
        (false, vec![boost], true),
        (false, vec![stat(LongChant)], false),
        (false, vec![heal], true),
        (false, vec![Restore { percent: 30 }], true),
        (false, vec![distance_heal], true),
        (false, vec![Revive { fallen_hp: 75 }], true),
    ] {
        let mut prepared = prepared_with_spell(crate::TechniqueCapabilities {
            revives,
            healing: benefits
                .iter()
                .any(|benefit| matches!(benefit, Hp { .. } | Restore { .. } | ReviveByDistance(_))),
            ..spell_capabilities(true)
        })?;
        support_spell(&mut prepared).recovery[0].benefits =
            benefits.iter().copied().map(Into::into).collect();
        prepared.actors[0].hp = 1;
        assert_eq!(
            support_opening(prepared)?.is_some(),
            should_cast,
            "revives={revives} {benefits:?}"
        );
    }
    Ok(())
}

#[test]
fn strategy_changes_only_policy_and_applies_atomically() -> Result<()> {
    let mut prepared = prepared()?;
    prepared.resources.actor_setup[2].decision = None;
    let mut battle = prepared.finish()?;
    battle.actors[2].hp = 42;
    battle.actors[2].movement.forward = 3.;
    battle.runtime[2].idle_timer = 17;
    let mut refresh = rows(&battle, [2, 1, 6]);
    refresh[2].choices = [255, 0, 0];
    assert!(battle.refresh_strategy(&refresh).is_err());
    assert_eq!(battle.companion_choices(ActorId(0)).unwrap(), [0; 3]);
    battle.refresh_strategy(&rows(&battle, [2, 1, 6]))?;
    assert_eq!(
        battle.companion_policy(ActorId(2)).unwrap().position,
        PositionStrategy::SkillsAndMagic
    );
    assert_eq!(battle.actors[2].guard.recovery_bonus, 13);
    assert_eq!(
        (battle.actors[2].hp, battle.runtime[2].idle_timer),
        (42, 17)
    );
    assert_eq!(battle.actors[2].movement.forward, 3.);
    assert!(battle.refresh_strategy(&refresh[..2]).is_err());
    Ok(())
}

#[test]
fn normal_fallback_repeats_scatter_and_keeps_modded_target_handlers() -> Result<()> {
    let mut prepared = prepared()?;
    prepared.resources.actor_setup[2]
        .companion
        .as_mut()
        .unwrap()
        .defaults = [4, 5, 2];
    let mut battle = prepared.finish()?;
    battle.set_decision_target(ActorId(0), ActorId(3))?;
    battle.set_decision_target(ActorId(1), ActorId(4))?;
    let mut expected = battle.random;
    // Both opponents are claimed. Two 16-draw target visits plus the normal
    // direction draw agree with the original selector's exhausted path.
    for _ in 0..33 {
        expected.next_u16();
    }
    battle.advance_companion_ai(ActorId(2), &mut Vec::new())?;
    assert_eq!(battle.random.state(), expected.state());
    assert_eq!(battle.target(ActorId(2)), Some(ActorId(3)));

    let mut prepared = self::prepared()?;
    let definition = prepared.resources.actor_setup[2]
        .companion
        .as_mut()
        .unwrap();
    definition.defaults = [1, 5, 2];
    definition.target_strategies[0] = crate::TargetPolicy::Farthest;
    let mut battle = prepared.finish()?;
    assert_eq!(
        battle.prepared.actor_setup[2]
            .companion
            .as_ref()
            .unwrap()
            .resolve([0; 3])?
            .target,
        crate::TargetPolicy::Farthest
    );
    battle.refresh_strategy(&rows(&battle, [1, 5, 2]))?;
    battle.advance_companion_ai(ActorId(2), &mut Vec::new())?;
    assert_eq!(battle.target(ActorId(2)), Some(ActorId(4)));
    Ok(())
}

#[path = "command_tests.rs"]
mod command_tests;

#[test]
fn repertoire_tracks_acquisition_forgetting_and_live_enable_masks() -> Result<()> {
    let mut prepared = prepared_with_spell(spell_capabilities(false))?;
    let owner = ActorId(2);
    prepared.resources.actor_setup[2].techniques[0].catalogue = TechniqueId(1);
    let mut battle = prepared
        .with_technique_learning_members(vec![crate::tests::counted_techniques(
            owner,
            &[],
            &[(1, 0)],
        )])?
        .finish()?;
    let mut random = battle.random;
    assert!(
        selector(&battle, owner, &mut random, None)
            .techniques()
            .next()
            .is_none()
    );
    battle.record_technique_acquisition(owner, TechniqueId(1))?;
    assert_eq!(
        selector(&battle, owner, &mut random, None)
            .techniques()
            .count(),
        1
    );
    assert!(
        selector(&battle, owner, &mut random, None)
            .techniques()
            .next()
            .is_some()
    );
    battle.set_technique_enabled(owner, crate::ActionKey(7), false)?;
    assert!(
        battle
            .learned_technique(owner, crate::ActionKey(7))
            .is_some()
    );
    assert!(
        selector(&battle, owner, &mut random, None)
            .techniques()
            .next()
            .is_none()
    );
    battle.forget_technique(owner, crate::ActionKey(7))?;
    assert!(
        selector(&battle, owner, &mut random, None)
            .techniques()
            .next()
            .is_none()
    );
    battle.record_technique_acquisition(owner, TechniqueId(1))?;
    assert!(
        selector(&battle, owner, &mut random, None)
            .techniques()
            .next()
            .is_some()
    );
    Ok(())
}

#[test]
fn idle_charge_accumulates_once_per_visit_including_action_admission() -> Result<()> {
    let mut battle = prepared()?.finish().unwrap();
    let owner = ActorId(2);
    battle.actors[2].equipment.control_ex.charge = true;
    let slot = battle.actors[2].control_slot.index();
    battle.cast_inputs[slot].attack_held = true;
    battle.runtime[2].idle_timer = 2;
    for expected in 1..=3 {
        battle.advance_ai(owner, &mut Vec::new())?;
        assert_eq!(battle.actors[2].control_ex_state.charge_hold, expected);
    }
    assert_eq!(battle.activity(ActorId(2)), crate::Activity::Approaching);
    battle.advance_ai(owner, &mut Vec::new())?;
    assert_eq!(battle.actors[2].control_ex_state.charge_hold, 3);
    Ok(())
}

#[test]
fn save_frontlines_selects_support_buffs_by_level_and_known_weakness() -> Result<()> {
    use crate::Element::{Fire, Water};
    use crate::RecoveryBenefit::{Haste, PhysicalBoost};
    use crate::SpellBenefit::{Enchant, Recovery};
    use resonance_content::arte::AiTargetScope::{Group, Single};

    let haste = Recovery(Haste {
        percent: 20,
        updates: 1800,
    });
    let water = Enchant {
        element: Water,
        duration: resonance_content::battle_conditions::Duration {
            ticks: 1200,
            prolonged: 1800,
        },
    };
    let boost = Recovery(PhysicalBoost {
        percent: 10,
        duration: 1800,
    });
    for (benefit, party_level, known_water, hasted, should_cast) in [
        (water, 20, false, false, false),
        (water, 20, true, false, true),
        (boost, 20, false, false, true),
        (boost, 21, false, false, false),
        (haste, 20, false, false, true),
        (haste, 20, false, true, false),
    ] {
        let (scope, targets, cost) = match benefit {
            Recovery(PhysicalBoost { .. }) => (Group, crate::RecoveryTargets::LivingAllies, 35),
            _ => (Single, crate::RecoveryTargets::Target, 14),
        };
        let mut prepared = prepared_with_spell(crate::TechniqueCapabilities {
            spell: true,
            target: crate::TechniqueTarget::Ally,
            ai_target_scope: scope,
            ..Default::default()
        })?;
        let owner = ActorId(2);
        let setup = &mut prepared.resources.actor_setup[owner.index()];
        let policy = setup.companion.as_mut().unwrap();
        policy.initial_policy = [1, 4, 1]; // Nearest, Save, Frontlines.
        policy.limits[3].tp_reserve_percent = 75;
        policy.limits[3].buff_max_level_advantage = 0;
        let spell = setup.techniques[0].action;
        prepared.resources.actions.entries[spell.0] =
            Arc::new(recovery_cast(benefit, targets, cost));
        for actor in &mut prepared.actors {
            actor.equipment.stats.level = if actor.side == Side::Party {
                if hasted {
                    actor.haste = crate::ActionRate::new(20, 1800);
                }
                party_level
            } else {
                20
            };
        }
        prepared.actors[owner.index()].equipment.max_tp = 100;
        prepared.actors[owner.index()].tp = 74;
        // Only the farther enemy is weak to water.
        prepared.actors[3].weakness_known = matches!(benefit, Enchant { .. });
        prepared.actors[3].equipment.affinities[Fire as usize + 1] = crate::Affinity::Weak;
        prepared.actors[4].weakness_known = known_water;
        prepared.actors[4].equipment.affinities[Water as usize + 1] = crate::Affinity::Weak;
        let mut battle = prepared.finish()?;
        for _ in 0..120 {
            battle.step(crate::BattleInput::default())?;
            if battle.runtime[owner.index()].task().action().is_some() {
                break;
            }
        }
        let (_, action) = battle.runtime[owner.index()]
            .task()
            .action()
            .context("companion never started its opening action")?;
        assert_eq!(battle.target(owner), Some(ActorId(3)));
        if should_cast {
            assert_eq!(action.action, spell, "{benefit:?}");
            assert_eq!(battle.actors[action.target.index()].side, Side::Party);
        } else {
            assert!(action.normal.is_some(), "{benefit:?}");
            assert_eq!(action.target, ActorId(3));
        }
    }
    Ok(())
}

#[test]
fn hold_position_keeps_current_spot_and_suppresses_autonomous_healing() -> Result<()> {
    let mut prepared = prepared_with_spell(spell_capabilities(true))?;
    prepared.resources.actor_setup[2]
        .companion
        .as_mut()
        .unwrap()
        .defaults = [1, 7, 3];
    prepared.actors[0].hp = 1;
    let mut battle = prepared.finish()?;
    let owner = ActorId(2);
    battle.set_control_mode(owner, Control::Manual)?;
    let mut input = crate::ControlInput::neutral(owner);
    input.stick = [100, 0];
    // Run beyond the formation arrival distance before handing control back.
    for _ in 0..4 {
        battle.step(input.into())?;
    }
    assert_eq!(battle.actors[2].movement.locomotion, crate::Locomotion::Run);
    let position = battle.actors[2].position;
    battle.set_control_mode(owner, Control::Auto)?;
    let random = battle.random.state();
    battle.step(crate::BattleInput::default())?;
    assert_eq!(battle.activity(owner), crate::Activity::Idle);
    assert_eq!(battle.actors[2].position, position);
    assert_eq!(battle.actors[2].movement.forward, 0.);
    assert_eq!(
        battle.actors[2].movement.locomotion,
        crate::Locomotion::Idle
    );
    assert_eq!(battle.runtime[2].control.as_ref().unwrap().run_ticks, 0);
    assert_eq!(battle.random.state(), random);
    assert!(battle.sequences().next().is_none());
    // A player command remains available even with the autonomous technique disabled.
    battle.set_technique_enabled(owner, crate::ActionKey(7), false)?;
    assert!(battle.queue_technique_target(owner, crate::ActionKey(7), ActorId(0))?);
    battle.runtime[2].idle_timer = 0;
    battle.advance_ai(owner, &mut Vec::new())?;
    assert_eq!(battle.runtime[2].support_target, ActorId(0));
    assert!(matches!(
        battle.activity(owner),
        crate::Activity::Casting { .. }
    ));
    Ok(())
}

#[test]
fn hold_position_stops_an_uncommitted_approach_and_preserves_a_queued_order() -> Result<()> {
    for explicit in [false, true] {
        let mut prepared = prepared_with_spell(spell_capabilities(false))?;
        prepared.resources.actor_setup[2].techniques[0].player_range = [0., 50.];
        let mut battle = prepared.finish()?;
        let owner = ActorId(2);
        if explicit {
            assert!(battle.queue_technique_target(owner, crate::ActionKey(7), ActorId(3))?);
        }
        battle.advance_ai(owner, &mut Vec::new())?;
        assert!(battle.runtime[2].task().approach().is_some());
        battle.refresh_strategy(&rows(&battle, [1, 5, 3]))?;
        battle.update_approach(owner, &mut Vec::new())?;
        assert_eq!(battle.runtime[2].task().approach().is_some(), explicit);
        assert_eq!(
            battle.pending_technique(owner),
            explicit.then_some(crate::ActionKey(7))
        );
    }
    Ok(())
}

#[test]
fn imported_positioning_controls_idle_boundaries_and_timeout() -> Result<()> {
    let mut prepared = prepared()?;
    let policy = prepared.resources.actor_setup[2]
        .companion
        .as_mut()
        .unwrap();
    policy.defaults = [1, 5, 3];
    policy.positioning.formation_radius = 600.;
    policy.positioning.idle_arrival_distance = 10.;
    policy.positioning.approach_timeout_ticks = 2;
    let mut battle = prepared.finish()?;
    let owner = ActorId(2);
    // Request a formation point outside the editable limit, with no obstacle there.
    battle.actors[0].movement.steering.home[0] += 1000.;
    assert_eq!(battle.formation_home(owner)?[0], 600.);
    battle.actors[2].position = [591., 0., 0.];
    assert!(!battle.return_position(owner)?);
    battle.actors[2].position[0] = 589.;
    assert!(battle.return_position(owner)?);

    battle.actors[2].position = [0.; 3];
    battle.refresh_strategy(&rows(&battle, [1, 5, 2]))?;
    battle.advance_companion_ai(owner, &mut Vec::new())?;
    for _ in 0..2 {
        assert!(battle.update_approach(owner, &mut Vec::new())?);
    }
    assert!(!battle.update_approach(owner, &mut Vec::new())?);
    assert!(battle.runtime[2].task().approach().is_none());
    Ok(())
}

fn prepared_combo_arte(weapon_reach: bool) -> Result<PreparedBattle> {
    let mut prepared = prepared()?;
    let action = prepared.resources.actions.insert(crate::ActionDefinition {
        normal: None,
        tp_cost: 5,
        execution: crate::ActionExecution::Attack(crate::tests::attack(10)),
    });
    prepared.resources.actor_setup[2].techniques = vec![technique(
        action,
        10,
        crate::TechniqueCapabilities {
            offensive: true,
            uses_weapon_reach: weapon_reach,
            ..Default::default()
        },
    )];
    Ok(prepared)
}

fn form_replacement() -> Result<PreparedBattle> {
    let owner = ActorId(2);
    let mut prepared = prepared_combo_arte(false)?;
    let finisher = prepared.resources.actions.insert(crate::tests::action(6));
    let setup = &mut prepared.resources.actor_setup[owner.index()];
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
    Ok(prepared)
}

#[test]
fn queued_dive_keeps_the_approach_choice_when_over_limit_expires() -> Result<()> {
    let owner = ActorId(2);
    let mut prepared = form_replacement()?;
    let rows = &mut prepared.resources.actor_setup[owner.index()].techniques;
    for row in rows.iter_mut() {
        row.capabilities.regal_family = Some(crate::RegalArteFamily::Aerial);
    }
    let (command, finisher) = (rows[0].action, rows[1].action);
    let mut battle = prepared.finish()?;
    battle.actors[owner.index()].overlimit = crate::OverLimit::active(100)?;
    assert!(battle.queue_technique_target(owner, command, ActorId(3))?);
    battle.advance_companion_ai(owner, &mut vec![])?;
    battle.update_approach(owner, &mut vec![])?;
    assert_eq!(battle.activity(owner), crate::Activity::Jumping);
    battle.end_overlimit(owner)?;
    for _ in 0..60 {
        battle.step(crate::BattleInput::default())?;
        if let Some((_, sequence)) = battle.runtime[owner.index()].task().action() {
            assert_eq!(sequence.action, finisher);
            return Ok(());
        }
    }
    anyhow::bail!("queued dive did not start")
}

#[test]
fn companion_scores_the_finisher_but_accepts_orders_for_the_original_command() -> Result<()> {
    let owner = ActorId(2);
    let target = ActorId(3);
    let prepared = form_replacement()?;
    let rows = &prepared.resources.actor_setup[owner.index()].techniques;
    let (input, finisher) = (rows[0], rows[1].action);
    let mut battle = prepared.finish()?;
    battle.actors[owner.index()].overlimit = crate::OverLimit::active(100)?;
    battle.actors[target.index()].resistance_known = true;
    let fire = crate::Element::Fire as usize + 1;
    let candidate = |battle: &Battle| {
        let mut random = battle.random;
        selector(battle, owner, &mut random, None)
            .offensive_candidates(target)
            .next()
            .map(|row| row.action)
    };
    battle.actors[target.index()].equipment.affinities[fire] = crate::Affinity::Absorb;
    assert_eq!(candidate(&battle), None);
    battle.actors[target.index()].equipment.affinities[fire] = crate::Affinity::Normal;
    assert_eq!(candidate(&battle), Some(input.action));
    let mut automatic = battle.clone();
    automatic.advance_companion_ai(owner, &mut vec![])?;
    assert!(automatic.approach_normal(owner).is_none());
    assert!(automatic.approach_moving(owner.index()));

    battle.set_technique_enabled(owner, input.action, false)?;
    assert_eq!(candidate(&battle), None);
    assert!(battle.queue_technique_target(owner, input.action, target)?);
    battle.advance_companion_ai(owner, &mut vec![])?;
    assert!(battle.approach_within_range(owner.index()));
    for _ in 0..10 {
        battle.update_approach(owner, &mut vec![])?;
        if battle.runtime[owner.index()].task().action().is_some() {
            break;
        }
    }
    let (_, sequence) = battle.runtime[owner.index()].task().action().unwrap();
    assert_eq!((sequence.action, sequence.target), (finisher, target));
    Ok(())
}

#[test]
fn melee_openers_and_normal_hp_preference_follow_the_profile() -> Result<()> {
    let owner = ActorId(2);
    let mut prepared = prepared_combo_arte(true)?;
    let setup = &mut prepared.resources.actor_setup[2];
    let melee = setup.techniques[0].action;
    let companion = setup.companion.as_mut().unwrap();
    companion.tactics.normal_opening_min_hp_percent = Some(42);
    companion.tactics.allow_melee_openers = true;
    prepared.actors[2].equipment.max_hp = 100;
    let mut battle = prepared.finish()?;
    battle.refresh_strategy(&rows(&battle, [1, 1, 1]))?;
    for (hp, allow_melee, expect_melee) in [(42, true, false), (41, true, true), (41, false, false)]
    {
        battle.actors[2].hp = hp;
        let mut policy = battle.companion_policy(owner).unwrap();
        policy.tactics.allow_melee_openers = allow_melee;
        let mut random = battle.random;
        let opening = selector(&battle, owner, &mut random, Some(policy)).opening()?;
        let OpeningAction::Action { request, .. } = opening.action else {
            panic!("expected a melee arte or normal attack");
        };
        assert_eq!(request.action == melee, expect_melee);
    }
    Ok(())
}

#[test]
fn opening_melee_rejection_happens_after_sampling_and_the_reserve_roll() -> Result<()> {
    let mut prepared = prepared_combo_arte(true)?;
    let mut ranged = prepared.resources.actor_setup[2].techniques[0];
    ranged.action = prepared
        .resources
        .actions
        .insert((*prepared.resources.actions.entries[ranged.action.0]).clone());
    ranged.catalogue = TechniqueId(1);
    ranged.capabilities.uses_weapon_reach = false;
    prepared.resources.actor_setup[2].techniques.push(ranged);
    prepared.actors[2].equipment.max_tp = 100;
    prepared.actors[2].tp = 20;
    let battle = prepared.finish()?;
    let mut random;
    let strategy = battle.prepared.actor_setup[2]
        .companion
        .as_ref()
        .unwrap()
        .resolve([1, 6, 2])?;
    let mut branches = std::collections::BTreeSet::new();
    for seed in 0..128 {
        random = crate::Random::new(seed);
        let mut expected = random;
        let ranged_sampled = expected.next_u16() % 2 == 1;
        let reserve_admitted = expected.next_u16() % 100 < 25;
        branches.insert((ranged_sampled, reserve_admitted));
        let choice = selector(&battle, ActorId(2), &mut random, Some(strategy))
            .offensive_opening_choice(ActorId(3));
        assert_eq!(
            choice.map(|choice| choice.action),
            (ranged_sampled && reserve_admitted).then_some(ranged.action),
            "seed {seed}"
        );
        assert_eq!(random.state(), expected.state(), "seed {seed}: draw order");
    }
    assert_eq!(branches.len(), 4);
    Ok(())
}

#[test]
fn martial_self_healing_checks_posture_element_and_the_weak_recovery_cap() -> Result<()> {
    let owner = ActorId(2);
    let ice = crate::Element::Ice;
    let mut prepared = prepared_combo_arte(false)?;
    let setup = &mut prepared.resources.actor_setup[2];
    setup.techniques[0].capabilities = crate::TechniqueCapabilities {
        target: crate::TechniqueTarget::SelfTarget,
        ..Default::default()
    };
    let base = setup.techniques[0];
    let mut buff = base;
    buff.action = prepared.resources.actions.insert(crate::tests::action(10));
    buff.catalogue = TechniqueId(11);
    buff.element = Some(ice);
    setup.techniques.push(buff);
    prepared.actors[2].conditions = crate::conditions::Conditions::new(crate::conditions::Layers {
        base: crate::conditions::Condition::Weak.into(),
        ..Default::default()
    });
    let mut battle = prepared
        .with_elemental_variants([(base.catalogue, ice, buff.catalogue, 1)])?
        .with_technique_learning_members(vec![crate::tests::counted_techniques(
            owner,
            &[10],
            &[(10, 0), (11, 0)],
        )])?
        .finish()?;
    battle.refresh_strategy(&rows(&battle, [1, 1, 1]))?;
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
        let opening = selector(&battle, owner, &mut random, None).opening()?;
        let OpeningAction::Action { request, .. } = opening.action else {
            panic!("expected healing or a normal attack");
        };
        assert_eq!(request.target == owner, heal);
    }
    Ok(())
}

#[test]
fn companion_does_not_spend_a_revival_on_a_live_opponent() -> Result<()> {
    let mut prepared = prepared_with_spell(crate::TechniqueCapabilities {
        revives: true,
        ..spell_capabilities(false)
    })?;
    prepared.resources.actions.entries[7] = Arc::new(recovery_cast(
        RecoveryBenefit::Resurrect { percent: 30 },
        crate::RecoveryTargets::OpponentTarget,
        10,
    ));
    let battle = prepared.finish()?;
    let mut random = battle.random;
    assert!(
        selector(&battle, ActorId(2), &mut random, None)
            .offensive_candidates(ActorId(3))
            .next()
            .is_none()
    );
    Ok(())
}

#[test]
fn ranged_companion_with_a_melee_only_form_falls_back_to_normals() -> Result<()> {
    let owner = ActorId(2);
    let mut prepared = prepared_combo_arte(true)?;
    let companion = prepared.resources.actor_setup[2]
        .companion
        .as_mut()
        .unwrap();
    companion.defaults = [1, 6, 5];
    let mut battle = prepared.finish()?;
    let mut random = battle.random;
    let opening = selector(&battle, owner, &mut random, None).opening()?;
    assert!(matches!(opening.action, OpeningAction::Formation));

    battle.prepared.actor_setup[2].battle_form = true;
    let opening = selector(&battle, owner, &mut random, None).opening()?;
    let OpeningAction::Action { request, .. } = opening.action else {
        panic!("a form with no ranged attack should approach");
    };
    assert!(battle.prepared.actions[request.action].normal.is_some());
    Ok(())
}

#[test]
fn grounded_companion_uses_normals_unless_ordered_to_jump_for_an_aerial_arte() -> Result<()> {
    let owner = ActorId(2);
    let mut prepared = prepared_combo_arte(true)?;
    let setup = &mut prepared.resources.actor_setup[owner.index()];
    let companion = setup.companion.as_mut().unwrap();
    companion.initial_policy = [1, 1, 6];
    setup.techniques[0].capabilities.regal_family = Some(crate::RegalArteFamily::Aerial);
    setup.techniques[0].player_range = [0., 50.];
    let action = setup.techniques[0].action;
    prepared.actors[4].position = [0., 0., 300.];
    let idle = prepared.finish()?;
    let tp = idle.actors[owner.index()].tp;
    for during_normal in [false, true] {
        let mut battle = idle.clone();
        let target = if during_normal {
            battle.step(crate::BattleInput::default())?;
            assert!(battle.approach_normal(owner).is_some());
            assert_eq!(battle.target(owner), Some(ActorId(3)));
            let target = ActorId(4);
            assert!(battle.queue_technique_target_from(owner, action, target, ActorId(0))?);
            target
        } else {
            let input = command_tests::assist_input(&battle, owner, action)?;
            battle.step(input.into())?;
            ActorId(3)
        };
        assert_eq!(battle.activity(owner), crate::Activity::Approaching);
        let mut attacked = false;
        for _ in 0..180 {
            battle.step(crate::BattleInput::default())?;
            let Some((_, sequence)) = battle.sequences().find(|(_, row)| row.actor == owner) else {
                continue;
            };
            if sequence.normal.is_some() {
                assert_eq!(sequence.target, ActorId(3));
                assert_eq!(battle.pending_technique_target(owner), Some(target));
                attacked = true;
                continue;
            }
            assert_eq!((sequence.action, sequence.target), (action, target));
            assert!(battle.approach_body_gap(owner, target) <= 50.);
            assert!(battle.actors[owner.index()].position[1] > 175.);
            assert!(battle.actors[owner.index()].movement.vertical <= 0.);
            break;
        }
        assert_eq!(attacked, during_normal);
        assert_eq!(battle.pending_technique(owner), None);
        assert_eq!(battle.actors[owner.index()].tp, tp - 5);
    }
    Ok(())
}

#[test]
fn grounded_normal_opening_preserves_rising_until_an_approach_reselects_it() -> Result<()> {
    for expected in [
        NormalAttack::Neutral,
        NormalAttack::Thrust,
        NormalAttack::Low,
    ] {
        let mut battle = prepared()?.finish()?;
        let mut random;
        let owner = ActorId(2);
        let target = ActorId(3);
        let seed = (0..100)
            .find(|&seed| crate::Random::new(seed).next_u16() % 4 == 1)
            .unwrap();
        random = crate::Random::new(seed);
        let selected = selector(&battle, owner, &mut random, None).normal_choice(target);
        assert_eq!(
            selected.action,
            battle.prepared.actor_setup[2]
                .control
                .as_ref()
                .unwrap()
                .normals[NormalAttack::Rising as usize]
                .action
        );
        battle.request_approach(
            crate::ActionRequest {
                actor: owner,
                target,
                action: selected.action,
            },
            target,
            crate::ApproachParameters {
                minimum: battle.selection_range(owner, selected.action)[0],
                maximum: battle.selection_range(owner, selected.action)[1],
                motion: None,
                motion_rate: 0.5,
                speed: 6.,
                turn_ticks: 8,
            },
        )?;
        assert_eq!(battle.approach_normal(owner), Some(NormalAttack::Rising));
        let next_seed = (0..100)
            .find(|&seed| crate::Random::new(seed).next_u16() % 4 == expected as u16)
            .unwrap();
        battle.random = crate::Random::new(next_seed);
        battle.advance_ai_approach(owner)?;
        assert_eq!(battle.approach_normal(owner), Some(expected));
    }
    Ok(())
}

#[test]
fn overlimit_summon_filter_applies_to_autonomous_choices_but_not_explicit_orders() -> Result<()> {
    let mut prepared = prepared_combo_arte(true)?;
    prepared.actors[2].overlimit = crate::OverLimit::active(200)?;
    let companion = prepared.resources.actor_setup[2]
        .companion
        .as_mut()
        .unwrap();
    companion.tactics.overlimit_summons_only = true;
    companion.initial_policy = [1, 1, 6];
    let mut battle = prepared.finish()?;
    let mut random = battle.random;
    let owner = ActorId(2);
    let action = battle.prepared.actor_setup[2].techniques[0].action;
    assert!(
        selector(&battle, owner, &mut random, None)
            .techniques()
            .next()
            .is_none()
    );
    assert!(battle.queue_technique_target(owner, action, ActorId(3))?);
    assert!(battle.request_queued_technique(owner, &mut Vec::new())?);
    assert!(battle.runtime[2].task().approach().is_some());
    battle.prepared.actor_setup[2].techniques[0]
        .capabilities
        .summon = true;
    assert!(
        selector(&battle, owner, &mut random, None)
            .techniques()
            .next()
            .is_some()
    );
    Ok(())
}

#[test]
fn rejected_automatic_combo_checks_wait_for_the_authored_retry() -> Result<()> {
    let mut prepared = prepared_combo_arte(true)?;
    let normal = crate::ActionKey(0);
    let attack =
        crate::tests::attack_mut(Arc::make_mut(&mut prepared.resources.actions.entries[0]));
    attack.chain_at = Some(2);
    attack.chain_retry_at = Some(6);
    let owner = ActorId(2);
    prepared.actors[2].equipment.stats.level = 30;
    prepared.actors[2].equipment.max_tp = 100;
    prepared.actors[2].tp = 20;
    prepared.resources.actor_setup[2]
        .companion
        .as_mut()
        .unwrap()
        .initial_policy = [1, 6, 1];
    let mut battle = prepared.finish()?;
    let mut cues = Vec::new();
    battle.start_admitted_action(
        crate::ActionRequest {
            actor: owner,
            target: ActorId(3),
            action: normal,
        },
        &mut cues,
    )?;
    let id = cues
        .iter()
        .find_map(|cue| {
            if let crate::Cue::Started { action, .. } = cue {
                Some(*action)
            } else {
                None
            }
        })
        .unwrap();
    let mut sequence = battle.take_sequence(&id).unwrap();
    battle.update = sequence.started_at + 1;
    battle.runtime[2].combo.normal_links = 2;
    battle.confirm_actor_contact(owner);
    let seed = (0..100)
        .find(|&seed| {
            let mut random = crate::Random::new(seed);
            random.next_u16() % 100 >= 25 && random.next_u16() % 100 >= 25
        })
        .unwrap();
    battle.random = crate::Random::new(seed);
    let mut expected = battle.random;
    expected.next_u16();
    for age in 2..6 {
        sequence.age = age;
        assert!(!battle.chain_normal(id, &sequence, 0., &mut Vec::new())?);
        assert_eq!(
            battle.random.state(),
            expected.state(),
            "unexpected retry at age {age}"
        );
    }
    sequence.age = 6;
    expected.next_u16();
    assert!(!battle.chain_normal(id, &sequence, 0., &mut Vec::new())?);
    assert_eq!(battle.random.state(), expected.state());
    sequence.age = 7;
    assert!(!battle.chain_normal(id, &sequence, 0., &mut Vec::new())?);
    assert_eq!(battle.random.state(), expected.state());
    Ok(())
}

#[test]
fn auto_doll_uses_the_last_legal_normal_to_link_its_arte() -> Result<()> {
    use crate::{action_selection::BufferedAction, control::NormalState::Attack};
    let owner = ActorId(2);
    let mut prepared = prepared_combo_arte(true)?;
    let advanced = prepared.resources.actions.insert(crate::tests::action(6));
    let setup = &mut prepared.resources.actor_setup[2];
    setup.battle_form = true;
    setup.arte_chain_limit = Some(3);
    setup.companion.as_mut().unwrap().initial_policy = [1, 1, 1];
    setup.techniques[0].capabilities.family = Some(crate::ArteFamily::Basic);
    let basic = setup.techniques[0];
    setup.techniques.push(technique(
        advanced,
        11,
        crate::TechniqueCapabilities {
            family: Some(crate::ArteFamily::Advanced),
            ..basic.capabilities
        },
    ));
    let actor = &mut prepared.actors[2];
    actor.equipment.normal_combo_limit = 6;
    actor.equipment.stats.level = 30;
    actor.tp = actor.equipment.max_tp;
    let mut battle = prepared.finish()?;
    battle.runtime[2].target = ActorId(3);
    for (super_blast, hit, use_arte) in [
        (false, 2, false),
        (false, 3, true),
        (true, 3, false),
        (true, 6, true),
    ] {
        battle.actors[2].equipment.combo_traits.super_blast = super_blast;
        battle.runtime[2].combo = Default::default();
        battle.runtime[2].combo.normal_links = hit - 1;
        let mut random = battle.random;
        let next =
            selector(&battle, owner, &mut random, None).combo(Some(Attack(NormalAttack::Neutral)));
        if use_arte {
            assert!(
                matches!(next, Some(BufferedAction::Technique(_))),
                "hit {hit}"
            );
            // An arte keeps the preceding normal count. A legal Basic to
            // Advanced link should still be considered at that count.
            battle.runtime[2]
                .combo
                .record(basic.action, Some(basic.capabilities));
            battle.confirm_actor_contact(owner);
            let follow = selector(&battle, owner, &mut random, None).combo(None);
            assert_eq!(
                follow,
                Some(BufferedAction::Technique(advanced)),
                "hit {hit}"
            );
        } else {
            assert!(matches!(next, Some(BufferedAction::Normal(_))), "hit {hit}");
        }
    }
    Ok(())
}

#[test]
fn neutral_combo_preference_precedes_the_automatic_finisher_fallback() -> Result<()> {
    use crate::{action_selection::BufferedAction, control::NormalState::Attack};
    use NormalAttack::{Finisher, Low, Neutral, Thrust};
    let battle = prepared()?.finish()?;
    let owner = ActorId(2);
    let mut policy = battle.companion_policy(owner).unwrap();
    for (preferred, fallback, expected) in [
        (Finisher, None, Finisher),
        (Finisher, Some(Low), Low),
        (Thrust, Some(Low), Thrust),
    ] {
        policy.tactics.neutral_followup = Some(preferred);
        policy.tactics.neutral_finisher_fallback = fallback;
        let mut random = battle.random;
        let next = selector(&battle, owner, &mut random, Some(policy)).combo(Some(Attack(Neutral)));
        assert!(matches!(next, Some(BufferedAction::Normal(role)) if role == expected));
    }
    Ok(())
}

#[test]
fn automatic_normal_requests_use_the_authored_fallback_after_sampling() -> Result<()> {
    let mut prepared = prepared()?;
    let control = Arc::make_mut(prepared.resources.actor_setup[2].control.as_mut().unwrap());
    control.normals[NormalAttack::Neutral as usize].continuation = crate::NormalContinuation {
        directions: 1 << NormalAttack::Thrust as u8,
        fallback: Some(NormalAttack::Low),
        buffer_aerial_input: false,
    };
    let mut battle = prepared.finish()?;
    let owner = ActorId(2);
    let mut seen = std::collections::BTreeSet::new();
    for seed in 0..30 {
        battle.random = crate::Random::new(seed);
        assert!(battle.advance_ai_combo(
            owner,
            Some(crate::control::NormalState::Attack(NormalAttack::Neutral))
        )?);
        let Some(crate::action_selection::BufferedAction::Normal(normal)) =
            battle.runtime[2].combo.buffered.take()
        else {
            panic!("normal continuation missing")
        };
        seen.insert(normal);
    }
    assert_eq!(
        seen,
        [NormalAttack::Thrust, NormalAttack::Low]
            .into_iter()
            .collect()
    );
    Ok(())
}

#[test]
fn unchanged_approach_does_not_query_geometry_or_consume_randomness() -> Result<()> {
    let prepared = prepared()?;
    for throws in [None, Some(crate::tests::companion_throws())] {
        let mut policy = prepared.resources.actor_setup[2]
            .companion
            .as_ref()
            .unwrap()
            .resolve([1, 5, 2])?;
        policy.tactics.throws = throws;
        let mut random = crate::Random::new(7);
        let before = random.state();
        assert_eq!(
            selection::approach(
                &prepared.actors[2],
                &prepared.actors[3],
                policy,
                NormalAttack::Neutral,
                &mut random,
                || panic!("unchanged approach queried geometry")
            ),
            None
        );
        assert_eq!(random.state(), before);
    }
    Ok(())
}
