use super::*;
use crate::{CastTarget, TechniqueId};

fn portrait(actor: ActorId, eligible: bool) -> Option<CastTarget> {
    Some(CastTarget { actor, eligible })
}

fn released(frame: &crate::BattleFrame, actor: ActorId) -> Option<ActionId> {
    frame.cues.iter().find_map(|cue| match cue {
        Cue::Released {
            action,
            actor: owner,
            ..
        } if *owner == actor => Some(*action),
        _ => None,
    })
}

fn support_cast() -> Result<PreparedBattle> {
    let mut prepared = delay::controlled_prepared(Control::Manual, 4, CASTER_TP);
    prepared.resources.actor_setup[0].techniques[0]
        .capabilities
        .target = crate::TechniqueTarget::Ally;
    let cast = casting_definition(&mut prepared);
    cast.incantation_lead = Some(4);
    cast.self_incantation_lead = Some(3);
    cast.fallback_incantation_lead = Some(2);
    let release = Arc::make_mut(&mut cast.release);
    release.projectiles.clear();
    release.aid_response = true;
    release.recovery = vec![recovery(5, RecoveryTargets::Target, crate::tests::heal(30))];
    // The first ally, caster and fallen ally occupy consecutive HUD slots, in a
    // different order from the simulation's actor IDs.
    prepared.actors[0].control_slot = crate::ControllerPort::Two;
    prepared.actors[2].control_slot = crate::ControllerPort::Three;
    prepared.actors[2].hp = 0;
    let mut actors: Vec<_> = prepared
        .actors
        .into_iter()
        .zip(prepared.resources.actor_setup)
        .collect();
    actors.push((crate::tests::actor(Side::Party), actors[2].1.clone()));
    actors.swap(0, 3);
    PreparedBattle::new(actors, prepared.resources.actions, 1)
}

#[test]
fn support_cursor_rebinds_on_input_and_resolves_the_heal_at_impact() -> Result<()> {
    let first = ActorId(0);
    let ally = ActorId(2);
    let caster = ActorId(3);
    let mut battle = support_cast()?.finish()?;
    let mut input = crate::ControlInput::neutral(caster);
    input.assigned_arte = Some(TechniqueId(66));
    battle.step(input.into())?;
    input.assigned_arte = None;
    input.technique.held = true;
    // The fifth update advances the cast twice, but moves the cursor only once.
    battle.actors[caster.index()].haste = crate::ActionRate::new(20, 5);
    let mut lines = Vec::new();
    for (step, expected, eligible) in [
        (0, caster, true),
        (-1, first, true),
        (-1, ally, false),
        (-1, caster, true),
        (1, ally, false),
    ] {
        input.cast_target_step = step;
        let frame = battle.step(input.into())?;
        lines.extend(
            frame
                .cues
                .iter()
                .filter_map(incantation)
                .map(|phase| (expected, phase)),
        );
        assert_eq!(
            frame.actors[caster.index()].cast_target,
            portrait(expected, eligible)
        );
    }
    // The initial self chant plays once on its own clock, even after retargeting.
    assert_eq!(lines, [(ally, CastPhase::SelfIncantation)]);
    let check_heal = |mut battle: Battle, recipient: ActorId| -> Result<()> {
        let hp = battle.actor(recipient)?.hp;
        let mut responses = Vec::new();
        for _ in 0..10 {
            for cue in battle.step(BattleInput::default())?.cues {
                if let Cue::AidReceived { actor } = cue {
                    responses.push(actor);
                }
            }
        }
        assert_eq!(
            responses,
            (recipient != caster).then_some(recipient).as_slice()
        );
        assert_eq!(battle.actor(recipient)?.hp, hp + 30);
        assert_eq!(battle.snapshot().actors[caster.index()].cast_target, None);
        assert_eq!(battle.target(caster), Some(ActorId(1)));
        Ok(())
    };
    // Selecting the fallen ally chose the caster. Revival updates the marker,
    // but only a fresh stick edge changes the spell's recipient.
    crate::tests::revive(&mut battle, ally, 1, &mut Vec::new())?;
    assert_eq!(
        battle.snapshot().actors[caster.index()].cast_target,
        portrait(ally, true)
    );
    check_heal(battle.clone(), caster)?;
    battle.set_control_mode(caster, Control::SemiAuto)?;
    for step in [1, -1] {
        input.cast_target_step = step;
        battle.step(input.into())?;
    }
    check_heal(battle.clone(), ally)?;
    // Reordering moves the portraits underneath the cursor. A stationary
    // cursor preserves the recipient selected on the previous edge.
    let mut reordered = battle.clone();
    reordered.reorder_party(&[caster, ally, first])?;
    assert_eq!(
        reordered.snapshot().actors[caster.index()].cast_target,
        portrait(first, true)
    );
    check_heal(reordered.clone(), ally)?;
    // A heal aimed at an ally who subsequently falls uses the spell's normal
    // fallback to the first living ally when its recovery pulse executes.
    for (mut battle, fallback, expected) in [
        (battle, first, portrait(ally, false)),
        (reordered, caster, portrait(first, true)),
    ] {
        battle.actors[ally.index()].hp = 0;
        battle.enter_death(ally, &mut Vec::new());
        assert_eq!(
            battle.snapshot().actors[caster.index()].cast_target,
            expected
        );
        check_heal(battle.clone(), fallback)?;
        // The recipient can recover after dispatch but before the heal lands.
        assert!(released(&battle.step(BattleInput::default())?, caster).is_some());
        crate::tests::step_idle(&mut battle, 2)?;
        crate::tests::revive(&mut battle, ally, 1, &mut Vec::new())?;
        check_heal(battle, ally)?;
    }
    Ok(())
}

#[test]
fn hidden_cast_replacement_can_target_an_ally_without_becoming_a_command() -> Result<()> {
    let caster = ActorId(3);
    let ally = ActorId(0);
    let mut prepared = support_cast()?;
    let setup = &mut prepared.resources.actor_setup[caster.index()];
    setup.techniques[0].capabilities.family = Some(crate::ArteFamily::Finisher);
    setup.cast_replacements.push(CastReplacement {
        input: ALTERNATE,
        output: CAST,
        required_uses: vec![(TechniqueId(65), 50)],
        trigger: CastReplacementTrigger::Chance { one_in: 1 },
    });
    let mut battle = prepared
        .with_technique_learning_members(vec![crate::tests::counted_techniques(
            caster,
            &[65],
            &[(65, 50), (66, 0)],
        )])?
        .finish()?;
    assert!(!battle.queue_technique_target(caster, CAST, ally)?);
    battle.step(action_input(caster, ALTERNATE, ActorId(1)))?;
    let mut input = crate::ControlInput::neutral(caster);
    input.cast_target_step = -1;
    let frame = battle.step(input.into())?;
    assert_eq!(
        frame.actors[caster.index()].cast_target,
        portrait(ally, true)
    );
    crate::tests::step_idle(&mut battle, 10)?;
    assert_eq!(battle.actor(ally)?.hp, 80);
    assert_eq!(battle.actor(caster)?.hp, 50);
    assert!(!battle.technique_target_eligible(caster, CAST, ally));
    Ok(())
}

#[test]
fn group_recovery_keeps_the_selected_ally_for_the_next_pulse() -> Result<()> {
    let (caster, fallen, living) = (ActorId(3), ActorId(2), ActorId(0));
    for (group, selected, other) in [
        (RecoveryBenefit::Restore { percent: 25 }, fallen, living),
        (RecoveryBenefit::Resurrect { percent: 25 }, living, fallen),
    ] {
        let mut prepared = support_cast()?;
        let spell = Arc::make_mut(&mut casting_definition(&mut prepared).release);
        spell.transition_ticks = 1;
        spell.origin = crate::SpellOrigin::SceneFixed { position: [0.; 3] };
        let haste = RecoveryBenefit::Haste {
            percent: 20,
            updates: 180,
        };
        spell.recovery = vec![
            recovery(3, RecoveryTargets::LivingAllies, group),
            recovery(5, RecoveryTargets::SceneTarget, haste),
        ];
        let mut battle = prepared.finish()?;
        assert!(battle.technique_target_eligible(caster, CAST, selected));
        battle.step(action_input(caster, CAST, selected))?;
        crate::tests::step_idle(&mut battle, 12)?;
        assert_eq!(battle.actor(fallen)?.hp, 25);
        assert!(battle.actor(selected)?.haste.remaining() > 0);
        assert_eq!(battle.actor(other)?.haste.remaining(), 0);
    }
    Ok(())
}

#[test]
fn resurrection_keeps_the_fallen_ally_chosen_when_its_scene_opens() -> Result<()> {
    let selected = ActorId(0);
    let fallen = ActorId(2);
    let caster = ActorId(3);
    let mut prepared = support_cast()?;
    prepared.resources.actor_setup[caster.index()].techniques[0]
        .capabilities
        .revives = true;
    let spell = Arc::make_mut(&mut casting_definition(&mut prepared).release);
    spell.transition_ticks = 1;
    spell.origin = crate::SpellOrigin::SceneGround { toward_caster: 0. };
    // The caster's heal comes first, but resurrection selects the scene target.
    spell.recovery[0].targets = RecoveryTargets::Caster;
    spell.recovery.push(recovery(
        5,
        RecoveryTargets::SceneTarget,
        RecoveryBenefit::Resurrect { percent: 30 },
    ));
    let mut battle = prepared.finish()?;
    battle.enter_petrified(selected, &mut Vec::new());
    battle.step(action_input(caster, CAST, fallen))?;
    let mut input = crate::ControlInput::neutral(caster);
    input.cast_target_step = 1;
    let frame = battle.step(input.into())?;
    assert_eq!(
        frame.cues.iter().find_map(incantation),
        Some(CastPhase::Incantation)
    );
    assert_eq!(
        frame.actors[caster.index()].cast_target,
        portrait(selected, true)
    );
    crate::tests::step_idle(&mut battle, 7)?;
    let volley = battle.volleys.values().next().unwrap();
    assert_eq!(volley.recovery_target, selected);
    assert_eq!(volley.target, fallen);
    // The selected ally falls after the scene has found a different body.
    battle.actors[selected.index()].hp = 0;
    battle.enter_death(selected, &mut Vec::new());
    crate::tests::step_idle(&mut battle, 5)?;
    assert_eq!(battle.actor(fallen)?.hp, 30);
    assert_eq!(battle.actor(selected)?.hp, 0);
    assert_eq!(battle.actor(caster)?.hp, 80);
    Ok(())
}

#[test]
fn only_recovery_aimed_at_the_selected_actor_can_enable_a_fallen_target() -> Result<()> {
    use crate::RecoveryTargets::{
        Area, Caster, LivingAllies, OpponentArea, OpponentTarget, SceneTarget,
    };
    use crate::TechniqueTarget::{Ally, Enemy};
    let caster = ActorId(3);
    for (aim, pulse, eligible) in [
        (Enemy, Caster, false),
        (Enemy, LivingAllies, false),
        (Enemy, OpponentTarget, true),
        (Ally, Caster, false),
        (Ally, SceneTarget, true),
        (
            Ally,
            Area {
                radius: 10.,
                inclusive: true,
            },
            false,
        ),
        (
            Enemy,
            OpponentArea {
                radius: 10.,
                inclusive: true,
            },
            false,
        ),
    ] {
        let mut prepared = support_cast()?;
        prepared.resources.actor_setup[caster.index()].techniques[0]
            .capabilities
            .target = aim;
        let spell = Arc::make_mut(&mut casting_definition(&mut prepared).release);
        spell.origin = crate::SpellOrigin::SceneCasterRoot;
        spell.recovery[0] = recovery(5, pulse, RecoveryBenefit::Revive { fallen_hp: 30 });
        let mut battle = prepared.finish()?;
        let target = if aim == Enemy { ActorId(1) } else { ActorId(0) };
        battle.actors[caster.index()].position = [0.; 3];
        battle.actors[target.index()].position = [100., 0., 0.];
        assert!(battle.technique_target_eligible(caster, CAST, target));
        battle.actors[target.index()].hp = 0;
        battle.enter_death(target, &mut Vec::new());
        assert_eq!(
            battle.technique_target_eligible(caster, CAST, target),
            eligible,
            "{aim:?} with {pulse:?}"
        );
    }
    Ok(())
}

#[test]
fn explicit_opponent_revival_survives_selection_and_approach() -> Result<()> {
    let (issuer, fallen, caster) = (ActorId(0), ActorId(1), ActorId(3));
    let mut prepared = support_cast()?;
    prepared.actors[caster.index()].control = Control::Auto;
    prepared.resources.actor_setup[caster.index()].techniques[0]
        .capabilities
        .target = crate::TechniqueTarget::Enemy;
    let cast = casting_definition(&mut prepared);
    // Pay for the cast and clear its queue before the actual release.
    cast.release_pose = CastReleasePose::Anticipated {
        release: None,
        release_loop_start: 0.,
    };
    Arc::make_mut(&mut cast.release).recovery[0] = recovery(
        5,
        RecoveryTargets::OpponentTarget,
        RecoveryBenefit::Revive { fallen_hp: 30 },
    );
    let mut actors: Vec<_> = prepared
        .actors
        .into_iter()
        .zip(prepared.resources.actor_setup)
        .collect();
    actors.push((crate::tests::actor(Side::Enemy), Default::default()));
    let mut battle = PreparedBattle::new(actors, prepared.resources.actions, 1)?.finish()?;
    battle.actors[fallen.index()].hp = 0;
    battle.enter_death(fallen, &mut Vec::new());
    let live = battle.select_target_step(issuer, None, 0);
    assert_eq!(live, Some(ActorId(4)));
    assert_eq!(
        battle.select_command_target(issuer, caster, TechniqueId(66), live, 1)?,
        Some(fallen)
    );
    assert_eq!(battle.snapshot().targets[issuer.index()], Some(fallen));
    battle.clear_command_target();
    assert!(battle.queue_technique_target_from(caster, CAST, fallen, issuer)?);
    assert!(battle.request_queued_technique(caster, &mut Vec::new())?);
    crate::tests::step_idle(&mut battle, 20)?;
    assert_eq!(battle.pending_technique(caster), None);
    assert_eq!(battle.actor(fallen)?.hp, 30);
    Ok(())
}

#[test]
fn a_later_cure_keeps_a_petrified_ally_selected_through_release() -> Result<()> {
    let caster = ActorId(3);
    let ally = ActorId(0);
    let mut prepared = support_cast()?;
    let spell = Arc::make_mut(&mut casting_definition(&mut prepared).release);
    spell.origin = crate::SpellOrigin::GroundAtRelease { toward_caster: 0. };
    spell.recovery.push(recovery(
        8,
        RecoveryTargets::Target,
        RecoveryBenefit::Cleanse,
    ));
    let mut battle = prepared.finish()?;
    battle.enter_petrified(ally, &mut Vec::new());
    assert!(battle.technique_target_eligible(caster, CAST, ally));
    battle.step(action_input(caster, CAST, ally))?;
    crate::tests::step_idle(&mut battle, 14)?;
    assert_eq!(battle.volleys.values().next().unwrap().target, ally);
    // The first heal still finds a living recipient before the cure lands.
    assert_eq!(battle.actor(caster)?.hp, 80);
    assert!(battle.actor(ally)?.available());
    Ok(())
}

#[test]
fn caster_recovery_does_not_redirect_the_arte() -> Result<()> {
    use crate::TechniqueTarget::{Ally, Enemy, SelfTarget};
    let caster = ActorId(0);
    let enemy = ActorId(1);
    let ally = ActorId(2);
    for (aim, target) in [(Enemy, enemy), (Ally, ally), (SelfTarget, caster)] {
        let mut prepared = delay::controlled_prepared(Control::Manual, 1, CASTER_TP);
        prepared.actors[enemy.index()].position[0] = 50.;
        prepared.actors[ally.index()].position[0] = -50.;
        let row = &mut prepared.resources.actor_setup[0].techniques[0];
        row.capabilities.target = aim;
        row.capabilities.offensive = aim == Enemy;
        let spell = Arc::make_mut(&mut casting_definition(&mut prepared).release);
        spell.origin = crate::SpellOrigin::GroundAtRelease { toward_caster: 0. };
        spell
            .recovery
            .push(recovery(1, RecoveryTargets::Caster, crate::tests::heal(20)));
        let mut battle = prepared.finish()?;
        battle.step(action_input(caster, CAST, target))?;
        crate::tests::step_idle(&mut battle, 3)?;
        let volley = battle.volleys.values().next().unwrap();
        assert_eq!(volley.target, target, "{aim:?}");
        assert_eq!(volley.origin, Some(battle.actor(target)?.position));
        assert_eq!(
            battle.projectiles.values().next().unwrap().frame.target,
            target
        );
        assert_eq!(battle.actor(caster)?.hp, 70);
        assert_eq!(battle.actor(ally)?.hp, 50);
        assert_eq!(battle.actor(enemy)?.hp, 50);
    }
    Ok(())
}

#[test]
fn ordinary_and_stored_casts_keep_support_and_opponent_targets_without_repaying() {
    for (stored, support) in [(false, false), (true, false), (false, true), (true, true)] {
        let mut prepared = spell_charge::charged_prepared(Control::Manual, 0);
        if support {
            let release = Arc::make_mut(&mut casting_definition(&mut prepared).release);
            release.projectiles.clear();
            release.policy = crate::SpellPolicy::TransferRecovery {
                appearance: crate::EffectAppearance {
                    resource: crate::ResourceId(0),
                    member: 1,
                },
                apex: 120.,
                speed: 40.,
                benefit: RecoveryBenefit::Tp { amount: 15 }.into(),
            };
            prepared.actors[2].tp = 0;
            prepared.resources.actor_setup[0].techniques[0]
                .capabilities
                .target = crate::TechniqueTarget::Ally;
        }
        let mut battle = prepared.finish().unwrap();
        let initial_tp = battle.actors[0].tp;
        let cost = battle.prepared.actions.entries[0].tp_cost;
        if stored {
            spell_charge::store(&mut battle);
        } else {
            // The admission target deliberately differs from the current opponent.
            battle
                .step(action_input(ActorId(0), CAST, ActorId(2)))
                .unwrap();
            if support {
                let ally = ActorId(2);
                assert_eq!(battle.runtime[0].support_target, ally);
                battle.actors[ally.index()].hp = 0;
                battle.enter_death(ally, &mut Vec::new());
                let mut input = crate::ControlInput::neutral(ActorId(0));
                input.technique.held = true;
                input.cast_target_step = 1;
                battle.step(input.into()).unwrap();
                let frame = battle.step(input.into()).unwrap();
                assert_eq!(frame.actors[0].cast_target, portrait(ally, true));
            }
        }
        battle.runtime[0].target = ActorId(1);
        if stored {
            battle.runtime[0].support_target = ActorId(2);
        }
        let mut frame = if stored {
            spell_charge::enter_recovery(&mut battle)
        } else {
            battle.step(BattleInput::default()).unwrap()
        };
        let mut resident = None;
        for _ in 0..80 {
            if let Some(action) = released(&frame, ActorId(0)) {
                resident = Some(action);
                break;
            }
            frame = battle.step(BattleInput::default()).unwrap();
        }
        let resident = resident.expect("cast should release once");
        assert_eq!(battle.actors[0].tp, initial_tp - cost);
        assert_eq!(battle.technique_uses(ActorId(0), TechniqueId(66)), Some(50));
        assert_eq!(
            battle.volleys[&resident].target,
            if support { ActorId(2) } else { ActorId(1) },
            "stored={stored}, support={support}"
        );
        assert_eq!(battle.actors[0].stored_spell, None);
        if support && !stored {
            // Charge is already in flight when its selected ally revives.
            crate::tests::step_idle(&mut battle, 2).unwrap();
            crate::tests::revive(&mut battle, ActorId(2), 1, &mut Vec::new()).unwrap();
        }
        for _ in 0..8 {
            let frame = battle.step(BattleInput::default()).unwrap();
            assert!(released(&frame, ActorId(0)).is_none());
            assert_eq!(battle.actors[0].tp, initial_tp - cost);
            assert_eq!(battle.technique_uses(ActorId(0), TechniqueId(66)), Some(50));
        }
        if support {
            assert_eq!(battle.actors[2].tp, 15);
        }
    }
}

#[test]
fn special_guard_can_cancel_the_retargeted_partys_unfinished_cast() {
    {
        let mut prepared = spell_charge::charged_prepared(Control::Manual, 0);
        casting_definition(&mut prepared).duration_override = Some(30);
        casting_definition(&mut prepared).threat = Some(crate::CastingThreat {
            offensive: true,
            element: Some(crate::Element::Water),
        });
        prepared.actors[2].side = Side::Enemy;
        prepared.actors[2].control = Control::Enemy;
        let mut enemy_cast = prepared.resources.actions.entries[0].as_ref().clone();

        cast_mut(&mut enemy_cast).duration_override = Some(1);
        prepared
            .resources
            .actions
            .entries
            .push(Arc::new(enemy_cast));
        prepared.resources.actor_setup[2] = Default::default();
        crate::tests::assign_action(&mut prepared, 2, LEARNED);
        prepared.resources.actor_setup[0].spell_charge = None;
        prepared.targets[0] = ActorId(2);

        let guard = prepared.resources.actions.insert(crate::ActionDefinition {
            normal: None,
            tp_cost: 0,
            execution: crate::ActionExecution::Attack(crate::PreparedAttack {
                events: vec![(0, crate::AttackEvent::SpecialGuard)],
                ..crate::tests::attack(0)
            }),
        });
        let mut members = vec![];
        for actor in [ActorId(0), ActorId(1)] {
            prepared.actors[actor.index()].side = Side::Party;
            prepared.actors[actor.index()].control = Control::Auto;
            prepared.resources.actor_setup[actor.index()].special_guard = Some(guard);
            prepared.resources.actor_setup[actor.index()]
                .techniques
                .push(crate::PreparedTechnique {
                    player_range: [0.; 2],
                    ai_range: [0.; 2],
                    capabilities: crate::TechniqueCapabilities {
                        target: crate::TechniqueTarget::SelfTarget,
                        ..Default::default()
                    },
                    ..crate::tests::technique(guard, 34)
                });
            members.push(crate::tests::counted_techniques(actor, &[34, 66], &[]));
        }
        prepared.actors[1].tp = 47;
        prepared.actors[1].equipment.max_tp = 100;
        prepared.resources.actor_setup[1]
            .techniques
            .push(casting_technique(CAST, 66));
        let mut battle = prepared
            .with_technique_learning_members(members)
            .unwrap()
            .finish()
            .unwrap();
        let tp = battle.actors[2].tp;
        let cost = battle.prepared.actions.entries[0].tp_cost;
        battle
            .step(BattleInput {
                actions: vec![
                    ActionRequest {
                        actor: ActorId(2),
                        action: LEARNED,
                        target: ActorId(0),
                    },
                    ActionRequest {
                        actor: ActorId(1),
                        action: CAST,
                        target: ActorId(2),
                    },
                ],
                ..Default::default()
            })
            .unwrap();
        battle.runtime[2].target = ActorId(1);
        let mut resident = None;
        let mut threatened = false;
        for _ in 0..80 {
            let frame = battle.step(BattleInput::default()).unwrap();
            if let Some(action) = released(&frame, ActorId(2)) {
                assert_eq!(battle.volleys[&action].target, ActorId(1));
                assert!(resident.replace(action).is_none());
                // Retargeting the caster leaves the released spell's target intact.
                battle.runtime[2].target = ActorId(0);
            }
            assert_eq!(battle.runtime[0].special_guard_pending, None);
            if battle.runtime[1].special_guard_pending == Some(TechniqueId(34)) {
                threatened = true;
                break;
            }
        }
        assert!(
            resident.is_some() && threatened,
            "resident={resident:?}, threatened={threatened}"
        );
        assert_eq!(battle.actors[2].tp, tp - cost);
        assert!(
            battle
                .casting_remaining(ActorId(1))
                .is_some_and(|remaining| remaining > 0)
        );
        battle.step(BattleInput::default()).unwrap();
        assert_eq!(battle.casting_remaining(ActorId(1)), None);
        assert_eq!(battle.actors[1].tp, 47);
        assert_eq!(battle.activity(ActorId(1)), crate::Activity::Recovering);
    }
}
