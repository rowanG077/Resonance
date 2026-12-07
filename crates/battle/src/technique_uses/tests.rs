use super::*;
use crate::tests::scenario::Step::{Interrupt, Wait};
use crate::tests::{self, actor_with_collider, assert_cue, scenario::approach};
use crate::{ActionDefinition, ActionRequest, Control, PreparedBattle, Side::*};
use resonance_content::observe;
use resonance_content::scenarios;
use std::sync::Arc;

const OWNER: ActorId = ActorId(0);
const TARGET: ActorId = ActorId(1);
const ARTE: ActionKey = ActionKey(0);
const TECHNIQUE: TechniqueId = TechniqueId(1);

fn request() -> ActionRequest {
    tests::action_request(OWNER.0, ARTE, TARGET.0)
}

fn prepared(initial: u16) -> PreparedBattle {
    let mut owner = actor_with_collider(Party, 10.);
    owner.control = Control::Auto;
    owner.movement.target_direction = [1., 0., 0.];
    let target = actor_with_collider(Enemy, 10.).at([100., 0., 0.]);
    let mut setup = tests::prepared([owner, target], 20);
    setup.action_mut(0).tp_cost = 7;
    setup.trained(OWNER, &[1], &[(1, initial)]).unwrap()
}

fn approaching(turning: bool) -> Result<Battle> {
    let mut battle = prepared(49).finish()?;
    if turning {
        battle.actors[0].heading = -90.;
    } else {
        battle.actors[1].position[0] = 400.;
    }
    assert!(battle.request_approach(request(), TARGET, approach([0., 120.]))?);
    assert_eq!(uses(&battle), Some(49));
    Ok(battle)
}

fn uses(battle: &Battle) -> Option<u16> {
    battle.technique_uses(OWNER, TECHNIQUE)
}

fn gated(overlimit: bool, hp: Option<u8>) -> Result<Battle> {
    let mut setup = dormant_martial()?;
    let caps = &mut setup.resources.actor_setup[0].techniques[0].capabilities;
    caps.requires_overlimit = overlimit;
    caps.hp_below_percent = hp;
    setup.finish()
}

scenarios! {
    learning_rolls_wait_until_the_candidate_can_activate(
        battle = gated(overlimit, hp)?; (overlimit, hp) in [(true, None), (false, Some(50))]
    ) {
        {
            let before = battle.random;
            let commit = |b: &mut Battle| b.commit_martial_use(OWNER, ActionKey(1), &mut vec![]);
        } => [commit(battle)? => None, battle.random => before,
              battle.technique_acquisitions().is_empty()];
        {
            battle.actors[0].overlimit = crate::OverLimit::active(60)?;
            battle.actors[0].hp = 49;
            commit(battle)?;
        } => [battle.random != before];
    }
}

#[test]
fn learning_during_normal_attacks_holds_then_releases_the_acquired_action_for_free() -> Result<()> {
    let mut battle = dormant_martial()?.finish()?;
    // One end-to-end scenario exercises actual learning; individual probability
    // boundaries are covered by the learning policy's explicit-roll tests.
    for _ in 0..64 {
        let tp = battle.actors[0].tp;
        let normal = tests::action_request(OWNER.0, ActionKey(1), TARGET.0);
        battle.start(normal, &mut vec![])?;
        let (&id, sequence) = battle.sequences().next().unwrap();
        let learned = !battle.technique_acquisitions().is_empty();
        assert_eq!(sequence.action, ActionKey(if learned { 0 } else { 1 }));
        assert_eq!(battle.actors[0].tp, tp);
        while battle.timed_hold_remaining().is_some() {
            let frame = battle.idle()?;
            assert_eq!(frame.clock, crate::BattleClock::Learning(OWNER));
            assert_eq!(battle.sequence(&id).unwrap().age, 0);
        }
        battle.play(Interrupt(id))?;
        if learned {
            break;
        }
    }
    assert_eq!(battle.technique_acquisitions().len(), 1);
    assert_eq!(battle.technique_acquisitions()[0].catalogue, TECHNIQUE);
    assert_eq!(uses(&battle), Some(49));
    let tp = battle.actors[0].tp;
    battle.start(request(), &mut vec![])?;
    observe!(battle.sequences().next().unwrap().1.action => ARTE, battle.actors[0].tp => tp);
    battle.idle()?;
    observe!(battle.actors[0].tp => tp - 7, uses(&battle) => Some(50));
    Ok(())
}

#[test]
fn learning_capacity_requires_a_real_actor_action_and_publishes_once() -> Result<()> {
    for owners in [&[TARGET][..], &[ActorId(99)], &[OWNER, OWNER]] {
        let rows = owners
            .iter()
            .map(|&actor| tests::counted_techniques(actor, &[1], &[]))
            .collect();
        assert!(prepared(0).with_technique_learning_members(rows).is_err());
    }
    let mut setup = dormant_martial()?;
    setup.technique_learning_members.clear();
    let mut b = setup.finish()?;
    assert!(b.record_technique_acquisition(OWNER, TECHNIQUE).is_err());
    assert!(b.technique_acquisitions().is_empty());
    assert!(b.validate_forget_technique(OWNER, ARTE).is_err());
    assert!(b.forget_technique(OWNER, ARTE).is_err());
    assert!(b.learned_technique(OWNER, ARTE).is_some());
    let control = b.runtime[0].control.as_ref().unwrap();
    assert!(control.disabled_techniques.is_empty());

    let mut candidate = prepared(0);
    let id = TechniqueId(2);
    candidate.resources.technique_mut(0, ARTE).catalogue = id;
    let mut battle = candidate.trained(OWNER, &[], &[(2, 0)])?.finish()?;
    for _ in 0..2 {
        assert_eq!(battle.record_technique_acquisition(OWNER, id)?, ARTE);
    }
    observe!(
        battle.technique_acquisitions().len() => 1,
        battle.record_technique_acquisition(OWNER, TechniqueId(35)).is_err(),
    );
    Ok(())
}

scenarios! {
    forgetting_and_relearning_keep_the_accumulated_count(b = dormant_martial()?.finish()?) {
        {} => [uses(b) => Some(49)];
        {
            for before in [49, 50] {
                assert_eq!(b.record_technique_acquisition(OWNER, TECHNIQUE)?, ARTE);
                assert_eq!(uses(b), Some(before));
                assert_eq!(b.learned_technique(OWNER, ARTE).unwrap().catalogue, TECHNIQUE);
                assert_eq!(b.record_technique_use(OWNER, ARTE, false), Some(TECHNIQUE));
                assert_eq!(uses(b), Some(before + 1));
                if before == 49 {
                    b.forget_technique(OWNER, ARTE)?;
                    assert_eq!(b.technique_is_current(OWNER, TECHNIQUE), Some(false));
                    assert!(b.learned_technique(OWNER, ARTE).is_none());
                    assert_eq!(uses(b), Some(50));
                }
            }
        } => [b.technique_acquisitions().len() => 2];
    }
    count_history_preserves_unsupported_and_forgotten_techniques(
        b = prepared(0).trained(OWNER, &[1, 2, 254], &[(2, 12), (3, 20), (254, 7)])?.finish()?
    ) {
        {
            let history = [(1, 0), (2, 12), (3, 20), (254, 7)];
            let expected = BTreeMap::from(history.map(|(id, uses)| (TechniqueId(id), uses)));
        } => [b.technique_counts(OWNER).unwrap() => &expected,
              b.technique_is_current(OWNER, TechniqueId(254)) => Some(true),
              b.technique_uses(OWNER, TechniqueId(4)) => None];
        {} => [b.record_technique_use(OWNER, ARTE, false) => Some(TECHNIQUE), uses(b) => Some(1),
               b.technique_uses(OWNER, TechniqueId(2)) => Some(12),
               b.technique_uses(OWNER, TechniqueId(3)) => Some(20)];
    }
    usage_totals_and_proficiency_are_bounded(
        b = prepared(initial).finish()?;
        (initial, total, bonus) in [(0, 1, 0), (49, 50, 1), (249, 250, 5), (998, 999, 5), (999, 999, 5)]
    ) {
        { b.start(request(), &mut vec![])?; }
            => [uses(b) => Some(total), b.technique_uses(OWNER, TechniqueId(71)) => None,
                b.actors[0].proficiency => bonus];
        { b.idle()?; } => [uses(b) => Some(total)];
    }
}

fn hammer(prior: u16, luck: u16) -> Result<(PreparedBattle, Arc<ActionDefinition>)> {
    let mut setup = prepared(prior);
    setup.actors[0].equipment.luck = luck;
    let mut toss = tests::action(40);
    let attack = tests::attack_mut(&mut toss);
    attack.chain_at = Some(8);
    attack.events.push((
        0,
        crate::AttackEvent::EffectNotice {
            text: "Lucky Toss".into(),
            duration: 60,
        },
    ));
    let alternate = Arc::new(toss);
    setup.attack_mut(0).entry = Some(crate::AttackEntry {
        alternate: Arc::clone(&alternate),
        condition: crate::EntryCondition::Lucky {
            minimum_uses: 17,
            luck_divisor: 8u16.try_into()?,
        },
    });
    Ok((setup, alternate))
}

#[test]
fn single_hammer_uses_its_own_threshold_without_an_elemental_variant() -> Result<()> {
    for (prior, luck, toss, stop) in [
        (15, 800, false, 0),
        (16, 800, true, 0),
        (16, 0, false, 0),
        (16, 0, false, 2),
    ] {
        let (setup, alternate) = hammer(prior, luck)?;
        let mut battle = setup.finish()?;
        battle.start(request(), &mut vec![])?;
        battle.actors[0].hit_stop = stop;
        let mut expected_random = battle.random;
        if prior + 1 >= 17 {
            expected_random.next_u16();
        }
        // A failed roll keeps the primary track without rerolling during hit stop.
        for _ in 0..stop {
            battle.idle()?;
            assert_eq!(battle.random, expected_random);
        }
        let frame = battle.idle()?;
        assert_eq!(battle.random, expected_random);
        let sequence = battle.sequences().next().unwrap().1;
        let primary = &battle.prepared.actions[request().action];
        let expected = if toss { &alternate } else { primary };
        assert!(Arc::ptr_eq(&sequence.definition, expected));
        assert_eq!(
            frame.has_cue(|cue| matches!(
                cue,
                Cue::EffectNotice { actor: OWNER, text, duration: 60 } if text == "Lucky Toss"
            )),
            toss
        );
    }
    Ok(())
}

#[test]
fn toss_hammer_uses_its_own_combo_window_unless_unison_owns_the_action() -> Result<()> {
    for preselected in [false, true] {
        let (mut setup, _) = hammer(16, 800)?;
        if preselected {
            // An elemental alternative makes the luck roll happen at admission.
            let ice = crate::Element::Ice;
            setup.actors[0].equipment.base_element = Some(ice);
            let action = setup.resources.actions.insert(tests::action(30));
            let mut row = tests::technique(action, 2);
            row.element = Some(ice);
            setup.resources.actor_setup[0].techniques.push(row);
            setup = setup.with_elemental_variants([(TECHNIQUE, ice, row.catalogue, 17)])?;
        }
        let mut battle = setup.finish()?;
        let mut unison = battle.clone();
        battle.start(request(), &mut vec![])?;
        unison.start_unison_arte(request(), &mut vec![])?;
        battle.idle()?;
        unison.idle()?;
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

scenarios! {
    death_during_approach_does_not_count_an_unstarted_action(b = approaching(true)?) {
        {
            b.actors[0].hp = 0;
            b.actors[0].availability = crate::ActorAvailability::Dead;
            b.idle()?;
        } => [b.sequences().next().is_none(), uses(b) => Some(49)];
    }
    moving_request_waits_for_arrival_and_cancelled_approach_never_counts(
        b = approaching(false)?; (cancel, count) in [(false, 50), (true, 49)]
    ) {
        {
            b.idle()?;
            if cancel {
                b.cancel_approach(0);
            } else {
                b.actors[1].position[0] = 100.;
            }
            b.idle_until(16, |battle, _| battle.runtime[0].task().approach().is_none())?;
        } => [uses(b) => Some(count)];
    }
    insufficient_tp_at_arrival_does_not_count_or_start_the_action(b = approaching(true)?) {
        {
            b.actors[0].tp = 0;
            for _ in 0..8 {
                assert_cue!(not b.idle()?.cues, Cue::Started { actor: OWNER, .. });
            }
        } => [uses(b) => Some(49), b.actors[0].tp => 0];
    }
    rejected_direct_request_does_not_count_and_two_admissions_count_twice(
        b = prepared(10).finish()?
    ) {
        {
            b.actors[0].tp = 6;
            b.start(request(), &mut vec![])?;
        } => [uses(b) => Some(10)];
        {
            b.actors[0].tp = 40;
            b.start(request(), &mut vec![])?;
            let first = *b.sequences().next().unwrap().0;
            b.play(Interrupt(first))?;
            b.start(request(), &mut vec![])?;
        } => [uses(b) => Some(12)];
    }
    battle_end_rejects_new_actions_without_changing_usage(b = prepared(49).finish()?) {
        {
            b.actors[1].availability = crate::ActorAvailability::Dead;
            b.actors[1].hp = 0;
        } => [b.recognize_result() => Some(crate::BattleResult::Victory)];
        {
            let mut cues = vec![];
            b.start(request(), &mut cues)?;
            assert_cue!(cues, Cue::Rejected { reason: crate::Rejection::BattleEnding, .. });
        } => [uses(b) => Some(49)];
    }
}

fn dormant_martial() -> Result<PreparedBattle> {
    let mut prepared = prepared(49);
    let mut controls = prepared.controls(5., tests::attack(20));
    Arc::make_mut(&mut controls).turn_ticks = 1;
    prepared.actors[0].control = Control::Manual;
    prepared.actors[0].movement.direction = [0., 0., 1.];
    let mut table = tests::learning_catalogue(2, &[1]);
    table.rules[1].required_level = 1;
    let learner = table.member(OWNER, &[], &[(1, 49)])?;
    prepared.resources.actor_setup[0].control = Some(controls);
    prepared.with_technique_learning_members(vec![learner])
}

#[test]
fn unavailable_finishers_do_not_roll_for_learning() -> Result<()> {
    use crate::ArteFamily::{Basic, Finisher};

    // A form has no unlocked link. An ordinary actor is in an enemy scene.
    for (form, family) in [(true, Finisher), (false, Finisher), (false, Basic)] {
        let mut prepared = dormant_martial()?;
        let setup = &mut prepared.resources.actor_setup[0];
        setup.battle_form = form;
        setup.techniques[0].capabilities.family = Some(family);
        setup.techniques[0].capabilities.requires_overlimit = form;
        let mut battle = prepared.finish()?;
        if !form {
            let scene = battle.allocate_action_id()?;
            battle.begin_action_scene(scene, TARGET, 30);
        }
        let random = battle.random_state();
        let learned = battle.commit_martial_use(OWNER, ActionKey(1), &mut vec![])?;
        assert_eq!(battle.random_state() != random, family == Basic);
        if family == Finisher {
            observe!(learned => None, battle.technique_acquisitions().is_empty());
        }
    }
    Ok(())
}

scenarios! {
    acquired_action_keeps_its_proficiency_after_forgetting(b = dormant_martial()?.finish()?) {
        {
            b.record_technique_acquisition(OWNER, TECHNIQUE)?;
            b.actors[0].hit_stop = 4;
            b.start(request(), &mut vec![])?;
            let second = *b.sequences().next().unwrap().0;
        } => [b.actors[0].tp => 40, b.actors[0].proficiency => 1];
        { b.forget_technique(OWNER, ARTE)?; }
            => [b.technique_is_current(OWNER, TECHNIQUE) => Some(false)];
        {
            for _ in 0..4 {
                b.idle()?;
                assert_eq!(b.action_age(second), Some(0));
                assert_eq!(b.actors[0].proficiency, 1);
            }
            b.play(Wait(30))?;
        } => [b.sequence(&second).is_none(), b.actors[0].tp => 33, uses(b) => Some(50)];
    }
}

fn normal_learning_battle(mode: Control) -> Result<Battle> {
    let mut prepared = dormant_martial()?;
    prepared.actors[0].control = mode;
    let mut keys = vec![ARTE];
    for _ in 0..2 {
        let action = (*prepared.resources.actions.entries[0]).clone();
        keys.push(prepared.resources.actions.insert(action));
    }
    assert_eq!(keys, [ARTE, ActionKey(8), ActionKey(9)]);
    prepared.resources.actor_setup[0].techniques = keys
        .into_iter()
        .zip(1..)
        .map(|(key, id)| tests::technique(key, id))
        .collect();
    let mut battle = prepared.trained(OWNER, &[1, 2, 3], &[])?.finish()?;
    // Forgetting a technique disables it until it is learned again.
    battle.forget_technique(OWNER, ARTE)?;
    battle.set_technique_enabled(OWNER, ActionKey(9), false)?;
    Ok(battle)
}

scenarios! {
    relearning_publishes_once_and_only_enables_the_relearned_arte(
        b = normal_learning_battle(mode)?; mode in [Control::Manual, Control::SemiAuto, Control::Auto]
    ) {
        {} => [!b.technique_enabled(OWNER, ARTE)];
        {
            for _ in 0..2 {
                b.record_technique_acquisition(OWNER, TECHNIQUE)?;
            }
        } => [b.technique_enabled(OWNER, ARTE), b.technique_enabled(OWNER, ActionKey(8)),
              !b.technique_enabled(OWNER, ActionKey(9)), uses(b) => Some(0),
              b.technique_acquisitions().len() => 1];
    }
    unprepared_acquisition_preserves_membership_and_ledger(b = dormant_martial()?.finish()?) {
        {
            let member = b.learning_members[0].current().clone();
            let counts = b.technique_counts(OWNER).cloned();
            let ledger = b.ledger().clone();
            let error = b.record_technique_acquisition(OWNER, TechniqueId(35)).unwrap_err();
        } => [error.to_string().contains("unprepared learning action"),
              b.learning_members[0].current() => &member,
              b.technique_counts(OWNER) => counts.as_ref(), b.ledger() => &ledger,
              b.sequences().next().is_none()];
    }
}
