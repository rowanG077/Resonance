use super::*;
use crate::TechniqueId;

#[path = "combo_tests/aerial_spell.rs"]
mod aerial_spell;

#[test]
fn normal_combo_uses_the_actors_authored_direction_and_fallback() -> Result<()> {
    for (directions, fallback, expected) in [
        (
            1 << NormalAttack::Thrust as u8,
            Some(NormalAttack::Low),
            Some(NormalAttack::Thrust),
        ),
        (0, Some(NormalAttack::Low), Some(NormalAttack::Low)),
        (0, None, None),
    ] {
        let mut prepared = prepared(Manual);
        let control = prepared.resources.control_mut(0);
        control.normals[NormalAttack::Neutral as usize].continuation = NormalContinuation {
            directions,
            fallback,
            ..Default::default()
        };
        let mut battle = prepared.finish()?;
        normal(&mut battle)?;
        battle.step(input([0, -80], true))?;
        let actual = match battle.runtime[0].combo.buffered {
            Some(BufferedAction::Normal(next)) => Some(next),
            None => None,
            _ => panic!("unexpected technique input"),
        };
        assert_eq!(actual, expected);
    }
    Ok(())
}

fn shared_prepared(mode: Control) -> PreparedBattle {
    let mut prepared = shortcuts_prepared(mode);
    for row in &mut prepared.resources.actions.entries[7..] {
        let row = Arc::make_mut(row);
        row.execution = crate::ActionExecution::Attack(crate::PreparedAttack {
            chain_at: Some(3),
            recovery: 4,
            ..crate::tests::attack(12)
        });
    }
    // Three distinct no-EX families and one descriptor without a family bit.
    for row in &mut prepared.resources.actor_setup[0].techniques {
        row.capabilities.family = [
            Some(crate::ArteFamily::Basic),
            Some(crate::ArteFamily::Advanced),
            Some(crate::ArteFamily::Arcane),
            None,
        ][row.action.0 - 7];
        row.capabilities.offensive = true;
        row.capabilities.target = crate::TechniqueTarget::Enemy;
    }
    prepared.resources.actor_setup[0].companion = Some(companion_policy(2));
    crate::companion::tests::inert_decision(&mut prepared, PLAYER);
    prepared
        .trained(PLAYER, &[1, 35, 34, 4], &[(1, 49), (35, 49), (34, 49)])
        .unwrap()
}

fn shared_fixture(mode: Control) -> Battle {
    shared_prepared(mode).finish().unwrap()
}

fn actor_sequence(battle: &Battle) -> (ActionId, &crate::action::Sequence) {
    battle
        .sequences()
        .find_map(|(&id, sequence)| {
            (sequence.actor == PLAYER
                && matches!(
                    &sequence.definition.execution,
                    crate::ActionExecution::Attack(_)
                ))
            .then_some((id, sequence))
        })
        .expect("active actor action")
}

fn until_age(battle: &mut Battle, age: u32) -> Result<()> {
    for _ in 0..100 {
        if actor_sequence(battle).1.age >= age {
            return Ok(());
        }
        battle.idle()?;
    }
    anyhow::bail!("actor did not reach requested age")
}

/// The input may be buffered before the link. The following visit consumes it.
fn press_for_link(battle: &mut Battle, input: BattleInput, age: u32) -> Result<()> {
    battle.step(input)?;
    until_age(battle, age)?;
    battle.idle()?;
    Ok(())
}

fn normal(battle: &mut Battle) -> Result<ActionId> {
    // These fixtures start with an existing normal; learning becomes eligible
    // for its successor. Initial-action learning has separate admission coverage.
    let learning = std::mem::take(&mut battle.learning_members);
    let started = battle.start_actor_command(action_request(0, ActionKey(0), 1), &mut vec![]);
    battle.learning_members = learning;
    started?;
    let id = actor_sequence(battle).0;
    until_age(battle, 1)?;
    Ok(id)
}

fn martial(battle: &mut Battle, action: ActionKey) -> Result<ActionId> {
    battle.start_actor_command(action_request(0, action, 1), &mut vec![])?;
    let id = actor_sequence(battle).0;
    until_age(battle, 1)?;
    Ok(id)
}

fn form_battle(
    mode: Control,
    trigger: crate::MartialTrigger,
) -> Result<(Battle, [crate::PreparedTechnique; 3])> {
    let mut prepared = shared_prepared(mode);
    prepared.actors[0].equipment.base_element = Some(crate::Element::Fire);
    let setup = &mut prepared.resources.actor_setup[0];
    setup.battle_form = true;
    let [base, variant, output] = setup.techniques.get_disjoint_mut([0, 1, 2]).unwrap();
    base.player_range = [0., 25.];
    variant.player_range = base.player_range;
    variant.element = Some(crate::Element::Fire);
    output.capabilities.family = Some(crate::ArteFamily::Finisher);
    output.capabilities.requires_overlimit = true;
    Arc::make_mut(&mut prepared.resources.actions.entries[output.action.0]).tp_cost = 20;
    setup.martial_finishers.push(crate::MartialFinisher {
        trigger,
        output: output.action,
        learn_on_victory: None,
    });
    let substitution = (base.catalogue, crate::Element::Fire, variant.catalogue, 50);
    let artes = [*base, *variant, *output];
    let battle = prepared.with_elemental_variants([substitution])?.finish()?;
    Ok((battle, artes))
}

#[test]
fn reselecting_a_form_arte_uses_the_finishers_reach_and_fixed_cost() -> Result<()> {
    let actor = PLAYER;
    let (mut battle, [base, variant, finisher]) = form_battle(
        SemiAuto,
        crate::MartialTrigger::Replace(vec![TechniqueId(1)]),
    )?;
    let command = ControlInput {
        assigned_arte: Some(base.catalogue),
        ..ControlInput::neutral(actor)
    };
    battle.step(command.into())?;
    assert!(battle.approach_moving(0));
    battle.actors[0].overlimit = crate::OverLimit::active(100)?;

    // An uninterrupted approach keeps its original short-range arte.
    let mut ordinary = battle.clone();
    wait_for_action(&mut ordinary, variant.action)?;
    assert_eq!(ordinary.actors[0].tp, 36);
    assert!(ordinary.actors[0].overlimit.is_active());

    ordinary.actors[0].tp = 19;
    assert_eq!(ordinary.technique_tp_cost(actor, base.action), Some(4));

    // Neither a free arte nor a TP discount changes the price of a form finisher.
    battle.actors[0].equipment.tp_cost_reduction = true;
    battle.runtime[0].free_arte_pending = true;
    for remaining in [20, 0] {
        battle.actors[0].overlimit = crate::OverLimit::active(100)?;
        assert!(!battle.technique_queue_admitted(actor, finisher.action));
        assert_eq!(battle.technique_tp_cost(actor, base.action), Some(20));
        battle.step(command.into())?;
        assert!(battle.approach_within_range(0));
        wait_for_action(&mut battle, finisher.action)?;
        assert!(!battle.actors[0].overlimit.is_active());
        step_idle(&mut battle, 20)?;
        assert_eq!(battle.actors[0].tp, remaining);
    }
    assert_eq!(battle.technique_uses(actor, base.catalogue), Some(49));
    assert_eq!(battle.technique_uses(actor, finisher.catalogue), Some(51));
    Ok(())
}

#[test]
fn form_follow_up_requires_contact_and_held_attack_after_the_elemental_variant() -> Result<()> {
    let actor = PLAYER;
    let (mut initial, [base, variant, finisher]) = form_battle(
        Manual,
        crate::MartialTrigger::FollowUp {
            after: vec![TechniqueId(35)],
            hold_attack: true,
        },
    )?;
    initial.actors[0].overlimit = crate::OverLimit::active(100)?;
    martial(&mut initial, base.action)?;
    until_age(&mut initial, 3)?;
    assert_eq!(actor_sequence(&initial).1.action, variant.action);
    for (hit, held) in [(false, true), (true, false), (true, true)] {
        let mut battle = initial.clone();
        if hit {
            battle.confirm_actor_contact(actor);
        }
        let frame = battle.step(player_buttons(held, false, false, [0; 2]))?;
        let linked = hit && held;
        let cue = Cue::TechniqueLinked {
            actor,
            action: finisher.action,
        };
        assert_eq!(frame.cues.contains(&cue), linked);
        let expected = if linked { finisher } else { variant };
        assert_eq!(actor_sequence(&battle).1.action, expected.action);
        assert_eq!(battle.actors[0].overlimit.is_active(), !linked);
        battle.idle()?;
        assert_eq!(battle.actors[0].tp, if linked { 16 } else { 36 });
    }
    Ok(())
}

#[test]
fn buffered_arte_keeps_its_action_during_hit_stop_and_pays_once() -> Result<()> {
    for (mode, cursed) in [(Manual, false), (SemiAuto, false), (Manual, true)] {
        let mut battle = shared_fixture(mode);
        let old = normal(&mut battle)?;
        battle.actors[0].equipment.combo_traits.flash = true;
        battle.actors[0].hit_stop = 3;
        let age = actor_sequence(&battle).1.age;
        battle.step(player_arte(Some(TechniqueId(35)), [0, 80]))?;
        assert_eq!(actor_sequence(&battle).1.age, age);

        assert_eq!(
            battle.runtime[0].combo.buffered,
            Some(BufferedAction::Technique(ActionKey(8)))
        );
        if cursed {
            battle.actors[0]
                .conditions
                .apply_hit(crate::damage::certain_condition(
                    crate::conditions::Condition::Curse,
                ));
        }

        until_age(&mut battle, 15)?;
        let before = battle.actors[0].tp;
        let decision = battle.idle()?;
        assert_eq!(decision.highlighted_weapon_trails.contains(PLAYER), !cursed);
        assert_eq!(
            decision.cues.contains(&Cue::TechniqueLinked {
                actor: PLAYER,
                action: ActionKey(8),
            }),
            !cursed
        );
        if cursed {
            assert!(battle.sequence(&old).is_some());
            assert_eq!(battle.actors[0].tp, before);
            assert_eq!(battle.technique_uses(PLAYER, TechniqueId(35)), Some(49));
            continue;
        }
        assert!(battle.sequence(&old).is_none());
        assert_eq!(actor_sequence(&battle).1.action, ActionKey(8));
        assert_eq!(actor_sequence(&battle).1.age, 0);
        assert_eq!(battle.technique_uses(PLAYER, TechniqueId(34)), Some(49));
        assert_eq!(battle.technique_uses(PLAYER, TechniqueId(35)), Some(50));
        assert_eq!(battle.actors[0].tp, before);
        assert_eq!(
            battle.actors[0].reaction.protection.mode,
            crate::ProtectionMode::Armor
        );
        assert_eq!(battle.pending_technique(PLAYER), None);
        assert_eq!(battle.actors[0].proficiency, 1);
        battle.idle()?;
        assert_eq!(battle.actors[0].tp, before - 4);
        assert_eq!(battle.actors[0].proficiency, 1);
    }
    Ok(())
}

#[test]
fn normal_input_chains_at_the_next_eligible_link() -> Result<()> {
    for (retry, cutoff, pressed_at, chained_at) in [
        // The input deadline is inclusive and can fall before the first link.
        (None, Some(9), 9, Some(15)),
        (None, Some(9), 10, None),
        (None, Some(9), 15, None),
        // A press between the first and second links waits for the second.
        (Some(20), None, 1, Some(15)),
        (Some(20), None, 15, Some(15)),
        (Some(20), None, 16, Some(20)),
        (Some(20), Some(17), 17, Some(20)),
        (Some(20), Some(17), 18, None),
        (Some(20), None, 20, Some(20)),
        (Some(20), None, 21, Some(21)),
        // Only presses strictly between the two ends of the pose blend wait.
        (None, None, 24, Some(24)),
        (None, Some(25), 25, Some(27)),
        (None, None, 26, Some(27)),
        (None, None, 27, Some(27)),
    ] {
        let mut prepared = shared_prepared(Manual);
        let attack = prepared.attack_mut(0);
        attack.chain_retry_at = retry;
        attack.combo_input_until = cutoff;
        attack.events.push((
            24,
            crate::AttackEvent::Pose(crate::tests::attack_pose(0, 39, 0.25, 3)),
        ));
        let mut battle = prepared.finish()?;
        let parent = normal(&mut battle)?;
        until_age(&mut battle, pressed_at)?;
        let Some(chained_at) = chained_at else {
            battle.step(input([0; 2], true))?;
            assert!(battle.runtime[0].combo.buffered.is_none());
            assert!(battle.sequence(&parent).is_some());
            continue;
        };
        for age in pressed_at..=chained_at {
            assert_eq!(battle.action_age(parent), Some(age));
            battle.step(player_buttons(age == pressed_at, false, false, [0; 2]))?;
        }
        assert!(battle.sequence(&parent).is_none());
        let (_, next) = actor_sequence(&battle);
        assert_eq!((next.action, next.age), (ActionKey(4), 0));
    }
    Ok(())
}

#[test]
fn recovery_discards_player_combo_edges_until_a_fresh_attack_can_start() -> Result<()> {
    for (mode, opener, technique, press_remaining) in [
        (Manual, 0, false, 5),
        (Manual, 0, true, 0),
        (Manual, 7, true, 5),
        (SemiAuto, 0, true, 5),
        (SemiAuto, 0, false, 0),
    ] {
        let mut prepared = shared_prepared(mode);
        let attack = prepared.attack_mut(opener);
        attack.end_at = 17;
        attack.recovery = 5;
        let mut battle = prepared.finish()?;
        let parent = if opener == 0 {
            normal(&mut battle)?
        } else {
            martial(&mut battle, ActionKey(opener))?
        };
        until_age(&mut battle, 17)?;
        battle.idle()?;
        let next_action = battle.next_action;
        for remaining in (0..=5).rev() {
            assert_eq!(battle.action_recovery_remaining(parent), Some(remaining));
            let pressed = remaining == press_remaining;
            let input = if technique {
                player_arte(pressed.then_some(TechniqueId(35)), [0, 80])
            } else {
                player_buttons(pressed, false, false, [0, 80])
            };
            battle.step(input)?;
            assert!(battle.runtime[0].combo.buffered.is_none());
        }
        assert!(battle.sequence(&parent).is_none());
        assert_eq!(battle.next_action, next_action);
        battle.idle()?;
        battle.press_attack([0; 2], ActionKey(0))?;
    }
    Ok(())
}

#[test]
fn chained_normal_accepts_technique_after_its_first_pose_and_chains_families() -> Result<()> {
    let mut battle = shared_fixture(Manual);
    let selected = battle.step(input([0; 2], true))?;
    assert!(selected.actions.is_empty());
    battle.idle()?;
    until_age(&mut battle, 1)?;
    press_for_link(&mut battle, input([80, 0], true), 15)?;
    let normal = actor_sequence(&battle).0;
    assert_eq!(actor_sequence(&battle).1.age, 0);
    for percent in [0, 100] {
        for (attack, technique) in [(true, false), (false, true)] {
            let mut early = battle.clone();
            early.actors[0].haste = crate::ActionRate::new(percent, 1);
            early.step(player_buttons(attack, technique, false, [0; 2]))?;
            assert!(early.runtime[0].combo.buffered.is_none());
        }
    }
    let entry = battle.actors[0].position;
    battle.actors[0].movement.forward = 2.;
    battle.actors[0].movement.forward_step = 3.;
    battle.idle()?;
    assert_eq!(battle.actors[0].position, entry);
    assert_eq!(battle.actors[0].movement.forward_step, 3.);
    battle.step(arte_input(1))?;
    assert_close(battle.actors[0].position[0], entry[0] + 2., 0.001);
    until_age(&mut battle, 15)?;
    for (third, contact, qualified) in [
        (NormalAttack::Thrust, false, false),
        (NormalAttack::Finisher, true, false),
        (NormalAttack::Thrust, true, true),
    ] {
        let mut linked = battle.clone();
        linked.runtime[0].combo.normal_kinds |= 1 << third as u8;
        if contact {
            linked.confirm_actor_contact(PLAYER);
        }
        linked.idle()?;
        let milestones = &linked.ledger.achievements[0].title_milestones;
        assert_eq!(
            milestones.iter().any(|&(event, _, manual)| manual
                && event.reaches(crate::TitleMilestone::NormalChain(3))),
            qualified
        );
    }
    battle.idle()?;
    let first = actor_sequence(&battle).0;
    assert!(battle.sequence(&normal).is_none());
    assert_eq!(actor_sequence(&battle).1.action, ActionKey(7));
    until_age(&mut battle, 1)?;
    press_for_link(&mut battle, player_arte(Some(TechniqueId(35)), [0, 80]), 3)?;
    assert!(battle.sequence(&first).is_none());
    assert_eq!(actor_sequence(&battle).1.action, ActionKey(8));
    assert_eq!(battle.technique_uses(PLAYER, TechniqueId(1)), Some(50));
    assert_eq!(battle.technique_uses(PLAYER, TechniqueId(35)), Some(50));
    assert_eq!(battle.actors[0].tp, 36);
    battle.idle()?;
    assert_eq!(battle.actors[0].tp, 32);
    Ok(())
}

#[test]
fn linked_arte_samples_its_first_input_against_the_selected_track() -> Result<()> {
    for (stop, lucky) in [(0, false), (2, false), (0, true), (2, true)] {
        let mut prepared = shared_prepared(Manual);
        prepared.actors[0].equipment.luck = 800;
        let action = Arc::make_mut(&mut prepared.resources.actions.entries[7]);
        let mut alternate = action.clone();
        // Only the selected track accepts the first combo input.
        let condition = if lucky {
            crate::tests::attack_mut(action).chain_at = None;
            crate::EntryCondition::Lucky {
                minimum_uses: 0,
                luck_divisor: 8u16.try_into()?,
            }
        } else {
            crate::tests::attack_mut(&mut alternate).chain_at = None;
            crate::EntryCondition::Airborne
        };
        crate::tests::attack_mut(action).entry = Some(crate::AttackEntry {
            condition,
            alternate: Arc::new(alternate),
        });
        let mut battle = prepared.finish()?;
        normal(&mut battle)?;
        press_for_link(&mut battle, arte_input(1), 15)?;
        assert_eq!(actor_sequence(&battle).1.action, ActionKey(7));
        assert_eq!(actor_sequence(&battle).1.age, 0);

        battle.actors[0].hit_stop = stop;
        press_for_link(&mut battle, player_arte(Some(TechniqueId(35)), [0, 80]), 3)?;
        assert_eq!(actor_sequence(&battle).1.action, ActionKey(8));
    }
    Ok(())
}

#[test]
fn queued_combo_revalidates_target_and_cost_after_final_contacts() -> Result<()> {
    for (affordable, survives, pause) in [
        (false, true, false),
        (true, true, false),
        (true, false, false),
        (true, true, true),
    ] {
        let mut prepared = shared_prepared(Auto);
        let action = Arc::make_mut(&mut prepared.resources.actions.entries[0]);
        action.execution = crate::ActionExecution::Attack(crate::PreparedAttack {
            chain_at: Some(15),
            recovery_pose: Some(crate::tests::attack_pose(0, 34, 0.4, 1)),
            recovery: 4,
            events: vec![(
                15,
                crate::AttackEvent::Contact {
                    duration: 1,
                    definition: Arc::new(crate::MeleeDefinition {
                        hit: crate::HitRule {
                            overlimit_pause: pause,
                            power: crate::Power::Fixed(5),
                            ..crate::tests::hit()
                        },
                        trail: None,
                        volume: crate::MeleeVolume::Fixed {
                            offset: [0., 0., 20.],
                            radius: 10.,
                            half_height: 1.,
                        },
                    }),
                },
            )],
            ..crate::tests::attack(15)
        });

        prepared.actors[2].body.collider = Some(crate::Collider::sphere(1.));
        prepared.actors[2].hp = if survives { 50 } else { 5 };
        if pause {
            prepared.actors[2].overlimit = crate::OverLimit::active(100)?;
            prepared.resources.actor_setup[2].overlimit_gain = 1;
        }
        let mut battle = prepared.finish()?;
        let parent = normal(&mut battle)?;
        assert!(battle.queue_technique_target(PLAYER, ActionKey(7), ActorId(2))?);
        battle.actors[0].tp = if affordable { 40 } else { 0 };
        until_age(&mut battle, 15)?;
        battle.actors[2].position = battle.actors[0].position;
        battle.actors[2].position[0] += 20.;
        let frame = battle.idle()?;
        assert_cue!(frame.cues, Cue::Hit { actor: ActorId(2), source: crate::ContactSource::Melee { action, .. }, .. } if *action == parent);
        assert_eq!(
            battle.actors[2].hp,
            if pause {
                48
            } else if survives {
                45
            } else {
                0
            }
        );
        if pause {
            assert!(battle.is_paused());
            assert_eq!(frame.clock, crate::BattleClock::Running);
        }
        assert!(battle.actors[1].available(), "another opponent must remain");
        let starts = affordable && survives;
        assert_eq!(
            frame.model_requests.iter().any(|request| matches!(
                request,
                crate::ModelRequest::Play {
                    actor: PLAYER,
                    motion: MotionBinding { clip: 34, .. },
                    ..
                }
            )),
            !starts,
            "the outgoing normal plays its recovery pose only after chaining is declined",
        );
        assert_eq!(
            battle.technique_uses(PLAYER, TechniqueId(1)),
            Some(if starts { 50 } else { 49 })
        );
        assert_eq!(
            actor_sequence(&battle).1.action,
            if starts { ActionKey(7) } else { ActionKey(0) }
        );
        assert_eq!(battle.actors[0].tp, if affordable { 40 } else { 1 });
        if starts {
            assert_eq!(actor_sequence(&battle).1.target, ActorId(2));
            let next = battle.idle()?;
            assert_eq!(next.clock.paused(), pause);
            if pause {
                assert_eq!(next.actions, frame.actions);
            }
            until_age(&mut battle, 1)?;
            assert_eq!(battle.actors[0].tp, 36);
            assert_eq!(battle.pending_technique(PLAYER), None);
        } else if !survives {
            assert_eq!(battle.pending_technique(PLAYER), None);
            assert!(!frame.cues.contains(&Cue::Completed { action: parent }));
        } else {
            assert_eq!(battle.pending_technique(PLAYER), Some(ActionKey(7)));
        }
    }
    Ok(())
}

#[test]
fn martial_follow_up_uses_the_proficiency_of_the_current_use() -> Result<()> {
    // A late takeoff isolates the opening age. An earlier takeoff puts the same
    // grounded successor on either side of the movement update.
    for (prior_uses, takeoff, input_at, decision_at, links) in [
        (198, 9, 1, 8, true),
        (199, 9, 1, 3, true),
        (198, 5, 5, 8, false),
        (199, 5, 5, 5, true),
        (199, 5, 6, 6, false),
    ] {
        let mut prepared =
            shared_prepared(Manual).trained(PLAYER, &[1, 35, 34, 4], &[(1, prior_uses)])?;
        let opener = ActionKey(7);
        let attack = prepared.attack_mut(opener.0);
        attack.events.push((0, crate::AttackEvent::Braking(0.55)));
        attack.events.push((
            0,
            crate::AttackEvent::DelayChainBelowProficiency {
                minimum: 4,
                ticks: 5,
            },
        ));
        attack.events.push((
            takeoff,
            crate::AttackEvent::Move {
                forward: Some(1.5),
                vertical: Some(24.),
            },
        ));
        let mut battle = prepared.finish()?;
        let parent = martial(&mut battle, opener)?;
        let tp = battle.actors[0].tp;
        for age in 1..=decision_at {
            assert_eq!(actor_sequence(&battle).0, parent);
            battle.step(player_arte(
                (age == input_at).then_some(TechniqueId(35)),
                [0, 80],
            ))?;
        }
        let expected = if links { ActionKey(8) } else { opener };
        assert_eq!(actor_sequence(&battle).1.action, expected);
        assert_eq!(battle.actors[0].airborne(), !links);
        assert_eq!(battle.actors[0].tp, tp);
        let decision_x = battle.actors[0].position[0];
        battle.idle()?;
        if links && decision_at == takeoff {
            assert_eq!((decision_x, battle.actors[0].position[0]), (1.5, 2.45));
        }
        assert_eq!(battle.actors[0].tp, if links { tp - 4 } else { tp });
        assert_eq!(
            battle.technique_uses(PLAYER, TechniqueId(1)),
            Some(prior_uses + 1)
        );
    }
    Ok(())
}

#[test]
fn only_explicitly_capable_techniques_chain_without_contact() -> Result<()> {
    for permitted in [false, true] {
        let mut prepared = shared_prepared(Auto);
        prepared.resources.actor_setup[0].techniques[3]
            .capabilities
            .chains_without_contact = permitted;
        let mut battle = prepared.finish()?;
        martial(&mut battle, ActionKey(10))?;
        assert!(battle.queue_technique(PLAYER, ActionKey(8))?);
        until_age(&mut battle, 3)?;
        battle.idle()?;
        let expected = if permitted { 8 } else { 10 };
        assert_eq!(actor_sequence(&battle).1.action, ActionKey(expected));
    }
    Ok(())
}

fn regal_fixture(mode: Control) -> Battle {
    let mut prepared = shared_prepared(mode);
    for (i, (catalogue, family)) in [
        (176, crate::RegalArteFamily::AntiAir),
        (177, crate::RegalArteFamily::Ground),
        (185, crate::RegalArteFamily::Aerial),
    ]
    .into_iter()
    .enumerate()
    {
        let capabilities = crate::TechniqueCapabilities {
            regal_family: Some(family),
            offensive: true,
            target: crate::TechniqueTarget::Enemy,
            ..Default::default()
        };
        prepared.resources.actor_setup[0].techniques[i].capabilities = capabilities;
        prepared.resources.actor_setup[0].techniques[i].catalogue = TechniqueId(catalogue);
    }
    prepared = prepared
        .trained(PLAYER, &[176, 177, 185], &[(176, 49), (177, 49), (185, 49)])
        .unwrap();
    prepared.finish().unwrap()
}

#[test]
fn requested_chain_bypasses_enabled_but_requires_current_membership_without_payment() -> Result<()>
{
    for learned in [false, true] {
        let mut battle = regal_fixture(Auto);
        assert!(battle.queue_technique(PLAYER, ActionKey(7))?);
        battle.runtime[0]
            .control
            .as_mut()
            .unwrap()
            .disabled_techniques
            .insert(ActionKey(7));
        if !learned {
            battle.learning_members[0].member.forget(TechniqueId(176))?;
        }

        let selected = battle.queue_pending_technique_chain(PLAYER)?;
        assert_eq!(selected, Some(learned));
        assert_eq!(battle.pending_technique(PLAYER), Some(ActionKey(7)));
        assert_eq!(battle.actors[0].tp, 40);
        assert_eq!(battle.technique_uses(PLAYER, TechniqueId(176)), Some(49));
    }
    Ok(())
}

#[test]
fn automatic_arte_does_not_fall_back_to_a_normal() -> Result<()> {
    for action in [ActionKey(7), ActionKey(10)] {
        let mut battle = shared_fixture(Auto);
        normal(&mut battle)?;
        assert!(battle.queue_technique(PLAYER, action)?);
        until_age(&mut battle, 15)?;
        battle.confirm_actor_contact(PLAYER);
        battle.idle()?;
        assert_eq!(actor_sequence(&battle).1.action, action);
        until_age(&mut battle, 3)?;
        let old = actor_sequence(&battle).0;

        battle.runtime[0]
            .control
            .as_mut()
            .unwrap()
            .disabled_techniques
            .extend((7..11).map(ActionKey));
        battle.confirm_actor_contact(PLAYER);

        battle.idle()?;
        assert!(battle.sequence(&old).is_some());
    }
    Ok(())
}

fn add_chain_learning(
    mut prepared: PreparedBattle,
    action: ActionKey,
    seed: u64,
    current: &[u16],
) -> Result<PreparedBattle> {
    let mut table = crate::tests::learning_catalogue(35, &[1, 34]);
    table.rules[1].required_level = 1;
    table.rules[1].learning.technical_successor = Some(crate::tests::arte_key(34));
    table.rules[34].required_level = 1;
    table.rules[34].learning.parent = Some(crate::tests::arte_key(1));
    table.rules[34].learning.parent_uses = 50;
    let learner = table.member(PLAYER, current, &[(1, 49), (34, 49)])?;
    prepared.random_seed = seed;
    let row = prepared.resources.actor_setup[0]
        .techniques
        .iter_mut()
        .find(|row| row.action == action)
        .expect("prepared learning action");
    row.catalogue = TechniqueId(1);
    prepared.with_technique_learning_members(vec![learner])
}

fn learning_chain_fixture(mode: Control, seed: u64) -> Result<Battle> {
    let prepared = add_chain_learning(shared_prepared(mode), ActionKey(7), seed, &[34])?;
    Ok(prepared.finish().unwrap())
}

#[test]
fn adjacent_arte_grades_skip_their_direct_upgrade() -> Result<()> {
    use crate::ArteFamily::{Advanced, Arcane, Basic};
    let actor = PLAYER;
    let opener = ActionKey(7);
    let upgrade = ActionKey(9);
    for (from, to, allowed) in [
        (Basic, Advanced, false),
        (Advanced, Arcane, false),
        (Basic, Arcane, true),
        (Arcane, Advanced, true),
    ] {
        let mut prepared = add_chain_learning(shared_prepared(Manual), opener, 0, &[1, 34])?;
        for technique in &mut prepared.resources.actor_setup[0].techniques {
            if technique.action == opener {
                technique.capabilities.family = Some(from);
            } else if technique.action == upgrade {
                technique.capabilities.family = Some(to);
            }
        }
        let mut battle = prepared.finish()?;
        battle.actors[0].equipment.combo_traits.super_chain = true;
        martial(&mut battle, opener)?;
        assert_eq!(
            battle.chain_descriptor_available(actor, upgrade, None),
            allowed
        );
    }
    Ok(())
}

#[test]
fn resolved_local_and_assist_commands_reject_dormant_techniques() -> Result<()> {
    let actor = PLAYER;
    let dormant = TechniqueId(1);
    let mut battle = learning_chain_fixture(Manual, 6)?;
    let before = battle.actors[0].tp;
    battle.step(player_arte(Some(dormant), [0; 2]))?;
    assert_eq!(battle.activity(actor), Activity::Idle);
    assert_eq!(battle.actors[0].tp, before);

    // Keep the command issuer manual and let the Auto recipient know only
    // arte 34. A stale assignment must not queue a prepared but unlearned arte.
    let mut prepared = shared_prepared(Auto);
    let mut issuer = prepared.actors[0].clone();
    issuer.control = Manual;
    issuer.control_slot = ControllerPort::Two;
    issuer.position[0] = -200.;
    prepared.actors[2] = issuer;
    prepared.resources.actor_setup[2] = prepared.resources.actor_setup[0].clone();
    prepared.targets[2] = ActorId(1);
    let mut battle = add_chain_learning(prepared, ActionKey(7), 6, &[34])?.finish()?;
    let owner = ActorId(2);
    let mut cues = vec![];
    battle.consume_assist_input(owner, actor, dormant, &mut cues)?;
    assert!(cues.is_empty());
    assert_eq!(battle.pending_technique(actor), None);
    assert_eq!(battle.ledger.achievements[2].assist_commands, 0);

    battle.consume_assist_input(owner, actor, TechniqueId(34), &mut cues)?;
    assert!(cues.contains(&Cue::TechniqueQueued { actor }));
    assert_eq!(battle.ledger.achievements[2].assist_commands, 1);
    Ok(())
}

#[test]
fn learning_on_a_link_keeps_the_requested_technique_for_its_flash() -> Result<()> {
    let actor = PLAYER;
    let requested = ActionKey(7);
    let learned = ActionKey(9);
    let mut battle = add_chain_learning(shared_prepared(Manual), requested, 0, &[1])?.finish()?;
    normal(&mut battle)?;
    battle.step(arte_input(1))?;
    until_age(&mut battle, 15)?;
    // The next learning roll succeeds after this fiftieth use.
    battle.random = crate::Random::new(17);
    let frame = battle.step(Default::default())?;
    assert_eq!(battle.technique_acquisitions()[0].action, learned);
    assert!(frame.cues.contains(&Cue::TechniqueLinked {
        actor,
        action: requested
    }));
    assert_cue!(frame.cues, Cue::Started { actor: owner, definition: Some(action), .. } if *owner == actor && *action == learned);
    Ok(())
}

#[test]
fn rejected_or_interrupted_normal_chain_does_not_attempt_learning() -> Result<()> {
    for interrupt in [false, true] {
        let mut battle = learning_chain_fixture(Manual, 6)?;
        let old = normal(&mut battle)?;
        until_age(&mut battle, 15)?;
        if interrupt {
            battle.actors[0].hit_stop = 2;
            battle.step(input([80, 0], true))?;
            battle.step_interrupt(old)?;
            assert!(battle.sequence(&old).is_none());
        } else {
            battle.actors[0].equipment.normal_combo_limit = 1;
            battle.step(input([80, 0], true))?;
            assert_eq!(actor_sequence(&battle).0, old);
        }
        assert!(battle.technique_acquisitions().is_empty());
        assert_eq!(battle.technique_uses(PLAYER, TechniqueId(1)), Some(49));
        assert_eq!(battle.actors[0].tp, 40);
    }
    Ok(())
}

#[test]
fn buffered_normal_chain_starts_once_without_payment() -> Result<()> {
    let mut battle =
        add_chain_learning(shared_prepared(Manual), ActionKey(7), 0, &[1, 34])?.finish()?;
    let first = battle.drive_until(
        17,
        |_, visit| {
            if visit == 0 {
                input([0; 2], true)
            } else {
                BattleInput::default()
            }
        },
        |_, frame| frame.started_actions(PLAYER).next().is_some(),
    )?;
    let initial: Vec<_> = first.started_actions(PLAYER).collect();
    assert_eq!(initial.len(), 1, "expected one opening attack");
    assert_eq!(actor_sequence(&battle).1.action, ActionKey(0));
    until_age(&mut battle, 1)?;
    let inputs = std::iter::once(input([80, 0], true))
        .chain(std::iter::repeat_n(BattleInput::default(), 32));
    let chained = battle.starts_during(PLAYER, inputs)?;
    assert_eq!(chained.len(), 1, "expected one successor");
    assert!(battle.sequence(&initial[0]).is_none());
    assert_eq!(actor_sequence(&battle).0, chained[0].0);
    assert_eq!(actor_sequence(&battle).1.action, ActionKey(3));
    assert_eq!(actor_sequence(&battle).1.target, ActorId(1));

    assert!(battle.technique_acquisitions().is_empty());
    assert_eq!(battle.technique_uses(PLAYER, TechniqueId(1)), Some(49));
    assert_eq!(battle.actors[0].tp, 40);
    Ok(())
}

#[test]
fn slasher_needs_super_blast_to_link_an_arte_past_the_third_normal() -> Result<()> {
    use NormalAttack::{Low, Neutral};
    for (count, super_blast, linked) in [
        (3, false, true),
        (3, true, true),
        (4, false, false),
        (4, true, true),
    ] {
        let mut prepared = shortcuts_prepared(Manual);
        prepared.resources.actor_setup[0].battle_form = true;
        prepared.resources.actor_setup[0].arte_chain_limit = Some(3);
        prepared.actors[0].equipment.normal_combo_limit = 6;
        prepared.actors[0].equipment.combo_traits.super_blast = super_blast;
        let mut battle = prepared.finish()?;
        let normals = [(0, Neutral), (80, Low), (0, Neutral), (80, Low)];
        for (x, kind) in normals.into_iter().take(count) {
            battle.press_attack([x, 0], ActionKey(kind as usize))?;
        }
        let before = battle.actors[0].tp;
        until_age(&mut battle, 15)?;
        let frame = battle.step(arte_input(1))?;
        let link = Cue::TechniqueLinked {
            actor: PLAYER,
            action: ActionKey(7),
        };
        assert_eq!(frame.cues.contains(&link), linked, "{count}, {super_blast}");
        battle.idle()?;
        assert_eq!(battle.actors[0].tp, before - if linked { 4 } else { 0 });
    }
    Ok(())
}

#[test]
fn rising_normal_buffers_a_grounded_press_until_the_airborne_link() -> Result<()> {
    use NormalAttack::{AerialSlash, AerialThrust, Rising};
    use serde_json::json;
    for (enabled, expected) in [(false, AerialSlash), (true, AerialThrust)] {
        let mut rule = json!({
            "action":"battle/artes/rising", "reach":[120,0],
            "continuation":{"directions":["aerial-thrust"],"fallback":"aerial-slash"}
        });
        if enabled {
            rule["buffer_aerial_input"] = json!(true);
        }
        let mut prepared = prepared(Manual);
        let control = prepared.resources.control_mut(0);
        let rising = &mut control.normals[Rising as usize];
        *rising = NormalControl::bind(&serde_json::from_value(rule)?, rising.action);
        let attack = prepared.attack_mut(Rising as usize);
        attack.events.push((
            12,
            crate::AttackEvent::Move {
                forward: None,
                vertical: Some(20.),
            },
        ));
        let mut battle = prepared.finish()?;
        battle.press_attack([0, 80], ActionKey(Rising as usize))?;
        assert!(!battle.actors[0].airborne());
        battle.press_attack([0, -80], ActionKey(expected as usize))?;
        assert!(battle.actors[0].airborne());
    }
    Ok(())
}

#[test]
fn rising_normal_links_before_touchdown_and_counts_an_interrupted_link_on_landing() -> Result<()> {
    let mut battle = shared_fixture(Manual);
    battle.press_attack([0, 80], ActionKey(NormalAttack::Rising as usize))?;
    until_age(&mut battle, 15)?;
    let owner = &mut battle.actors[0];
    owner.position[1] = 37.;
    owner.movement.vertical = -18.;
    owner.movement.airborne_action = true;

    let parent = actor_sequence(&battle).0;
    for (attack, recovery) in [(false, 17), (true, 21)] {
        let mut landing = battle.clone();
        landing.actors[0].position[1] = 1.;
        let frame = landing.step(player_buttons(attack, false, false, [0, -80]))?;
        assert_eq!(frame.actors[0].position[1], 0.);
        assert_eq!(landing.action_recovery_remaining(parent), Some(recovery));
        assert!(frame.started_actions(PLAYER).next().is_none());
    }

    battle.step(input([0, -80], true))?;
    let (id, successor) = actor_sequence(&battle);
    assert_eq!(
        successor.normal,
        Some(NormalState::Attack(NormalAttack::AerialThrust))
    );
    assert_eq!(successor.age, 0);
    let entry = battle.actors[0].position;
    assert_eq!(entry[1], 19.);

    battle.idle()?;
    assert_eq!(battle.action_age(id), Some(1));
    assert_eq!(battle.actors[0].position, entry);
    battle.idle()?;
    assert_eq!(battle.activity(PLAYER), Activity::Recovering);
    assert_eq!(battle.actors[0].position[1], 0.);
    Ok(())
}

#[test]
fn sky_combo_allows_airborne_normals_to_continue_rising() -> Result<()> {
    for (mode, enabled, contact_age, expect_chain) in [
        (Manual, false, 14, false),
        (Manual, true, 14, true),
        (Auto, false, 14, false),
        (Auto, true, 14, true),
        (Auto, true, 16, false),
    ] {
        let mut battle = shared_fixture(mode);
        battle.runtime[0]
            .control
            .as_mut()
            .unwrap()
            .disabled_techniques = battle.prepared.actor_setup[0]
            .techniques
            .iter()
            .map(|technique| technique.action)
            .collect();
        battle.actors[0].equipment.combo_traits.sky_combo = enabled;
        battle.prepared.control_mut(0).normals[NormalAttack::AerialSlash as usize]
            .continuation
            .fallback = Some(NormalAttack::AerialThrust);
        let definition = battle.prepared.actor_setup[0]
            .control
            .as_ref()
            .unwrap()
            .clone();
        battle.actors[0].position[1] = 400.;
        battle.start_control_normal(PLAYER, &definition, NormalAttack::AerialSlash, &mut vec![])?;
        let id = actor_sequence(&battle).0;
        until_age(&mut battle, contact_age)?;
        battle.actors[0].position[1] = 100.;
        battle.actors[0].movement.vertical = -9.;
        battle.confirm_actor_contact(PLAYER);
        battle.step(input([0; 2], true))?;
        battle.idle()?;
        assert_eq!(
            battle.sequence(&id).is_none(),
            expect_chain,
            "{mode:?}, contact age {contact_age}"
        );
        if expect_chain {
            let height = battle.actors[0].position[1];
            battle.idle()?;
            assert_eq!(battle.actors[0].position[1], height);
            battle.idle()?;
            assert!(battle.actors[0].movement.vertical > 0.);
            assert!(battle.actors[0].position[1] > height);
        }
        battle.actors[0].control = Manual;
        if battle.activity(PLAYER) != Activity::Idle {
            battle.idle_until(200, |battle, _| battle.activity(PLAYER) == Activity::Idle)?;
        }
        assert_eq!(battle.actors[0].position[1], 0.);
        battle.press_attack([0; 2], ActionKey(0))?;
        battle.idle()?;
        assert_eq!(
            battle.actors[0].position[1], 0.,
            "a fresh grounded attack must not inherit aerial lift"
        );
    }
    Ok(())
}

#[test]
fn combo_force_retains_more_power_and_flash_protects_the_successor() -> Result<()> {
    for power in [100, 1] {
        let mut powers = Vec::new();
        for boosted in [false, true] {
            let mut battle = shared_fixture(Manual);
            battle.actors[0].equipment.combo_traits.flash = true;
            battle.actors[0].equipment.combo_traits.combo_force = boosted;
            let id = normal(&mut battle)?;
            battle.actors[0].attack_power = power;
            battle.step(input([0; 2], true))?;
            assert_eq!(battle.actors[0].attack_power, power);
            assert_eq!(
                battle.actors[0].reaction.protection.mode,
                crate::ProtectionMode::None
            );
            until_age(&mut battle, 15)?;
            battle.idle()?;
            assert!(battle.sequence(&id).is_none());
            assert_eq!(
                battle.actors[0].reaction.protection.mode,
                crate::ProtectionMode::Armor
            );
            powers.push(battle.actors[0].attack_power);
        }
        assert!(powers[0] > 0 && powers[1] > powers[0]);
    }
    Ok(())
}

#[test]
fn counter_combo_trait_allows_the_buffered_attack_to_continue() -> Result<()> {
    let mut battle = shared_fixture(Manual);
    let id = normal(&mut battle)?;
    battle.actors[0].control_ex_state.counter_active = true;
    press_for_link(&mut battle, input([0; 2], true), 15)?;
    assert!(battle.sequence(&id).is_some());
    assert_eq!(battle.actors[0].attack_power, 100);
    battle.actors[0].equipment.combo_traits.counter_combo = true;
    battle.idle()?;
    assert!(battle.sequence(&id).is_none());
    assert!(battle.actors[0].attack_power < 100);
    Ok(())
}

#[test]
fn landing_carries_only_techniques_still_waiting_for_the_aerial_chain_opening() -> Result<()> {
    for (jump_combo, technique, chain_at, successor, tp_cost) in [
        (false, false, 15, None, 0),
        (true, false, 15, Some(ActionKey(0)), 0),
        (false, true, 15, None, 0),
        (false, true, 90, Some(ActionKey(7)), 4),
    ] {
        let mut prepared = shared_prepared(Manual);
        let attack = prepared.attack_mut(5);
        attack.chain_at = Some(chain_at);
        let actor = &mut prepared.actors[0];
        actor.equipment.combo_traits.jump_combo = jump_combo;

        let mut battle = prepared.finish()?;
        battle.drive_until(
            12,
            |_, _| input([0, 80], false),
            |battle, _| {
                battle.activity(PLAYER) == Activity::Jumping && battle.actors[0].position[1] > 0.1
            },
        )?;
        let tp = battle.actors[0].tp;
        battle.drive_until(
            12,
            |_, visit| input([0; 2], visit == 0),
            |battle, frame| {
                frame
                    .started_actions(PLAYER)
                    .any(|action| battle.action_definition(action) == Some(ActionKey(5)))
            },
        )?;

        // Submit the assigned arte on the last airborne input visit.
        let on_descent = |battle: &Battle, _| {
            let owner = &battle.actors[0];
            let dy = owner.movement.vertical;
            let press = technique && dy < 0. && owner.position[1] + dy <= 0.1;
            player_buttons(false, press, false, [0; 2])
        };
        let mut successors = vec![];
        let landing = battle.drive_until(60, on_descent, |battle, frame| {
            successors.extend(
                frame
                    .started_actions(PLAYER)
                    .map(|id| battle.action_definition(id).unwrap()),
            );
            frame.actors[0].activity == Activity::Recovering || !successors.is_empty()
        })?;
        assert!(
            landing.actors[0].position[1] <= 0.1,
            "successor started before landing"
        );
        let inputs = (0..60).map(|visit| input([0; 2], !technique && visit == 0));
        successors.extend(
            battle
                .starts_during(PLAYER, inputs)?
                .into_iter()
                .map(|(_, key)| key.unwrap()),
        );
        assert_eq!(successors.as_slice(), successor.as_slice());
        assert_eq!(battle.actors()[0].tp, tp - tp_cost);
        if !technique && !jump_combo {
            assert_eq!(battle.activity(PLAYER), Activity::Idle);
        }
    }
    Ok(())
}

#[test]
fn elemental_combo_checks_the_executed_family_and_repeated_attack() -> Result<()> {
    use crate::ArteFamily::{Advanced, Basic};
    let actor = PLAYER;
    for form in [false, true] {
        for (command, ability_plus) in [(Advanced, false), (Basic, true)] {
            let mut prepared = shared_prepared(Manual);
            let equipment = &mut prepared.actors[0].equipment;
            equipment.base_element = Some(crate::Element::Ice);
            equipment.combo_traits.ability_plus = ability_plus;
            let setup = &mut prepared.resources.actor_setup[0];
            setup.battle_form = form;
            setup.techniques[0].capabilities.family = Some(command);
            setup.techniques[1].capabilities.family = Some(Basic);
            setup.techniques[1].element = equipment.base_element;
            let base = setup.techniques[0];
            let variant = setup.techniques[1];
            let mut battle = prepared
                .with_elemental_variants([(
                    base.catalogue,
                    crate::Element::Ice,
                    variant.catalogue,
                    1,
                )])?
                .finish()?;
            let old = martial(&mut battle, base.action)?;
            assert_eq!(actor_sequence(&battle).1.action, variant.action);
            let tp = battle.actors[0].tp;
            press_for_link(&mut battle, arte_input(1), 3)?;
            assert!(battle.sequence(&old).is_some(), "{form} {command:?}");
            assert_eq!(battle.actors[0].tp, tp);
            assert_eq!(battle.technique_uses(actor, base.catalogue), Some(50));
            assert_eq!(battle.technique_uses(actor, variant.catalogue), Some(50));
            // Removing the element makes the same shortcut a different, legal follow-up.
            battle.actors[0].equipment.base_element = None;
            assert!(battle.chain_technique_available(actor, base.action, None));
        }
    }
    Ok(())
}

#[test]
fn committed_family_chains_obey_ability_plus_and_super_chain() -> Result<()> {
    let cases: &[(&[usize], bool, bool, bool)] = &[
        (&[7, 7], true, false, false),
        (&[7, 8], false, false, false),
        (&[7, 8], true, false, true),
        (&[7, 8, 7], true, false, false),
        (&[9, 10], false, false, false),
        (&[9, 10, 7], false, true, true),
    ];
    for &(actions, ability_plus, super_chain, last_allowed) in cases {
        let mut prepared = shared_prepared(Manual);
        let techniques = &mut prepared.resources.actor_setup[0].techniques;
        techniques[1].capabilities.family = Some(crate::ArteFamily::Basic);
        techniques[3].capabilities.family = Some(crate::ArteFamily::Advanced);
        let mut battle = prepared.finish()?;
        battle.actors[0].equipment.combo_traits.ability_plus = ability_plus;
        battle.actors[0].equipment.combo_traits.super_chain = super_chain;
        martial(&mut battle, ActionKey(actions[0]))?;
        for (index, &action) in actions.iter().enumerate().skip(1) {
            let action = ActionKey(action);
            let old = actor_sequence(&battle).0;
            let tp = battle.actors[0].tp;
            let id = battle.learned_technique(PLAYER, action).unwrap().catalogue;
            press_for_link(&mut battle, player_arte(Some(id), [0; 2]), 3)?;
            let allowed = index + 1 < actions.len() || last_allowed;
            assert_eq!(battle.sequence(&old).is_none(), allowed, "{actions:?}");
            assert_eq!(battle.actors[0].tp, tp);
            if allowed {
                until_age(&mut battle, 1)?;
                assert_eq!(battle.actors[0].tp, tp - 4);
            }
        }
    }
    Ok(())
}
