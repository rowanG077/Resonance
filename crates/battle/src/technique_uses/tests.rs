use super::*;
use crate::TechniqueId;
use crate::{ActionDefinition, ActionRequest, BattleInput, Control, Cue, PreparedBattle, Side};
use std::{collections::BTreeMap, sync::Arc};

fn prepared(initial: u16) -> PreparedBattle {
    let action = ActionDefinition {
        normal: None,
        execution: crate::ActionExecution::Attack(crate::tests::attack(20)),
        tp_cost: 7,
    };
    let mut actors = vec![
        crate::tests::actor(Side::Party),
        crate::tests::actor(Side::Enemy),
    ];
    actors[0].control = Control::Auto;
    actors[0].movement.target_direction = [1., 0., 0.];
    actors[1].position[0] = 100.;

    for actor in &mut actors {
        actor.body.collider = Some(crate::Collider::sphere(10.));
    }
    PreparedBattle::new(
        (actors)
            .into_iter()
            .zip(vec![
                crate::ActorSetup {
                    techniques: vec![crate::tests::technique(crate::ActionKey(0), 1)],
                    ..Default::default()
                },
                crate::ActorSetup::default(),
            ])
            .collect(),
        (vec![action]).into(),
        1,
    )
    .unwrap()
    .with_technique_learning_members(vec![crate::tests::counted_techniques(
        ActorId(0),
        &[1],
        &[(1, initial)],
    )])
    .unwrap()
}

#[test]
fn learning_rolls_wait_until_the_candidate_can_activate() -> Result<()> {
    for (requires_overlimit, hp_below_percent) in [(true, None), (false, Some(50))] {
        let mut setup = dormant_martial()?;
        let caps = &mut setup.resources.actor_setup[0].techniques[0].capabilities;
        caps.requires_overlimit = requires_overlimit;
        caps.hp_below_percent = hp_below_percent;
        let mut battle = setup.finish()?;
        let before = battle.random;
        let normal = crate::ActionKey(1);
        assert_eq!(
            battle.commit_martial_use(ActorId(0), normal, &mut vec![])?,
            None
        );
        assert_eq!(battle.random, before);
        assert!(battle.technique_acquisitions().is_empty());

        battle.actors[0].overlimit = crate::OverLimit::active(60)?;
        battle.actors[0].hp = 49;
        battle.commit_martial_use(ActorId(0), normal, &mut vec![])?;
        assert_ne!(battle.random, before);
    }
    Ok(())
}

#[test]
fn learning_during_normal_attacks_holds_then_releases_the_acquired_action_for_free() -> Result<()> {
    let mut battle = dormant_martial()?.finish()?;
    // One end-to-end scenario exercises actual learning; individual probability
    // boundaries are covered by the learning policy's explicit-roll tests.
    for _ in 0..64 {
        let tp = battle.actors[0].tp;
        battle.start(
            ActionRequest {
                action: crate::ActionKey(1),
                ..request()
            },
            &mut vec![],
        )?;
        let (&id, sequence) = battle.sequences().next().unwrap();
        let learned = !battle.technique_acquisitions().is_empty();
        assert_eq!(
            sequence.action,
            crate::ActionKey(if learned { 0 } else { 1 })
        );
        assert_eq!(battle.actors[0].tp, tp);
        while battle.timed_hold_remaining().is_some() {
            let frame = battle.step(BattleInput::default())?;
            assert_eq!(frame.clock, crate::BattleClock::Learning(ActorId(0)));
            assert_eq!(battle.sequence(&id).unwrap().age, 0);
        }
        battle.step(BattleInput {
            interrupt: vec![id],
            ..Default::default()
        })?;
        if learned {
            break;
        }
    }
    assert_eq!(battle.technique_acquisitions().len(), 1);
    assert_eq!(battle.technique_acquisitions()[0].catalogue, TechniqueId(1));
    assert_eq!(battle.technique_uses(ActorId(0), TechniqueId(1)), Some(49));
    let tp = battle.actors[0].tp;
    battle.start(request(), &mut vec![])?;
    assert_eq!(
        battle.sequences().next().unwrap().1.action,
        crate::ActionKey(0)
    );
    assert_eq!(battle.actors[0].tp, tp);
    battle.step(BattleInput::default())?;
    assert_eq!(battle.actors[0].tp, tp - 7);
    assert_eq!(battle.technique_uses(ActorId(0), TechniqueId(1)), Some(50));
    Ok(())
}

#[test]
fn learning_capacity_requires_a_real_actor_action_and_publishes_once() -> Result<()> {
    for owners in [&[ActorId(1)][..], &[ActorId(99)], &[ActorId(0), ActorId(0)]] {
        let rows = owners
            .iter()
            .map(|&actor| crate::tests::counted_techniques(actor, &[1], &[]))
            .collect();
        assert!(prepared(0).with_technique_learning_members(rows).is_err());
    }
    let mut ownerless = dormant_martial()?;
    ownerless.technique_learning_members.clear();
    let mut ownerless = ownerless.finish()?;
    assert!(
        ownerless
            .record_technique_acquisition(ActorId(0), TechniqueId(1))
            .is_err()
    );
    assert!(ownerless.technique_acquisitions().is_empty());
    assert!(
        ownerless
            .validate_forget_technique(ActorId(0), crate::ActionKey(0))
            .is_err()
    );
    assert!(
        ownerless
            .forget_technique(ActorId(0), crate::ActionKey(0))
            .is_err()
    );
    assert!(
        ownerless
            .learned_technique(ActorId(0), crate::ActionKey(0))
            .is_some()
    );
    assert!(
        ownerless.runtime[0]
            .control
            .as_ref()
            .unwrap()
            .disabled_techniques
            .is_empty()
    );
    let mut candidate = prepared(0);
    candidate.resources.actor_setup[0].techniques[0].catalogue = TechniqueId(2);
    let mut battle = candidate
        .with_technique_learning_members(vec![crate::tests::counted_techniques(
            ActorId(0),
            &[],
            &[(2, 0)],
        )])?
        .finish()?;
    assert_eq!(
        battle.record_technique_acquisition(ActorId(0), TechniqueId(2))?,
        crate::ActionKey(0)
    );
    assert_eq!(
        battle.record_technique_acquisition(ActorId(0), TechniqueId(2))?,
        crate::ActionKey(0)
    );
    assert_eq!(battle.technique_acquisitions().len(), 1);
    assert!(
        battle
            .record_technique_acquisition(ActorId(0), TechniqueId(35))
            .is_err()
    );
    Ok(())
}

#[test]
fn forgetting_and_relearning_keep_the_accumulated_count() -> Result<()> {
    let mut battle = dormant_martial()?.finish()?;
    assert_eq!(battle.technique_uses(ActorId(0), TechniqueId(1)), Some(49));
    assert_eq!(
        battle.record_technique_acquisition(ActorId(0), TechniqueId(1))?,
        crate::ActionKey(0)
    );
    assert_eq!(
        battle.record_technique_use(ActorId(0), crate::ActionKey(0), false),
        Some(TechniqueId(1))
    );
    assert_eq!(battle.technique_uses(ActorId(0), TechniqueId(1)), Some(50));
    battle.forget_technique(ActorId(0), crate::ActionKey(0))?;
    assert_eq!(
        battle.technique_is_current(ActorId(0), TechniqueId(1)),
        Some(false)
    );
    assert!(
        battle
            .learned_technique(ActorId(0), crate::ActionKey(0))
            .is_none()
    );
    assert_eq!(battle.technique_uses(ActorId(0), TechniqueId(1)), Some(50));
    assert_eq!(
        battle.record_technique_acquisition(ActorId(0), TechniqueId(1))?,
        crate::ActionKey(0)
    );
    assert_eq!(battle.technique_uses(ActorId(0), TechniqueId(1)), Some(50));
    assert_eq!(
        battle
            .learned_technique(ActorId(0), crate::ActionKey(0))
            .unwrap()
            .catalogue,
        TechniqueId(1)
    );
    assert_eq!(
        battle.record_technique_use(ActorId(0), crate::ActionKey(0), false),
        Some(TechniqueId(1))
    );
    assert_eq!(battle.technique_uses(ActorId(0), TechniqueId(1)), Some(51));
    assert_eq!(battle.technique_acquisitions().len(), 2);
    Ok(())
}

fn parameters() -> crate::ApproachParameters {
    crate::ApproachParameters {
        minimum: 0.,
        maximum: 120.,
        motion: None,
        motion_rate: 0.5,
        speed: 6.,
        turn_ticks: 8,
    }
}

fn request() -> ActionRequest {
    ActionRequest {
        actor: ActorId(0),
        target: ActorId(1),
        action: crate::ActionKey(0),
    }
}

#[test]
fn count_history_preserves_unsupported_and_forgotten_techniques() -> Result<()> {
    let mut battle = prepared(0)
        .with_technique_learning_members(vec![crate::tests::counted_techniques(
            ActorId(0),
            &[1, 2, 254],
            &[(2, 12), (3, 20), (254, 7)],
        )])?
        .finish()?;
    assert_eq!(
        battle.technique_counts(ActorId(0)).unwrap(),
        &BTreeMap::from([
            (TechniqueId(1), 0),
            (TechniqueId(2), 12),
            (TechniqueId(3), 20),
            (TechniqueId(254), 7)
        ])
    );
    assert_eq!(
        battle.technique_is_current(ActorId(0), TechniqueId(254)),
        Some(true)
    );
    assert_eq!(battle.technique_uses(ActorId(0), TechniqueId(4)), None);
    assert_eq!(
        battle.record_technique_use(ActorId(0), crate::ActionKey(0), false),
        Some(TechniqueId(1))
    );
    assert_eq!(battle.technique_uses(ActorId(0), TechniqueId(1)), Some(1));
    assert_eq!(battle.technique_uses(ActorId(0), TechniqueId(2)), Some(12));
    assert_eq!(battle.technique_uses(ActorId(0), TechniqueId(3)), Some(20));
    Ok(())
}

#[test]
fn usage_totals_and_proficiency_are_bounded() -> Result<()> {
    for (initial, total, bonus) in [
        (0, 1, 0),
        (49, 50, 1),
        (249, 250, 5),
        (998, 999, 5),
        (999, 999, 5),
    ] {
        let mut battle = prepared(initial).finish().unwrap();
        battle.start(request(), &mut vec![])?;
        assert_eq!(
            battle.technique_uses(ActorId(0), TechniqueId(1)),
            Some(total)
        );
        assert_eq!(battle.technique_uses(ActorId(0), TechniqueId(71)), None);
        assert_eq!(battle.actors[0].proficiency, bonus);
        battle.step(BattleInput::default())?;
        assert_eq!(
            battle.technique_uses(ActorId(0), TechniqueId(1)),
            Some(total)
        );
    }
    Ok(())
}

#[test]
fn single_hammer_uses_its_own_threshold_without_an_elemental_variant() -> Result<()> {
    for (prior, luck, toss, stop) in [
        (15, 800, false, 0),
        (16, 800, true, 0),
        (16, 0, false, 0),
        (16, 0, false, 2),
    ] {
        let mut setup = prepared(prior);
        setup.actors[0].equipment.luck = luck;
        let mut alternate = crate::tests::action(40);
        crate::tests::attack_mut(&mut alternate).events.push((
            0,
            crate::AttackEvent::EffectNotice {
                text: "Lucky Toss".into(),
                duration: 60,
            },
        ));
        let alternate = Arc::new(alternate);
        let primary = &mut setup.resources.actions.entries[0];
        crate::tests::attack_mut(Arc::make_mut(primary)).entry = Some(crate::AttackEntry {
            alternate: Arc::clone(&alternate),
            condition: crate::EntryCondition::Lucky {
                minimum_uses: 17,
                luck_divisor: 8u16.try_into()?,
            },
        });
        let expected = if toss { alternate } else { Arc::clone(primary) };
        let mut battle = setup.finish()?;
        battle.start(request(), &mut vec![])?;
        battle.actors[0].hit_stop = stop;
        let mut expected_random = battle.random;
        if prior + 1 >= 17 {
            expected_random.next_u16();
        }
        // A failed roll keeps the primary track without rerolling during hit stop.
        for _ in 0..stop {
            battle.step(BattleInput::default())?;
            assert_eq!(battle.random, expected_random);
        }
        let frame = battle.step(BattleInput::default())?;
        assert_eq!(battle.random, expected_random);
        let sequence = battle.sequences().next().unwrap().1;
        assert!(Arc::ptr_eq(&sequence.definition, &expected));
        assert_eq!(
            frame.cues.iter().any(|cue| matches!(
                cue,
                Cue::EffectNotice { actor: ActorId(0), text, duration: 60 } if text == "Lucky Toss"
            )),
            toss
        );
    }
    Ok(())
}

#[test]
fn toss_hammer_uses_its_own_combo_window_unless_unison_owns_the_action() -> Result<()> {
    for preselected in [false, true] {
        let mut setup = prepared(16);
        setup.actors[0].equipment.luck = 800;
        if preselected {
            // An elemental alternative makes the luck roll happen at admission.
            setup.actors[0].equipment.base_element = Some(crate::Element::Ice);
            let ice = setup.resources.actions.insert(crate::tests::action(30));
            let mut row = crate::tests::technique(ice, 2);
            row.element = Some(crate::Element::Ice);
            setup.resources.actor_setup[0].techniques.push(row);
            setup = setup.with_elemental_variants([(
                TechniqueId(1),
                crate::Element::Ice,
                TechniqueId(2),
                17,
            )])?;
        }
        let mut toss = crate::tests::action(40);
        crate::tests::attack_mut(&mut toss).chain_at = Some(8);
        let action = Arc::make_mut(&mut setup.resources.actions.entries[0]);
        crate::tests::attack_mut(action).entry = Some(crate::AttackEntry {
            alternate: Arc::new(toss),
            condition: crate::EntryCondition::Lucky {
                minimum_uses: 17,
                luck_divisor: 8u16.try_into()?,
            },
        });
        let mut battle = setup.finish()?;
        let mut unison = battle.clone();
        battle.start(request(), &mut vec![])?;
        unison.start_unison_arte(request(), &mut vec![])?;
        battle.step(BattleInput::default())?;
        unison.step(BattleInput::default())?;
        assert_eq!(
            battle.sequences().next().unwrap().1.combo,
            Some(crate::control::ComboWindow {
                opens_at: 8,
                retry_at: None,
                ends_at: 40,
                closed_input_ticks: 0,
            })
        );
        assert!(unison.sequences().next().unwrap().1.combo.is_none());
    }
    Ok(())
}

#[test]
fn death_during_approach_does_not_count_an_unstarted_action() -> Result<()> {
    let mut battle = prepared(49).finish().unwrap();
    battle.actors[0].heading = -90.;
    assert!(battle.request_approach(
        crate::ActionRequest {
            actor: ActorId(0),
            target: ActorId(1),
            action: crate::ActionKey(0)
        },
        ActorId(1),
        parameters()
    )?);
    assert_eq!(battle.technique_uses(ActorId(0), TechniqueId(1)), Some(49));
    battle.actors[0].hp = 0;
    battle.actors[0].availability = crate::ActorAvailability::Dead;
    battle.step(BattleInput::default())?;
    assert!(battle.sequences().next().is_none());
    assert_eq!(battle.technique_uses(ActorId(0), TechniqueId(1)), Some(49));
    Ok(())
}

#[test]
fn moving_request_waits_for_arrival_and_cancelled_approach_never_counts() -> Result<()> {
    for cancel in [false, true] {
        let mut battle = prepared(49).finish().unwrap();
        battle.actors[1].position[0] = 400.;

        assert!(battle.request_approach(
            crate::ActionRequest {
                actor: ActorId(0),
                target: ActorId(1),
                action: crate::ActionKey(0)
            },
            ActorId(1),
            parameters()
        )?);
        assert_eq!(battle.technique_uses(ActorId(0), TechniqueId(1)), Some(49));
        battle.step(BattleInput::default())?;
        if cancel {
            battle.cancel_approach(0);
        } else {
            battle.actors[1].position[0] = 100.;
        }
        for _ in 0..16 {
            battle.step(BattleInput::default())?;
            if battle.runtime[0].task().approach().is_none() {
                break;
            }
        }
        assert!(battle.runtime[0].task().approach().is_none());
        assert_eq!(
            battle.technique_uses(ActorId(0), TechniqueId(1)),
            Some(if cancel { 49 } else { 50 })
        );
    }
    Ok(())
}

#[test]
fn insufficient_tp_at_arrival_does_not_count_or_start_the_action() -> Result<()> {
    let mut battle = prepared(49).finish().unwrap();
    battle.actors[0].heading = -90.;
    assert!(battle.request_approach(
        crate::ActionRequest {
            actor: ActorId(0),
            target: ActorId(1),
            action: crate::ActionKey(0)
        },
        ActorId(1),
        parameters()
    )?);
    battle.actors[0].tp = 0;
    for _ in 0..8 {
        let frame = battle.step(BattleInput::default())?;
        assert!(!frame.cues.iter().any(|cue| matches!(
            cue,
            Cue::Started {
                actor: ActorId(0),
                ..
            }
        )));
    }
    assert_eq!(battle.technique_uses(ActorId(0), TechniqueId(1)), Some(49));
    assert_eq!(battle.actors[0].tp, 0);
    Ok(())
}

#[test]
fn rejected_direct_request_does_not_count_and_two_admissions_count_twice() -> Result<()> {
    let mut battle = prepared(10).finish().unwrap();
    battle.actors[0].tp = 6;
    battle.start(request(), &mut vec![])?;
    assert_eq!(battle.technique_uses(ActorId(0), TechniqueId(1)), Some(10));
    battle.actors[0].tp = 40;
    battle.start(request(), &mut vec![])?;
    let first = *battle.sequences().map(|(id, _)| id).next().unwrap();
    battle.step(BattleInput {
        interrupt: vec![first],
        ..Default::default()
    })?;
    battle.start(request(), &mut vec![])?;
    assert_eq!(battle.technique_uses(ActorId(0), TechniqueId(1)), Some(12));
    Ok(())
}

#[test]
fn battle_end_rejects_new_actions_without_changing_usage() -> Result<()> {
    let mut battle = prepared(49).finish().unwrap();
    battle.actors[1].availability = crate::ActorAvailability::Dead;
    battle.actors[1].hp = 0;
    assert_eq!(
        battle.recognize_result(),
        Some(crate::BattleResult::Victory)
    );
    let mut cues = vec![];
    battle.start(request(), &mut cues)?;
    assert!(cues.iter().any(|cue| matches!(
        cue,
        Cue::Rejected {
            reason: crate::Rejection::BattleEnding,
            ..
        }
    )));
    assert_eq!(battle.technique_uses(ActorId(0), TechniqueId(1)), Some(49));
    Ok(())
}

fn dormant_martial() -> Result<PreparedBattle> {
    let mut prepared = prepared(49);
    let normals = crate::tests::normal_controls(
        &mut prepared.resources.actions,
        crate::tests::attack(20),
        [0., 120.],
    );
    prepared.actors[0].control = Control::Manual;
    prepared.actors[0].movement.direction = [0., 0., 1.];
    let mut table = crate::tests::learning_catalogue(2, &[1]);
    table.rules[1].required_level = 1;
    let member = crate::learning::LearningCatalogue::new(Arc::new(table.build()))?.prepare_member(
        crate::learning::LearningEntry {
            character: crate::tests::learning_owner(),
            level: 1,
            balance: 0,
            angel_progress: 1,
            current: Default::default(),
            counts: [(TechniqueId(1), 49)].into_iter().collect(),
        },
    )?;
    prepared.resources.actor_setup[0].control = Some(Arc::new(crate::ControlDefinition {
        normals,
        walk_speed: 5.,
        run_speed: 10.,
        turn_ticks: 1,
        motions: None,
    }));
    prepared.resources.actor_setup[0].techniques =
        vec![crate::tests::technique(crate::ActionKey(0), 1)];
    prepared.with_technique_learning_members(vec![crate::learning::TechniqueLearningMember {
        actor: ActorId(0),
        member,
    }])
}

#[test]
fn acquired_action_keeps_its_proficiency_after_forgetting() -> Result<()> {
    let mut battle = dormant_martial()?.finish()?;
    battle.record_technique_acquisition(ActorId(0), TechniqueId(1))?;
    battle.actors[0].hit_stop = 4;
    battle.start(request(), &mut vec![])?;
    let second = *battle.sequences().map(|(id, _)| id).next().unwrap();
    assert_eq!(battle.actors[0].tp, 40);
    assert_eq!(battle.actors[0].proficiency, 1);
    battle.forget_technique(ActorId(0), crate::ActionKey(0))?;
    assert_eq!(
        battle.technique_is_current(ActorId(0), TechniqueId(1)),
        Some(false)
    );
    for _ in 0..4 {
        battle.step(BattleInput::default())?;
        assert_eq!(battle.action_age(second), Some(0));
        assert_eq!(battle.actors[0].proficiency, 1);
    }
    crate::tests::step_idle(&mut battle, 30)?;
    assert!(battle.sequence(&second).is_none());
    assert_eq!(battle.actors[0].tp, 33);
    assert_eq!(battle.technique_uses(ActorId(0), TechniqueId(1)), Some(50));
    Ok(())
}

fn normal_learning_battle(mode: Control) -> Result<Battle> {
    let mut prepared = dormant_martial()?;
    prepared.actors[0].control = mode;
    for _ in 0..2 {
        let action = (*prepared.resources.actions.entries[0]).clone();

        prepared.resources.actions.entries.push(Arc::new(action));
    }
    prepared.resources.actor_setup[0].techniques = [
        (crate::ActionKey(0), 1),
        (crate::ActionKey(8), 2),
        (crate::ActionKey(9), 3),
    ]
    .into_iter()
    .map(|(action, catalogue)| crate::tests::technique(action, catalogue))
    .collect();
    prepared = prepared.with_technique_learning_members(vec![crate::tests::counted_techniques(
        ActorId(0),
        &[1, 2, 3],
        &[],
    )])?;
    let mut battle = prepared.finish()?;
    // Forgetting a technique disables it until it is learned again.
    battle.forget_technique(ActorId(0), crate::ActionKey(0))?;
    battle.set_technique_enabled(ActorId(0), crate::ActionKey(9), false)?;
    Ok(battle)
}

#[test]
fn relearning_publishes_once_and_only_enables_the_relearned_arte() -> Result<()> {
    for mode in [Control::Manual, Control::SemiAuto, Control::Auto] {
        let mut battle = normal_learning_battle(mode)?;
        assert!(!battle.technique_enabled(ActorId(0), crate::ActionKey(0)));
        battle.record_technique_acquisition(ActorId(0), TechniqueId(1))?;
        battle.record_technique_acquisition(ActorId(0), TechniqueId(1))?;
        assert!(battle.technique_enabled(ActorId(0), crate::ActionKey(0)));
        assert!(battle.technique_enabled(ActorId(0), crate::ActionKey(8)));
        assert!(!battle.technique_enabled(ActorId(0), crate::ActionKey(9)));
        assert_eq!(battle.technique_uses(ActorId(0), TechniqueId(1)), Some(0));
        assert_eq!(battle.technique_acquisitions().len(), 1);
    }
    Ok(())
}

#[test]
fn unprepared_acquisition_preserves_membership_and_ledger() -> Result<()> {
    let mut battle = dormant_martial()?.finish()?;
    let member = battle.learning_members[0].member.current().clone();
    let counts = battle.technique_counts(ActorId(0)).cloned();
    let ledger = battle.ledger().clone();
    let error = battle
        .record_technique_acquisition(ActorId(0), TechniqueId(35))
        .unwrap_err();
    assert!(error.to_string().contains("unprepared learning action"));
    assert_eq!(battle.learning_members[0].member.current(), &member);
    assert_eq!(battle.technique_counts(ActorId(0)), counts.as_ref());
    assert_eq!(battle.ledger(), &ledger);
    assert!(battle.sequences().next().is_none());
    Ok(())
}
