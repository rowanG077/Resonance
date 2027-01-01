use super::*;
use crate::tests;
use crate::tests::prelude::*;
use crate::{ActionRequest, Side::*};

const OWNER: ActorId = ActorId(0);
const TARGET: ActorId = ActorId(1);
const ARTE: ActionKey = ActionKey(0);
const TECHNIQUE: TechniqueId = TechniqueId(1);

fn request() -> ActionRequest {
    tests::action_request(OWNER.0, ARTE, TARGET.0)
}

fn prepared(initial: u16) -> PreparedBattle {
    let mut owner = actor_with_collider(Party, 10.).controlled(Control::Auto);
    owner.movement.target_direction = [1., 0., 0.];
    let target = actor_with_collider(Enemy, 10.).at([100., 0., 0.]);
    let mut setup = tests::prepared([owner, target], 20);
    setup.action_mut(0).set_cost(7);
    setup.trained(OWNER, &[1], &[(1, initial)]).unwrap()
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
            let commit = |b: &mut Battle| b.commit_martial_use(OWNER, ActionKey(1));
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
        battle.start(normal)?;
        let sequence = battle.sequences().next().unwrap();
        let id = sequence.id;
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
    battle.start(request())?;
    observe!(battle.sequences().next().unwrap().action => ARTE, battle.actors[0].tp => tp);
    battle.idle()?;
    observe!(battle.actors[0].tp => tp - 7, uses(&battle) => Some(50));
    Ok(())
}

#[test]
fn learning_capacity_requires_a_real_actor_action_and_publishes_once() -> Result<()> {
    // Duplicate and missing actor rows are unrepresentable. An enemy slot
    // must still reject party training when the encounter activates.
    assert!(prepared(0).trained(TARGET, &[1], &[])?.finish().is_err());
    let mut setup = dormant_martial()?;
    setup.resources.actor_setup[OWNER].repertoire = Default::default();
    let mut b = setup.finish()?;
    assert!(b.record_technique_acquisition(OWNER, TECHNIQUE).is_err());
    assert!(b.technique_acquisitions().is_empty());
    assert!(b.validate_forget_technique(OWNER, ARTE).is_err());
    assert!(b.forget_technique(OWNER, ARTE).is_err());
    assert!(b.learned_technique(OWNER, ARTE).is_some());
    assert!(b.technique_enabled(OWNER, ARTE));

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
    forgetting_and_relearning_preserve_usage_and_the_active_proficiency(
        b = dormant_martial()?.finish()?
    ) {
        {
            for before in [49, 50] {
                assert_eq!(uses(b), Some(before));
                assert_eq!(b.record_technique_acquisition(OWNER, TECHNIQUE)?, ARTE);
                assert_eq!(b.learned_technique(OWNER, ARTE).unwrap().catalogue, TECHNIQUE);
                assert_eq!(uses(b), Some(before));
                b.actors[OWNER].hit_stop = 4;
                let tp = b.actors[OWNER].tp;
                b.start(request())?;
                let id = b.sequences().next().unwrap().id;
                if before == 49 {
                    b.forget_technique(OWNER, ARTE)?;
                    assert_eq!(b.technique_is_current(OWNER, TECHNIQUE), Some(false));
                    assert!(b.learned_technique(OWNER, ARTE).is_none());
                }
                let held = (Some(0), tp, 1, Some(before + 1));
                b.trace(std::iter::repeat_n((Tick, held), 4), |b, _| {
                    let owner = &b.actors[OWNER];
                    (b.action_age(id), owner.tp, owner.proficiency, uses(b))
                })?;
                b.play(Wait(30))?;
                observe!(b.sequence(&id).is_none(), b.actors[OWNER].tp => tp - 7, uses(b) => Some(before + 1));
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
}

#[test]
fn martial_use_commits_on_admission_but_only_the_first_attack_visit_pays() -> Result<()> {
    use crate::Rejection::{Busy, InsufficientTp};
    const ID: TechniqueId = TechniqueId(7);
    let account = |b: &Battle| (b.actors[OWNER].tp, b.technique_uses(OWNER, ID));
    for (initial, total, bonus) in [
        (0, 1, 0),
        (49, 50, 1),
        (249, 250, 5),
        (998, 999, 5),
        (999, 999, 5),
    ] {
        let mut setup = prepared(initial);
        setup.resources.technique_mut(0, ARTE).catalogue = ID;
        let sound = crate::AttackEvent::sound(Some(crate::Sound::Stream(1)));
        setup.attack_mut(0).events = vec![(0, sound)];
        let mut b = setup.trained(OWNER, &[7], &[(7, initial)])?.finish()?;
        b.actors[OWNER].hit_stop = 4;
        for (tp, freeze, reason) in [(6, 0, InsufficientTp), (40, 1, Busy)] {
            b.actors[OWNER].time_stop = freeze;
            b.actors[OWNER].tp = tp;
            b.start(request())?;
            observe!(b.cues.contains(&tests::rejected(0, reason)), account(&b) => (tp, Some(initial)));
        }
        b.actors[OWNER].time_stop = 0;
        b.start(request())?;
        let id = b.sequences().next().unwrap().id;
        observe!(format_args!("prior uses {initial}");
            account(&b) => (40, Some(total));
            b.actors[OWNER].proficiency => bonus;
            b.technique_uses(OWNER, TechniqueId(71)) => None;
        );
        let mut cancelled = b.clone();
        cancelled.play(Interrupt(id))?;
        observe!(cancelled.sequence(&id).is_none(), account(&cancelled) => (40, Some(total)));
        cancelled.start(request())?;
        assert_eq!(account(&cancelled), (40, Some((total + 1).min(999))));

        let action = |b: &Battle, f: &crate::BattleFrame| {
            (
                b.action_age(id),
                account(b),
                b.actors[OWNER].proficiency,
                count_cues!(f.cues, Cue::Sound { .. }),
            )
        };
        let held = (Some(0), (40, Some(total)), bonus, 0);
        b.trace(std::iter::repeat_n((Tick, held), 4), action)?;
        let mut depleted = b.clone();
        depleted.actors[OWNER].tp = 1;
        depleted.trace([(Tick, (Some(1), (0, Some(total)), bonus, 1))], action)?;
        b.trace([(Tick, (Some(1), (33, Some(total)), bonus, 1))], action)?;
        let cues = b.record([Interrupt(id), Wait(3)])?;
        assert_cue!(not cues, Cue::Sound { .. });
        observe!(account(&b) => (33, Some(total)), b.sequences().next().is_none());
    }
    Ok(())
}

fn hammer(prior: u16, luck: u16) -> Result<(PreparedBattle, Arc<crate::PreparedAttack>)> {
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
    let alternate = toss.track();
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
        battle.start(request())?;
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
        let sequence = battle.sequences().next().unwrap();
        let expected = if toss {
            alternate.clone()
        } else {
            battle.prepared.actions[request().action].clone().track()
        };
        assert!(Arc::ptr_eq(&sequence.definition.clone().track(), &expected));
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
        battle.start(request())?;
        unison.start_unison_arte(request())?;
        battle.idle()?;
        unison.idle()?;
        assert_eq!(
            battle.sequences().next().unwrap().combo,
            Some(crate::control::ComboWindow {
                opens_at: 8,
                retry_at: None,
                ends_at: 40,
                closed_input_ticks: 0,
            })
        );
        assert!(unison.sequences().next().unwrap().combo.is_none());
    }
    Ok(())
}

scenarios! {
    battle_end_rejects_new_actions_without_changing_usage(b = prepared(49).finish()?) {
        {
            b.actors[1].mark_dead();
        } => [b.recognize_result() => Some(crate::BattleResult::Victory)];
        {
            b.start(request())?;
            assert_cue!(b.cues, Cue::Rejected { reason: crate::Rejection::BattleEnding, .. });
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
    let learner = table.member(&[], &[(1, 49)])?;
    prepared.resources.actor_setup[0].control = Some(controls);
    prepared.resources.actor_setup[OWNER].repertoire = crate::learning::Repertoire::new(learner);
    Ok(prepared)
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
        let learned = battle.commit_martial_use(OWNER, ActionKey(1))?;
        assert_eq!(battle.random_state() != random, family == Basic);
        if family == Finisher {
            observe!(learned => None, battle.technique_acquisitions().is_empty());
        }
    }
    Ok(())
}

fn normal_learning_battle(mode: Control) -> Result<Battle> {
    let mut prepared = dormant_martial()?;
    prepared.actors[0].control = mode;
    let mut keys = vec![ARTE];
    for _ in 0..2 {
        let action = prepared.resources.actions.entries[0].clone();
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
            let member = b.current_techniques(OWNER).unwrap().clone();
            let counts = b.technique_counts(OWNER).cloned();
            let ledger = b.ledger().clone();
            let error = b.record_technique_acquisition(OWNER, TechniqueId(35)).unwrap_err();
        } => [error.to_string().contains("unprepared learning action"),
              b.current_techniques(OWNER).unwrap() => &member,
              b.technique_counts(OWNER) => counts.as_ref(), b.ledger() => &ledger,
              b.sequences().next().is_none()];
    }
}
